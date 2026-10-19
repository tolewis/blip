//! SSH transport to the Mac blip tools. Every subprocess is an argv array.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("not configured: {0}")]
    Config(String),
    #[error("not_reachable: {0}")]
    NotReachable(String),
    #[error("remote command failed: {0}")]
    Remote(String),
    #[error("bad json from Mac: {0}")]
    Json(String),
}

pub struct MacBridge {
    host: String,
    identity: Option<PathBuf>,
    remote_bin: String,
}

impl MacBridge {
    pub fn from_env() -> Result<Self, BridgeError> {
        let host = std::env::var("MESSAGES_MAC_HOST")
            .map_err(|_| BridgeError::Config("MESSAGES_MAC_HOST is not set".into()))?;
        if host.is_empty() {
            return Err(BridgeError::Config("MESSAGES_MAC_HOST is empty".into()));
        }
        let identity = std::env::var("MESSAGES_SSH_IDENTITY")
            .ok()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let remote_bin = std::env::var("MESSAGES_REMOTE_BIN")
            .unwrap_or_else(|_| "$HOME/.blip/bin".into());
        Ok(MacBridge {
            host,
            identity,
            remote_bin,
        })
    }

    pub fn probe(&self) -> Result<(), BridgeError> {
        if self.identity.as_ref().is_some_and(|p| p.is_file()) {
            self.ssh_output(&["ping"], None, false)
                .map(|_| ())
                .map_err(|e| match e {
                    BridgeError::Remote(_) | BridgeError::NotReachable(_) => {
                        BridgeError::NotReachable("the Mac is offline".into())
                    }
                    other => other,
                })
        } else {
            self.ssh_output(&["true"], None, false)
                .map(|_| ())
                .map_err(|_| BridgeError::NotReachable("the Mac is offline".into()))
        }
    }

    pub fn imsg_json(&self, args: &[&str]) -> Result<serde_json::Value, BridgeError> {
        self.imsg_json_flags(&[], args)
    }

    pub fn imsg_json_rich(&self, args: &[&str]) -> Result<serde_json::Value, BridgeError> {
        self.imsg_json_flags(&["--rich"], args)
    }

    pub fn imsg_json_flags(
        &self,
        flags: &[&str],
        args: &[&str],
    ) -> Result<serde_json::Value, BridgeError> {
        let mut full: Vec<String> = vec!["imsg".into(), "--json".into()];
        full.extend(flags.iter().map(|s| s.to_string()));
        full.extend(args.iter().map(|s| s.to_string()));
        let out = self.run_tool(&full, None)?;
        serde_json::from_slice(&out).map_err(|e| BridgeError::Json(e.to_string()))
    }

    pub fn contacts_json(&self, args: &[&str]) -> Result<serde_json::Value, BridgeError> {
        let mut full: Vec<String> = vec!["contacts".into(), "--json".into()];
        full.extend(args.iter().map(|s| s.to_string()));
        let out = self.run_tool(&full, None)?;
        serde_json::from_slice(&out).map_err(|e| BridgeError::Json(e.to_string()))
    }

    pub fn imsg_bytes(&self, args: &[&str]) -> Result<Vec<u8>, BridgeError> {
        let mut full: Vec<String> = vec!["imsg".into()];
        full.extend(args.iter().map(|s| s.to_string()));
        self.run_tool(&full, None)
    }

    pub fn send_text(
        &self,
        remote_args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Result<String, BridgeError> {
        let mut full: Vec<String> = vec!["imsg-send".into()];
        full.extend(remote_args.iter().map(|s| s.to_string()));
        let out = self.run_tool(&full, stdin)?;
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    fn run_tool(&self, parts: &[String], stdin: Option<&[u8]>) -> Result<Vec<u8>, BridgeError> {
        let remote = self.remote_command(parts);
        // ssh -n closes stdin; file sends pipe bytes to imsg-send --file-stdin.
        self.ssh_output(&[&remote], stdin, stdin.is_none())
    }

    pub fn remote_command(&self, parts: &[String]) -> String {
        if parts.is_empty() {
            return "true".into();
        }
        if self.identity.as_ref().is_some_and(|p| p.is_file()) {
            parts.join(" ")
        } else {
            let tool = &parts[0];
            let rest = parts
                .iter()
                .skip(1)
                .map(|p| shell_quote(p))
                .collect::<Vec<_>>()
                .join(" ");
            if rest.is_empty() {
                format!(
                    "PATH=/opt/homebrew/bin:/usr/local/bin:$PATH {}/{}",
                    self.remote_bin,
                    tool
                )
            } else {
                format!(
                    "PATH=/opt/homebrew/bin:/usr/local/bin:$PATH {}/{} {}",
                    self.remote_bin,
                    tool,
                    rest
                )
            }
        }
    }

    fn ssh_base(&self, use_n: bool) -> Vec<String> {
        let mut v = Vec::new();
        if use_n {
            v.push("-n".to_string());
        }
        v.push("-o".to_string());
        v.push("BatchMode=yes".to_string());
        v.push("-o".to_string());
        v.push("ConnectTimeout=8".to_string());
        if let Some(id) = &self.identity {
            if id.is_file() {
                v.push("-i".to_string());
                v.push(id.to_string_lossy().to_string());
                v.push("-o".to_string());
                v.push("IdentitiesOnly=yes".to_string());
            }
        }
        v.push("--".to_string());
        v.push(self.host.clone());
        v
    }

    fn ssh_output(
        &self,
        remote_cmds: &[&str],
        stdin: Option<&[u8]>,
        use_n: bool,
    ) -> Result<Vec<u8>, BridgeError> {
        let mut cmd = Command::new("ssh");
        for a in self.ssh_base(use_n) {
            cmd.arg(a);
        }
        for r in remote_cmds {
            cmd.arg(r);
        }
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            BridgeError::NotReachable(format!("ssh spawn failed: {e}"))
        })?;
        if let Some(body) = stdin {
            if let Some(mut sin) = child.stdin.take() {
                sin.write_all(body)
                    .map_err(|e| BridgeError::Remote(e.to_string()))?;
            }
        }
        let out = child
            .wait_with_output()
            .map_err(|e| BridgeError::Remote(e.to_string()))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            if std::env::var_os("MESSAGES_DEBUG").is_some() {
                eprintln!(
                    "messages-control ssh failed code={} stderr={}",
                    out.status.code().unwrap_or(-1),
                    err.trim()
                );
            }
            let code = out.status.code().unwrap_or(1);
            if code == 69 || code == 255 || err.contains("unreachable") {
                return Err(BridgeError::NotReachable("the Mac is offline".into()));
            }
            return Err(BridgeError::Remote(
                err.trim().chars().take(240).collect(),
            ));
        }
        Ok(out.stdout)
    }
}

fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".into();
    }
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@:".contains(c))
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub fn messages_vec(v: &serde_json::Value) -> Vec<serde_json::Value> {
    match v {
        serde_json::Value::Array(a) => a.clone(),
        _ => vec![],
    }
}

pub fn read_file_cap(path: &Path, max: u64) -> Result<Vec<u8>, BridgeError> {
    let meta = std::fs::metadata(path).map_err(|e| BridgeError::Remote(e.to_string()))?;
    if meta.len() > max {
        return Err(BridgeError::Remote("attachment too large".into()));
    }
    std::fs::read(path).map_err(|e| BridgeError::Remote(e.to_string()))
}

pub const ATTACH_MAX: u64 = 100 * 1024 * 1024;
