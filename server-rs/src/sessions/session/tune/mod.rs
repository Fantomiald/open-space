//! Settings, name, remote control: what the user changes of a session or asks of it beside its turns, and what Atrium
//! keeps on it (server/session.ts).

mod branch;
mod names;
mod remote;
mod settings;
mod shelf;
mod shell;
#[cfg(test)]
mod tests;
mod upkeep;
mod views;

use std::time::Duration;

use serde_json::Value;

use crate::base::json::Json;

/// How long a process asked to go is given.
const GRACE_STOP: Duration = Duration::from_millis(2000);

/// The fields of a control request, written with `json!`.
fn request(fields: Value) -> Json {
    match fields {
        Value::Object(fields) => fields,
        _ => Json::new(),
    }
}

/// A text of Claude Code's answer, "" when it is none.
fn text_of(answer: &Json, key: &str) -> String {
    answer.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}
