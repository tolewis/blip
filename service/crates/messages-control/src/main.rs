use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use messages_control::bridge::{messages_vec, read_file_cap, ATTACH_MAX, BridgeError, MacBridge};
use serde::Deserialize;
use serde_json::json;

struct Ctx {
    bridge: MacBridge,
    token: Option<String>,
    data_dir: PathBuf,
}

type Shared = Arc<Ctx>;

#[tokio::main]
async fn main() {
    let bridge = MacBridge::from_env().expect("MESSAGES_MAC_HOST");
    let token = std::env::var("MESSAGES_TOKEN").ok().filter(|s| !s.is_empty());
    let data_dir = std::env::var("MESSAGES_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".local/share/messages-control")
        });
    let _ = std::fs::create_dir_all(data_dir.join("attachments"));
    let ctx = Arc::new(Ctx {
        bridge,
        token,
        data_dir,
    });
    let app = Router::new()
        .route("/health", get(health))
        .route("/v1/chats", get(chats_list))
        .route("/v1/chats/{chat_id}/messages", get(chat_messages))
        .route("/v1/contacts/{query}/messages/latest", get(contact_latest))
        .route("/v1/contacts/{query}/messages", get(contact_messages))
        .route("/v1/messages/search", get(messages_search))
        .route("/v1/messages/{message_id}", get(message_get))
        .route(
            "/v1/attachments/{attachment_id}/fetch",
            post(attachment_fetch),
        )
        .route("/v1/messages/{message_id}/delivery", get(message_delivery))
        .route("/v1/messages/watch", get(messages_watch))
        .route("/v1/contacts/resolve", get(contacts_resolve))
        .route("/v1/contacts/reverse", get(contacts_reverse))
        .route("/v1/messages/send", post(messages_send))
        .with_state(ctx);
    let bind = std::env::var("MESSAGES_BIND").unwrap_or_else(|_| "127.0.0.1:8030".into());
    let addr: SocketAddr = bind.parse().expect("MESSAGES_BIND");
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    eprintln!("messages-control listening on {}", addr);
    axum::serve(listener, app).await.expect("serve");
}

fn auth(headers: &HeaderMap, token: &Option<String>) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    if token.is_none() {
        return Ok(());
    }
    let want = token.as_deref().unwrap();
    let got = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("");
    if got == want {
        Ok(())
    } else {
        Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({"ok": false, "error": "unauthorized"})),
        ))
    }
}

fn map_err(e: BridgeError) -> (StatusCode, Json<serde_json::Value>) {
    match e {
        BridgeError::NotReachable(d) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"ok": false, "error": "not_reachable", "detail": d})),
        ),
        BridgeError::Config(d) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"ok": false, "error": "config", "detail": d})),
        ),
        BridgeError::Remote(d) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": "upstream", "detail": d})),
        ),
        BridgeError::Json(d) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": "bad_json", "detail": d})),
        ),
    }
}

async fn health(State(ctx): State<Shared>) -> impl IntoResponse {
    let mac_reachable = ctx.bridge.probe().is_ok();
    Json(json!({
        "ok": true,
        "service": "messages-control",
        "mac_reachable": mac_reachable,
    }))
}

async fn chats_list(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<LimitQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let n = q.limit.unwrap_or(30).clamp(1, 200);
    let raw = ctx
        .bridge
        .imsg_json(&["chats", &n.to_string()])
        .map_err(map_err)?;
    Ok(Json(json!({"chats": messages_vec(&raw)})))
}

async fn chat_messages(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(chat_id): Path<String>,
    Query(q): Query<LimitQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let n = q.limit.unwrap_or(50).clamp(1, 500);
    let raw = ctx
        .bridge
        .imsg_json_rich(&["thread", "", &n.to_string(), "--chat", &chat_id])
        .map_err(map_err)?;
    let msgs = messages_vec(&raw);
    Ok(Json(json!({"messages": msgs})))
}

async fn contact_latest(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(query): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let handle = resolve_handle(&ctx, &query)?;
    let raw = ctx
        .bridge
        .imsg_json_rich(&["from", &handle, "1"])
        .map_err(map_err)?;
    let msgs = messages_vec(&raw);
    let message = msgs.last().cloned().unwrap_or(serde_json::Value::Null);
    Ok(Json(json!({"message": message})))
}

async fn contact_messages(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(query): Path<String>,
    Query(q): Query<LimitQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let handle = resolve_handle(&ctx, &query)?;
    let n = q.limit.unwrap_or(50).clamp(1, 500);
    let raw = ctx
        .bridge
        .imsg_json_rich(&["thread", &handle, &n.to_string()])
        .map_err(map_err)?;
    Ok(Json(json!({"messages": messages_vec(&raw)})))
}

async fn messages_search(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<SearchQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let limit_s = limit.to_string();
    let mut args: Vec<String> = vec!["search".into(), q.q.clone(), limit_s];
    if let Some(d) = q.days {
        args.push("--since-days".into());
        args.push(d.to_string());
    }
    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let raw = ctx.bridge.imsg_json(&arg_refs).map_err(map_err)?;
    let msgs = messages_vec(&raw);
    Ok(Json(json!({"messages": msgs})))
}

async fn message_get(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let raw = ctx
        .bridge
        .imsg_json_rich(&["message", &message_id])
        .map_err(map_err)?;
    let msgs = messages_vec(&raw);
    let message = msgs
        .first()
        .cloned()
        .ok_or((
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": "not_found"})),
        ))?;
    Ok(Json(json!({"message": message})))
}

async fn attachment_fetch(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(attachment_id): Path<String>,
    Query(q): Query<JpegQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let jpeg = q.jpeg.unwrap_or(true);
    let mut args = vec!["attachment", &attachment_id];
    if jpeg {
        args.push("--jpeg");
    }
    let bytes = ctx.bridge.imsg_bytes(&args).map_err(map_err)?;
    let path = ctx
        .data_dir
        .join("attachments")
        .join(format!("{}.bin", attachment_id));
    std::fs::write(&path, &bytes).map_err(|e| map_err(BridgeError::Remote(e.to_string())))?;
    let mime = if jpeg {
        "image/jpeg"
    } else {
        "application/octet-stream"
    };
    Ok(Json(json!({
        "path": path.to_string_lossy(),
        "mime": mime,
        "bytes": bytes.len(),
    })))
}

async fn message_delivery(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let raw = ctx
        .bridge
        .imsg_json_rich(&["message", &message_id])
        .map_err(map_err)?;
    let m = messages_vec(&raw)
        .first()
        .cloned()
        .ok_or((
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": "not_found"})),
        ))?;
    let from_me = m.get("from_me").and_then(|v| v.as_bool()).unwrap_or(false);
    let read = m.get("read").and_then(|v| v.as_bool()).unwrap_or(false);
    let read_at = m.get("read_at").cloned().unwrap_or(serde_json::Value::Null);
    let error = m.get("error").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let delivered = from_me && error == 0;
    Ok(Json(json!({
        "message_id": message_id,
        "from_me": from_me,
        "read": read,
        "read_at": read_at,
        "error": error,
        "delivered": delivered,
    })))
}

async fn messages_watch(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<WatchQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 100);
    let raw = ctx
        .bridge
        .imsg_json_rich(&["recent", &limit.to_string()])
        .map_err(map_err)?;
    let mut msgs = messages_vec(&raw);
    if let Some(cur) = &q.cursor {
        let cid = cur.parse::<i64>().unwrap_or(0);
        msgs.retain(|m| {
            m.get("id")
                .and_then(|v| v.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| v.as_i64()))
                .unwrap_or(0)
                > cid
        });
    }
    let cursor = msgs
        .last()
        .and_then(|m| m.get("id"))
        .map(|v| v.to_string())
        .unwrap_or_else(|| q.cursor.clone().unwrap_or_default());
    Ok(Json(json!({"messages": msgs, "cursor": cursor})))
}

async fn contacts_resolve(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<NameQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let raw = ctx
        .bridge
        .contacts_json(&["find", &q.name, "20"])
        .map_err(map_err)?;
    Ok(Json(json!({"contacts": messages_vec(&raw)})))
}

async fn contacts_reverse(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HandleQ>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let raw = ctx
        .bridge
        .contacts_json(&["lookup", &q.handle])
        .map_err(map_err)?;
    let contact = if raw.is_null() {
        serde_json::Value::Null
    } else {
        raw
    };
    Ok(Json(json!({"contact": contact})))
}

#[derive(Deserialize)]
struct SendBody {
    to_handle: Option<String>,
    to_contact_name: Option<String>,
    chat_id: Option<String>,
    text: Option<String>,
    attachment_path: Option<String>,
    attachment_name: Option<String>,
}

async fn messages_send(
    State(ctx): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<SendBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    auth(&headers, &ctx.token)?;
    let mut remote_args: Vec<String> = vec!["--yes".into()];
    if let Some(cid) = &body.chat_id {
        remote_args.push("--chat-id".into());
        remote_args.push(cid.clone());
    } else if let Some(h) = &body.to_handle {
        remote_args.push("--to".into());
        remote_args.push(h.clone());
    } else if let Some(name) = &body.to_contact_name {
        let handle = resolve_handle(&ctx, name)?;
        remote_args.push("--to".into());
        remote_args.push(handle);
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "target_required"})),
        ));
    }
    let mut parts = Vec::new();
    let mut stdin: Option<Vec<u8>> = None;
    if let Some(path) = &body.attachment_path {
        let p = PathBuf::from(path);
        let bytes = read_file_cap(&p, ATTACH_MAX).map_err(map_err)?;
        let name = body
            .attachment_name
            .clone()
            .unwrap_or_else(|| p.file_name().unwrap_or_default().to_string_lossy().to_string());
        remote_args.push("--file-stdin".into());
        remote_args.push("--name".into());
        remote_args.push(name);
        remote_args.push("--file-bytes".into());
        remote_args.push(bytes.len().to_string());
        if let Some(t) = &body.text {
            remote_args.push("--text-stdin-bytes".into());
            remote_args.push(t.len().to_string());
            let mut buf = t.as_bytes().to_vec();
            buf.extend_from_slice(&bytes);
            stdin = Some(buf);
        } else {
            stdin = Some(bytes);
        }
    } else if let Some(t) = &body.text {
        remote_args.push(t.clone());
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "body_required"})),
        ));
    }
    let arg_refs: Vec<&str> = remote_args.iter().map(|s| s.as_str()).collect();
    let out = ctx
        .bridge
        .send_text(&arg_refs, stdin.as_deref())
        .map_err(map_err)?;
    parts.push(out);
    let recent = ctx
        .bridge
        .imsg_json_rich(&["recent", "3"])
        .map_err(map_err)?;
    let message_id = messages_vec(&recent)
        .iter()
        .find(|m| m.get("from_me").and_then(|v| v.as_bool()) == Some(true))
        .and_then(|m| m.get("id").map(|v| v.to_string()));
    Ok(Json(json!({
        "ok": true,
        "parts": parts,
        "message_id": message_id,
    })))
}

fn resolve_handle(
    ctx: &Shared,
    query: &str,
) -> Result<String, (StatusCode, Json<serde_json::Value>)> {
    if query.contains('@') || query.starts_with('+') || query.chars().all(|c| c.is_ascii_digit()) {
        return Ok(query.to_string());
    }
    let raw = ctx
        .bridge
        .contacts_json(&["find", query, "5"])
        .map_err(map_err)?;
    let list = messages_vec(&raw);
    let first = list.first().ok_or((
        StatusCode::NOT_FOUND,
        Json(json!({"ok": false, "error": "contact_not_found"})),
    ))?;
    fn contact_phone(c: &serde_json::Value) -> Option<String> {
        c.get("phones")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|p| {
                p.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| {
                        p.get("number")
                            .and_then(|n| n.as_str())
                            .map(|s| s.to_string())
                    })
            })
    }
    fn contact_email(c: &serde_json::Value) -> Option<String> {
        c.get("emails")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|e| {
                e.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| {
                        e.get("address")
                            .and_then(|n| n.as_str())
                            .map(|s| s.to_string())
                    })
            })
    }
    contact_phone(first)
        .or_else(|| contact_email(first))
        .map(|s| s.to_string())
        .ok_or((
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": "contact_no_handle"})),
        ))
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    days: Option<u32>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct JpegQ {
    jpeg: Option<bool>,
}

#[derive(Deserialize)]
struct WatchQ {
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct NameQ {
    name: String,
}

#[derive(Deserialize)]
struct HandleQ {
    handle: String,
}
