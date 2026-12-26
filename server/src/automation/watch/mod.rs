//! Runs from elsewhere, and tag rules.

pub mod automata;
#[cfg(test)]
mod automata_tests;
pub mod session_agent;
#[cfg(test)]
mod session_agent_tests;
pub mod spawned;
#[cfg(test)]
mod spawned_tests;
pub mod tag_rules;
#[cfg(test)]
mod tag_rules_tests;
pub mod watcher;
#[cfg(test)]
mod watcher_tests;

/// A session as the server tells it, from the few fields a test cares about.
#[cfg(test)]
fn test_session(changes: serde_json::Value) -> shared::types::SessionInfo {
    let mut session = serde_json::json!({
        "id": "a", "name": "a", "cwd": "/w", "model": "", "activeModel": "", "permissionMode": "manual", "state": "wait",
        "stateSince": 0, "createdAt": 0, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "",
        "resumable": true, "lastSeq": 0,
    });
    for (key, value) in changes.as_object().expect("an object") {
        session[key] = value.clone();
    }
    serde_json::from_value(session).expect("a session")
}
