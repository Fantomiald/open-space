//! The old `devices.test.ts`, device-scope.test.ts, computer-scope.test.ts and tailscale.test.ts.

mod answers;
mod computer_scope;
mod device_scope;
mod devices;
mod rules;
mod tailscale;

use std::sync::LazyLock;

use serde_json::{Value, json};
use shared::types::{ClientMessage, DevicePermissions, ServerMessage};

pub const NONE: DevicePermissions = DevicePermissions { notes: false, files: false, branches: false, triggers: false, preferences: false, full: false };
/// Every permission but full access, which lets everything through.
pub const ALL: DevicePermissions = DevicePermissions { notes: true, files: true, branches: true, triggers: true, preferences: true, full: false };
pub const FULL: DevicePermissions = DevicePermissions { full: true, ..NONE };

/// The lines of contract/samples/, one message each.
pub fn samples(file: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contract/samples").join(file)).unwrap();
    text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

static CLIENT: LazyLock<Vec<Value>> = LazyLock::new(|| samples("client.jsonl"));

/// The sample of a type with the fewest fields: none of the optional ones.
pub fn bare(kind: &str) -> ClientMessage {
    let line = CLIENT.iter().filter(|line| line["t"] == kind).min_by_key(|line| line.to_string().len()).unwrap_or_else(|| panic!("no sample of {kind}"));
    serde_json::from_value(line.clone()).unwrap()
}

pub fn sent(message: Value) -> ClientMessage {
    serde_json::from_value(message.clone()).unwrap_or_else(|error| panic!("{error}: {message}"))
}

pub fn said(message: Value) -> ServerMessage {
    serde_json::from_value(message.clone()).unwrap_or_else(|error| panic!("{error}: {message}"))
}

/// A full sample of the server's, `changes` over its top fields.
pub fn server_sample(kind: &str, changes: Value) -> Value {
    let mut line = samples("server.jsonl").into_iter().find(|line| line["t"] == kind).unwrap_or_else(|| panic!("no sample of {kind}"));
    line.as_object_mut().unwrap().remove("machine");
    line.as_object_mut().unwrap().extend(changes.as_object().cloned().unwrap_or_default());
    line
}

pub fn preferences_sample() -> Value {
    let mut preferences = server_sample("preferences", json!({}))["preferences"].take();
    preferences.as_object_mut().unwrap().remove("agents");
    preferences
}
