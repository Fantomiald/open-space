//! The tools of this folder on a made-up Snowkite, the tests of the old `mcp.test.ts` about them carried over.

mod agents;
mod answers;
mod pipelines;
mod rights;
mod scripts;
mod triggers;

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{PermissionMode, Team, Trigger};

use super::AutomationTools;
use crate::i18n::TriggersMcp;
use crate::i18n::st;
use crate::mcp::server::fake::{self, FakeApi};
use crate::mcp::server::{Caller, McpServer};

pub(super) const TRIGGER: &str = "abcdef1234";
pub(super) const TEAM: &str = "abcdefgh12";

pub(super) fn said() -> &'static TriggersMcp {
    &st().triggers.mcp
}

/// The one session there is: `s5`, a run of the trigger `abcdef1234`. The session that calls, `s1`, is not listed, as in
/// most tests of the old server.
pub(super) fn hugo() -> shared::types::SessionInfo {
    fake::session(json!({ "id": "s5", "name": "Hugo", "state": "perm", "trigger": { "id": TRIGGER, "name": "Jira" } }))
}

pub(super) fn made() -> (Rc<FakeApi>, McpServer) {
    let api = Rc::new(FakeApi::default());
    *api.sessions.borrow_mut() = vec![hugo()];
    *api.bots.borrow_mut() = vec![crate::mcp::server::Bot { id: "bot00001".into(), name: "Work".into(), username: Some("work_team_bot".into()) }];
    api.team_runs.borrow_mut().push(fake::run(json!({ "id": "run1", "teamName": "Release" })));
    api.accounts.borrow_mut().list = vec![
        serde_json::from_value(json!({ "id": "", "name": "", "email": "julien@example.com", "plan": "max", "loggedIn": true, "quota": null })).unwrap(),
        serde_json::from_value(json!({ "id": "perso", "name": "Perso", "email": "perso@example.com", "loggedIn": true, "quota": null })).unwrap(),
        serde_json::from_value(json!({ "id": "pote", "name": "Pote", "loggedIn": false, "quota": null })).unwrap(),
    ];
    let server = McpServer::new(api.clone(), vec![Box::new(AutomationTools)], "1.0.0".into());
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

/// A trigger saved as the store reads it.
pub(super) fn a_trigger(id: &str, fields: Value) -> Trigger {
    let mut raw = json!({ "name": id, "cwd": "/work/app", "prompt": "Go", "kind": "webhook" });
    for (key, value) in fields.as_object().unwrap() {
        raw[key] = value.clone();
    }
    let input = shared::automation::triggers::parse_trigger_input(&raw, &shared::automation::triggers::default_trigger()).unwrap();
    let mut saved = fake::trigger(json!({ "id": id, "token": "secret-token-".repeat(4), "createdAt": 1 }));
    saved.input = input;
    saved
}

pub(super) fn a_member(id: &str, name: &str, fields: Value) -> Value {
    let mut member = json!({ "id": id, "name": name, "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [] });
    for (key, value) in fields.as_object().unwrap() {
        member[key] = value.clone();
    }
    member
}

pub(super) fn a_team(id: &str, name: &str, mode: PermissionMode, members: Vec<Value>) -> Team {
    fake::team(json!({ "id": id, "name": name, "permissionMode": mode, "members": members }))
}

pub(super) fn trigger_of(api: &FakeApi, id: &str) -> Trigger {
    api.triggers.borrow().iter().find(|trigger| trigger.id == id).cloned().unwrap()
}
