//! The cases of the page's tests (src/state/*.test.ts), each with its title, on made up sessions.

mod list_groups;
mod machines;
mod pending;
mod projects;
mod queue;
mod recap;
mod search;
mod settings_index;
mod starts;
mod status;
mod worktrees;

use serde_json::{Value, json};

use crate::protocol::Session;

/// A value of the protocol, written as the server writes it.
fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("a value of the protocol")
}

/// `base` with the fields of `more` over its own.
fn with(mut base: Value, more: Value) -> Value {
    for (key, value) in more.as_object().expect("an object") {
        base[key] = value.clone();
    }
    base
}

/// A session of one turn, with what `more` says instead.
fn session(id: &str, state: &str, more: Value) -> Session {
    let base = json!({ "id": id, "name": id, "cwd": format!("/work/{id}"), "state": state, "stateSince": 1000, "createdAt": 0, "turns": 1, "lastSeq": 5 });
    read(with(base, more))
}

fn ids<'a>(sessions: impl IntoIterator<Item = &'a &'a Session>) -> Vec<&'a str> {
    sessions.into_iter().map(|session| session.id.as_str()).collect()
}
