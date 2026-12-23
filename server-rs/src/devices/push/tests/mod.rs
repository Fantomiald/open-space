//! server/push.test.ts, apns.test.ts, glance.test.ts and notifier.test.ts.

mod apns;
mod glance;
mod http2;
mod https;
mod notifier;
mod sender;
mod web;

use shared::types::{AttentionKind, PermissionPrompt, SessionInfo};

/// A session as the tests of the old server make it, `changes` over it.
pub fn session(changes: serde_json::Value) -> SessionInfo {
    let mut session = serde_json::json!({
        "id": "s1", "name": "api-refactor", "cwd": "/w", "model": "", "activeModel": "", "permissionMode": "auto", "state": "perm",
        "stateSince": 0, "createdAt": 0, "turns": 1, "permissions": [prompt(serde_json::json!({}))], "subagents": [], "command": "",
        "lastMessage": "", "resumable": true, "lastSeq": 1,
    });
    merge(&mut session, changes);
    serde_json::from_value(session).expect("a session")
}

pub fn prompt(changes: serde_json::Value) -> serde_json::Value {
    let mut prompt = serde_json::json!({ "requestId": "r1", "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": true });
    merge(&mut prompt, changes);
    prompt
}

pub fn permission(changes: serde_json::Value) -> PermissionPrompt {
    serde_json::from_value(prompt(changes)).expect("a prompt")
}

pub fn question() -> serde_json::Value {
    prompt(serde_json::json!({ "questions": [{ "question": "Which?", "header": "Which", "options": [], "multiSelect": false }] }))
}

fn merge(into: &mut serde_json::Value, changes: serde_json::Value) {
    if let serde_json::Value::Object(changes) = changes {
        into.as_object_mut().expect("an object").extend(changes);
    }
}

pub const PERMISSION: AttentionKind = AttentionKind::Permission;

/// Runs what starts tasks of its own.
pub async fn local<T>(test: impl Future<Output = T>) -> T {
    tokio::task::LocalSet::new().run_until(test).await
}

/// What a script of Node prints, with `args`.
pub fn node(script: &str, args: &[&str]) -> Vec<u8> {
    let done = std::process::Command::new("node")
        .args(["--input-type=module", "-e", script])
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .output()
        .unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    done.stdout
}
