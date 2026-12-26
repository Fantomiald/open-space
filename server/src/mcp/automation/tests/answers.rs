//! What the tools that change something answer: what changed for a session, the whole for the external program.

use std::rc::Rc;

use serde_json::{Value, json};

use super::*;
use crate::mcp::server::McpServer;

/// The single block a saving tool answers a session with: compact, with no token.
async fn answer(server: &McpServer, name: &str, args: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let result = server.handle(&s1(), &body.to_string()).await.json.unwrap()["result"].clone();
    let content = result["content"].as_array().unwrap();
    let text = content[0]["text"].as_str().unwrap();
    assert!(result.get("isError").is_none(), "{text}");
    assert_eq!(content.len(), 1);
    assert!(!text.contains("secret-token") && !text.contains('\n'), "no token, no indentation: {text}");
    parsed(text)
}

fn nightly() -> Value {
    json!({ "name": "Nightly", "prompt": "Check the house.", "kind": "cron", "cron": "0 8 * * *", "cwd": "/work/app" })
}

/// What update_trigger answers when only these changed.
fn changes(changed: Value) -> Value {
    json!({ "id": TRIGGER, "name": "Nightly", "changed": changed })
}

/// says of a new trigger what differs from the default, with its folder and mode
#[tokio::test]
async fn says_what_differs_of_a_new_trigger() {
    let (_, server) = made();
    let changed = json!({ "cwd": "/work/app", "permissionMode": "auto", "name": "Nightly", "prompt": "Check the house.", "cron": "0 8 * * *" });
    assert_eq!(answer(&server, "create_trigger", nightly()).await, changes(changed));
}

/// shows the mode lowered to the session's own at creation
#[tokio::test]
async fn shows_the_lowered_mode() {
    let (api, server) = made();
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s1", "name": "Ines", "permissionMode": "manual" })));
    let mut asked = nightly();
    asked["permissionMode"] = json!("auto");
    assert_eq!(answer(&server, "create_trigger", asked).await["changed"]["permissionMode"], "manual");
}

/// says of a changed trigger the fields that changed, turned on or off included
#[tokio::test]
async fn says_what_changed_of_a_trigger() {
    let (_, server) = made();
    ok(&server, &s1(), "create_trigger", nightly()).await;
    let off = answer(&server, "update_trigger", json!({ "id": TRIGGER, "enabled": false })).await;
    assert_eq!(off, changes(json!({ "enabled": false })));
    assert!(off.to_string().len() < 400, "under 100 tokens");
    let restrict = json!({ "plugins": [], "mcpServers": ["slack"], "claudeMd": [], "skills": [], "autoMemoryOff": false });
    assert_eq!(answer(&server, "update_trigger", json!({ "id": TRIGGER, "restrict": { "mcpServers": ["slack"] } })).await, changes(json!({ "restrict": restrict })));
    // the bots by name
    assert_eq!(answer(&server, "update_trigger", json!({ "id": TRIGGER, "messengers": ["@work_team_bot"] })).await, changes(json!({ "messengers": ["Work"] })));
    assert_eq!(answer(&server, "update_trigger", json!({ "id": TRIGGER, "enabled": false, "prompt": "Check the house." })).await, changes(json!({})));
}

/// says a long value by its length, and a refused change is refused as before
#[tokio::test]
async fn says_a_long_value_by_its_length() {
    let (_, server) = made();
    ok(&server, &s1(), "create_trigger", nightly()).await;
    let long = answer(&server, "update_trigger", json!({ "id": TRIGGER, "prompt": "x".repeat(5000) })).await;
    assert_eq!(long, changes(json!({ "prompt": "(5,000 characters)" })));
    assert_eq!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "allowedTools": ["Edit"] })).await, said().rules_from_page);
}

/// keeps the external program on the whole trigger, indented
#[tokio::test]
async fn gives_the_external_program_the_whole_trigger() {
    let (api, server) = made();
    let whole = || {
        let mut trigger = json!(trigger_of(&api, TRIGGER));
        trigger.as_object_mut().unwrap().remove("token");
        trigger["lastRuns"] = json!([]);
        trigger
    };
    for (name, args) in [("create_trigger", nightly()), ("update_trigger", json!({ "id": TRIGGER, "enabled": false }))] {
        let text = ok(&server, &EXTERNAL, name, args).await;
        assert!(text.starts_with("{\n  \""), "{text}");
        assert_eq!(parsed(&text), whole());
    }
}

fn pipelines() -> (Rc<FakeApi>, McpServer) {
    let (api, server) = made();
    api.keeps_teams.set(true);
    (api, server)
}

fn release() -> Value {
    json!({ "name": "Release", "cwd": "/work/app", "lead": { "name": "Nora" }, "members": [{ "name": "Dev", "prompt": "Build it." }, { "name": "QA", "prompt": "Test it.", "after": ["Dev"] }] })
}

/// says of a new pipeline its folder, mode and agents
#[tokio::test]
async fn says_of_a_new_pipeline_its_folder_mode_and_agents() {
    let (_, server) = pipelines();
    let expected = json!({ "id": TEAM, "name": "Release", "cwd": "/work/app", "permissionMode": "auto", "agents": ["Dev", "QA"] });
    assert_eq!(answer(&server, "create_pipeline", release()).await, expected);
}

/// says of a changed pipeline what changed, and of its agents who and which fields
#[tokio::test]
async fn says_what_changed_of_a_pipeline() {
    let (_, server) = pipelines();
    ok(&server, &s1(), "create_pipeline", release()).await;
    let changed = |changed: Value| json!({ "id": TEAM, "name": "Release", "changed": changed });
    assert_eq!(answer(&server, "update_pipeline", json!({ "id": TEAM, "note": "back, QA" })).await, changed(json!({ "note": "back, QA" })));
    assert_eq!(answer(&server, "update_pipeline", json!({ "id": TEAM, "name": "Release", "members": release()["members"] })).await, changed(json!({})));
    // Dev given back without its prompt, QA left out, Docs new
    let members = json!({ "id": TEAM, "members": [{ "name": "dev" }, { "name": "Docs", "after": ["dev"] }] });
    let said = answer(&server, "update_pipeline", members).await;
    assert_eq!(said["changed"], json!({ "members": { "added": ["Docs"], "removed": ["QA"], "changed": { "dev": ["name", "prompt"] } } }));
    let lead = json!({ "id": TEAM, "lead": { "name": "Nora", "prompt": "y".repeat(300) } });
    assert_eq!(answer(&server, "update_pipeline", lead).await["changed"], json!({ "lead": "(350 characters)" }));
}

/// keeps the external program on the whole pipeline, indented
#[tokio::test]
async fn gives_the_external_program_the_whole_pipeline() {
    let (_, server) = pipelines();
    for (name, args) in [("create_pipeline", release()), ("update_pipeline", json!({ "id": TEAM, "note": "n" }))] {
        let text = ok(&server, &EXTERNAL, name, args).await;
        assert!(text.starts_with("{\n  \""), "{text}");
        let keys: Vec<String> = parsed(&text).as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["id", "name", "note", "cwd", "permissionMode", "account", "spawned", "lead", "members", "lastRun"]);
    }
}

#[tokio::test]
async fn shows_a_pipeline_by_first_names_with_its_last_run() {
    let (api, server) = pipelines();
    let team = json!({ "name": "Release", "cwd": "/work/app", "lead": { "name": "Nora" }, "members": [
        { "name": "Dev" }, { "name": "QA", "after": ["Dev"], "afterKo": ["Dev"], "wait": { "kind": "pullRequest", "event": "merged", "from": "Dev" } },
    ] });
    ok(&server, &s1(), "create_pipeline", team).await;
    api.team_runs.borrow_mut()[0] = fake::run(json!({ "id": "run1", "teamId": TEAM, "at": 1_700_000_000_123_i64, "task": "é".repeat(300), "ended": true }));
    let whole = parsed(&ok(&server, &s1(), "list_pipelines", json!({ "ids": ["release"] })).await)[0].clone();
    let qa = &whole["members"][1];
    assert_eq!(json!([qa["after"], qa["afterKo"], qa["wait"]["from"], qa.get("id")]), json!([["Dev"], ["Dev"], "Dev", null]));
    assert_eq!(whole["lastRun"], json!({ "at": "2023-11-14T22:13:20.123Z", "task": "é".repeat(200), "ended": true }));
}
