//! A window connected to a server, and to a machine, for the tests of this folder.

use serde_json::{Value, json};

use super::{Change, Notice};
use crate::protocol::parse;
use crate::state::{self, Effects, State};

pub const MACHINE: &str = "abcd1234";
/// A session of that machine.
pub const THERE: &str = "abcd1234_s1";

pub fn session(id: &str) -> Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": "/w" })
}

pub fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

/// Connected, with the session "here".
pub fn connected() -> State {
    let mut state = State::default();
    hear(&mut state, json!({ "t": "hello", "sessions": [session("here")] }));
    state
}

/// The machine is listed in `state` ("online", "offline").
pub fn machines(state: &mut State, status: &str) -> Effects {
    hear(state, json!({ "t": "machines", "machines": [{ "id": MACHINE, "name": "Studio", "state": status }] }))
}

/// Connected, the machine online and having spoken.
pub fn with_machine() -> State {
    let mut state = connected();
    machines(&mut state, "online");
    hear(&mut state, json!({ "t": "machine", "id": MACHINE, "sessions": [session(THERE)], "hello": {} }));
    state
}

pub fn notices(effects: &Effects) -> Vec<Notice> {
    effects
        .changes
        .iter()
        .filter_map(|change| match change {
            state::Change::Workspace(Change::Notice(notice)) => Some(notice.clone()),
            _ => None,
        })
        .collect()
}

/// The types of what is asked of the server.
pub fn asked(effects: &Effects) -> Vec<&str> {
    effects.send.iter().filter_map(|message| message["t"].as_str()).collect()
}
