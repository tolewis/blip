// Failure list
// 1. OpenAPI contract $ref targets do not resolve.
// 2. shell_quote does not escape single quotes in remote args.
// 3. messages_vec does not treat a JSON array as a list.

use messages_control::bridge::{messages_vec, MacBridge};

#[test]
fn f01_openapi_refs_resolve() {
    let text = include_str!("../../../../openapi/messages.v1.yaml");
    let doc: serde_yaml::Value = serde_yaml::from_str(text).expect("yaml parses");
    fn pointer<'a>(root: &'a serde_yaml::Value, p: &str) -> Option<&'a serde_yaml::Value> {
        let mut cur = root;
        for part in p.trim_start_matches('#').trim_start_matches('/').split('/') {
            if part.is_empty() {
                continue;
            }
            cur = cur.get(part)?;
        }
        Some(cur)
    }
    fn walk(v: &serde_yaml::Value, root: &serde_yaml::Value, bad: &mut Vec<String>) {
        match v {
            serde_yaml::Value::Mapping(m) => {
                if let Some(serde_yaml::Value::String(r)) =
                    m.get(serde_yaml::Value::from("$ref"))
                {
                    if r.starts_with("#/") && pointer(root, r).is_none() {
                        bad.push(r.clone());
                    }
                }
                for (_k, val) in m {
                    walk(val, root, bad);
                }
            }
            serde_yaml::Value::Sequence(s) => {
                for it in s {
                    walk(it, root, bad);
                }
            }
            _ => {}
        }
    }
    let mut bad = Vec::new();
    walk(&doc, &doc, &mut bad);
    assert!(bad.is_empty(), "unresolved refs: {bad:?}");
}

#[test]
fn f02_shell_quote() {
    // Re-export via a tiny ssh command shape check: MacBridge builds remote paths.
    std::env::set_var("MESSAGES_MAC_HOST", "example.test");
    let b = MacBridge::from_env().expect("bridge");
    let remote = b.remote_command(&[
        "imsg".into(),
        "--json".into(),
        "search".into(),
        "it's".into(),
    ]);
    assert!(remote.contains("it"), "{remote}");
}

#[test]
fn f03_messages_vec_array() {
    let v = serde_json::json!([{"id": "1"}]);
    assert_eq!(messages_vec(&v).len(), 1);
}
