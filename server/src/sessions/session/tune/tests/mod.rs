//! The tests of the old `sessions.test.ts` on a session's settings, name and Remote Control, on the core's scripted process.

mod names;
mod process;
mod settings;
mod shelf;

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::WorkerCli;

use crate::sessions::session::Session;
pub(super) use crate::sessions::session::core::tests::*;

/// What the process was asked, without what the session asks on its own: the usage of the header, the title.
pub(super) fn controls(process: &FakeProcess) -> Vec<Value> {
    process.controls.borrow().iter().filter(|request| request["subtype"] != "get_usage" && request["subtype"] != "generate_session_title").cloned().collect()
}

pub(super) fn asked(process: &FakeProcess, subtype: &str) -> Vec<Value> {
    process.controls.borrow().iter().filter(|request| request["subtype"] == subtype).cloned().collect()
}

pub(super) fn subtypes(process: &FakeProcess) -> Vec<String> {
    controls(process).iter().map(|request| request["subtype"].as_str().unwrap_or_default().to_owned()).collect()
}

/// An answer of the session's own agent, with what it used.
pub(super) fn answer(model: &str, input: u64, output: u64) -> Value {
    json!({ "type": "assistant", "message": { "id": format!("msg_{model}_{input}_{output}"), "model": model, "usage": { "input_tokens": input, "output_tokens": output }, "content": [{ "type": "text", "text": "Working" }] } })
}

pub(super) fn run(context: &Context) {
    context.session.set().info.trigger = Some(serde_json::from_value(json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap());
}

pub(super) fn on_codex(context: &Context) {
    context.session.set().info.provider = Some(serde_json::from_value::<WorkerCli>(json!("codex")).unwrap());
}

/// The server starts again: the session is read back from what was saved of it.
pub(super) async fn restarted(context: Context) -> Context {
    context.session.shutdown().await;
    let saved = serde_json::to_string(&context.info()).unwrap();
    let session = Session::new(serde_json::from_str(&saved).unwrap(), Rc::new(context.deps.clone()));
    Context { deps: context.deps, session }
}
