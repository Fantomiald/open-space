//! The tests of the old `machines.test.ts`, machine-link.test.ts and machine-messages.test.ts, with a machine made of the
//! server's own web server and linked devices.

mod link;
mod machines;
mod messages;
mod stand_in;

pub use stand_in::*;

use serde_json::{Value, json};

/// A session as the server tells it, with what its required fields need, and `more`.
pub fn session(id: &str, more: Value) -> Value {
    let mut session = json!({
        "id": id, "name": "Lina", "cwd": "/home/lina/work", "model": "", "activeModel": "", "permissionMode": "auto", "state": "wait",
        "stateSince": 1, "createdAt": 1, "turns": 0, "permissions": [], "subagents": [], "command": "", "lastMessage": "", "resumable": true, "lastSeq": 0
    });
    session.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    session
}
