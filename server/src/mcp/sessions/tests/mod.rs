//! The tools of this folder on a made-up Snowkite, the tests of the old `mcp.test.ts` about them carried over.

mod arrived;
mod create;
mod live;
mod mods;
mod rules;
mod sections;
mod settings;
mod work;

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::SessionInfo;

use super::SessionTools;
use crate::i18n::TriggersMcp;
use crate::i18n::st;
use crate::mcp::server::fake::{self, FakeApi};
use crate::mcp::server::{Caller, McpServer};

pub(super) fn said() -> &'static TriggersMcp {
    &st().triggers.mcp
}

/// The one session of most tests of the old server: `s5`, a trigger's run that waits for three answers.
pub(super) fn hugo() -> SessionInfo {
    fake::session(json!({
        "id": "s5", "name": "Hugo", "state": "perm", "trigger": { "id": "abcdef1234", "name": "Jira" },
        "permissions": [
            { "requestId": "r1", "who": "Hugo", "tool": "Bash", "detail": "npm install", "canAlways": false },
            { "requestId": "r2", "who": "Hugo", "tool": "AskUserQuestion", "detail": "", "canAlways": false,
              "questions": [{ "question": "Which?", "header": "Pick", "options": [{ "label": "A", "description": "" }], "multiSelect": false }] },
            { "requestId": "r3", "who": "Hugo", "tool": "Bash", "detail": "Stripe", "canAlways": false, "secrets": ["STRIPE_KEY"] },
        ],
    }))
}

/// A server over `s5` alone, three accounts and one bot. The calling session `s1` is not listed, as in the old tests.
pub(super) fn made() -> (Rc<FakeApi>, McpServer) {
    let api = Rc::new(FakeApi::default());
    *api.sessions.borrow_mut() = vec![hugo()];
    api.addresses.borrow_mut().push(("s5".into(), "Jira 3".into()));
    *api.last_words.borrow_mut() = "Plan ready.".into();
    api.team_runs.borrow_mut().push(fake::run(json!({ "id": "run1", "teamName": "Release" })));
    api.accounts.borrow_mut().list = vec![
        serde_json::from_value(
            json!({ "id": "", "name": "", "email": "julien@example.com", "plan": "max", "loggedIn": true, "quota": { "fiveHour": 0.42, "resetsAt": null, "windows": [] } }),
        )
        .unwrap(),
        serde_json::from_value(json!({ "id": "perso", "name": "Perso", "email": "perso@example.com", "loggedIn": true, "quota": null })).unwrap(),
        serde_json::from_value(json!({ "id": "pote", "name": "Pote", "loggedIn": false, "quota": null })).unwrap(),
    ];
    let server = McpServer::new(api.clone(), vec![Box::new(SessionTools)], "1.0.0".into());
    (api, server)
}

/// The same with these sessions in place of `s5`.
pub(super) fn among(sessions: Vec<Value>) -> (Rc<FakeApi>, McpServer) {
    let (api, server) = made();
    *api.sessions.borrow_mut() = sessions.into_iter().map(fake::session).collect();
    (api, server)
}

pub(super) fn s1() -> Caller {
    Caller::Session("s1".into())
}

pub(super) fn session_of(id: &str) -> Caller {
    Caller::Session(id.into())
}

pub(super) fn bot() -> Caller {
    Caller::Messenger("bot00001".into())
}

pub(super) const EXTERNAL: Caller = Caller::External;

/// What the tools did to Snowkite, a line each.
pub(super) fn done(api: &FakeApi) -> Vec<String> {
    api.done.borrow().clone()
}

/// The text of a tool's answer, and whether it is an error.
pub(super) async fn tool(server: &McpServer, caller: &Caller, name: &str, args: Value) -> (String, bool) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let result = server.handle(caller, &body.to_string()).await.json.unwrap()["result"].clone();
    (result["content"][0]["text"].as_str().unwrap().to_owned(), result["isError"] == true)
}

/// The answer of a call that must pass.
pub(super) async fn ok(server: &McpServer, caller: &Caller, name: &str, args: Value) -> String {
    let (text, error) = tool(server, caller, name, args.clone()).await;
    assert!(!error, "{name} {args}: {text}");
    text
}

/// The words of a call that must be refused.
pub(super) async fn refused(server: &McpServer, caller: &Caller, name: &str, args: Value) -> String {
    let (text, error) = tool(server, caller, name, args.clone()).await;
    assert!(error, "{name} {args}: {text}");
    text
}

pub(super) fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| panic!("not JSON: {text}"))
}

pub(super) async fn answer(server: &McpServer, caller: &Caller, name: &str, args: Value) -> Value {
    parsed(&ok(server, caller, name, args).await)
}
