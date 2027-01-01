//! What a session makes and starts stays within its own rights: the capped modes and with_approval.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{PermissionMode, TriggerAuthor};

use super::*;
use crate::mcp::server::McpServer;

/// The calling session `s1` in this mode, beside `s5`.
fn within(mode: &str, teams: Vec<Team>) -> (Rc<FakeApi>, McpServer) {
    let (api, server) = made();
    *api.sessions.borrow_mut() = vec![fake::session(json!({ "id": "s1", "name": "Ada", "permissionMode": mode })), hugo()];
    *api.teams.borrow_mut() = teams;
    (api, server)
}

fn app(members: Vec<Value>) -> Team {
    a_team(TEAM, "App", PermissionMode::Auto, members)
}

fn rules() -> Value {
    a_member("m1", "Dev", json!({ "allowedTools": ["Bash(git push *)"] }))
}

fn automation(id: &str, name: &str, fields: Value) -> Trigger {
    let mut saved = a_trigger(id, fields);
    saved.input.name = name.into();
    saved
}

fn launched(api: &FakeApi) -> Vec<String> {
    api.launches.borrow().iter().map(|launch| launch.0.clone()).collect()
}

fn needs(name: &str) -> String {
    (said().needs_approval)(name)
}

/// gives a trigger it creates no freer mode than its own, and the user is told who made it
#[tokio::test]
async fn gives_a_new_trigger_no_freer_mode() {
    let (api, server) = within("acceptEdits", Vec::new());
    let last = || api.triggers.borrow().last().unwrap().input.permission_mode.clone();
    let named = |name: &str, mode: Option<&str>| {
        let mut args = json!({ "name": name, "prompt": "Go", "kind": "webhook" });
        if let Some(mode) = mode {
            args["permissionMode"] = json!(mode);
        }
        args
    };
    ok(&server, &s1(), "create_trigger", named("A", None)).await;
    assert_eq!(last(), PermissionMode::AcceptEdits, "the default mode is above its own");
    ok(&server, &s1(), "create_trigger", named("B", Some("auto"))).await;
    assert_eq!(last(), PermissionMode::AcceptEdits);
    ok(&server, &s1(), "create_trigger", named("C", Some("plan"))).await;
    assert_eq!(last(), PermissionMode::Plan);
    let mut outside = named("D", Some("auto"));
    outside["cwd"] = json!("/work/app");
    ok(&server, &EXTERNAL, "create_trigger", outside).await;
    assert_eq!(last(), PermissionMode::Auto, "the external program sets what it wants");
    let ada = TriggerAuthor::Session { name: "Ada".into() };
    assert_eq!(api.authors.borrow()[..2], [ada.clone(), ada]);
}

/// gives what it creates a mode that does no more on the user's agent than its own
#[tokio::test]
async fn gives_no_freer_mode_on_the_default_agent() {
    let (api, server) = within("acceptEdits", Vec::new());
    *api.usual_agent.borrow_mut() = Some("codex".to_owned());
    let last = || api.triggers.borrow().last().unwrap().input.permission_mode.clone();
    ok(&server, &s1(), "create_trigger", json!({ "name": "A", "prompt": "Go", "kind": "webhook" })).await;
    assert_eq!(last(), PermissionMode::Manual, "Codex runs commands while it accepts edits");
    ok(&server, &s1(), "create_trigger", json!({ "name": "B", "prompt": "Go", "kind": "webhook", "model": "opus" })).await;
    assert_eq!(last(), PermissionMode::AcceptEdits, "it stays on Claude");
    let members =
        json!([{ "name": "Dev", "prompt": "Build", "permissionMode": "acceptEdits" }, { "name": "Kim", "prompt": "Read", "model": "opus", "permissionMode": "acceptEdits" }]);
    ok(&server, &s1(), "create_pipeline", json!({ "name": "App", "lead": { "name": "Robin", "prompt": "Lead" }, "members": members })).await;
    let team = api.saved_teams.borrow()[0].clone();
    assert_eq!([&team["permissionMode"], &team["members"][0]["permissionMode"], &team["members"][1]["permissionMode"]], ["manual", "manual", "acceptEdits"]);
}

/// changes and starts an automation on the user's own agent, not one on another agent or freer there than its mode says
#[tokio::test]
async fn an_automation_on_the_default_agent_has_no_more_rights() {
    for (usual, mode, allowed) in [("codex", "manual", true), ("gemini", "manual", false), ("codex", "acceptEdits", false)] {
        let (api, server) = within("auto", Vec::new());
        *api.usual_agent.borrow_mut() = Some(usual.to_owned());
        *api.triggers.borrow_mut() = vec![automation("auto000001", "Nightly", json!({ "provider": "codex", "permissionMode": mode }))];
        for (name, args) in [("update_trigger", json!({ "id": "auto000001", "prompt": "Go again" })), ("run_trigger", json!({ "id": "auto000001" }))] {
            let (text, error) = tool(&server, &s1(), name, args).await;
            assert_eq!(!error, allowed, "{name} with {usual} by default in {mode}: {text}");
        }
    }
}

/// makes no trigger for a pipeline above its mode or whose agents have rights the user gave
#[tokio::test]
async fn makes_no_trigger_for_a_pipeline_with_more_rights() {
    let trigger = json!({ "name": "A", "prompt": "Go", "kind": "cron", "team": TEAM });
    for (mode, members) in [("manual", Vec::new()), ("auto", vec![rules()])] {
        let (api, server) = within(mode, vec![app(members)]);
        assert_eq!(refused(&server, &s1(), "create_trigger", trigger.clone()).await, needs("App"));
        assert!(api.triggers.borrow().is_empty());
        ok(&server, &s1(), "with_approval", json!({ "tool": "create_trigger", "name": "App", "arguments": trigger })).await;
        assert_eq!(api.triggers.borrow().len(), 1);
    }
}

/// gives a pipeline it creates, and its agents, no freer mode than its own
#[tokio::test]
async fn gives_a_new_pipeline_no_freer_mode() {
    let (api, server) = within("acceptEdits", Vec::new());
    let team = json!({ "name": "X", "lead": { "name": "A" }, "members": [{ "name": "Dev", "permissionMode": "auto" }, { "name": "QA", "permissionMode": "plan" }] });
    ok(&server, &s1(), "create_pipeline", team).await;
    let saved = |at: usize| api.saved_teams.borrow()[at].clone();
    assert_eq!(saved(0)["permissionMode"], "acceptEdits");
    assert_eq!([&saved(0)["members"][0]["permissionMode"], &saved(0)["members"][1]["permissionMode"]], ["acceptEdits", "plan"]);
    let free = json!({ "name": "Y", "cwd": "/work/app", "lead": { "name": "A" }, "members": [{ "name": "Dev", "permissionMode": "auto" }], "permissionMode": "auto" });
    ok(&server, &EXTERNAL, "create_pipeline", free).await;
    assert_eq!(saved(1)["permissionMode"], "auto");
}

/// starts a trigger or a pipeline with rights the user gave only through with_approval, under its exact name
#[tokio::test]
async fn starts_what_has_rights_only_once_approved() {
    let (api, server) = within("auto", vec![app(vec![rules()])]);
    api.triggers.borrow_mut().push(automation("push000001", "Push", json!({ "allowedTools": ["Bash(git push *)"] })));
    assert_eq!(refused(&server, &s1(), "run_trigger", json!({ "id": "push000001" })).await, needs("Push"));
    api.triggers.borrow_mut().push(automation("script0001", "Backup", json!({ "script": { "command": "./backup.sh", "only": true } })));
    assert_eq!(refused(&server, &s1(), "run_trigger", json!({ "id": "script0001" })).await, needs("Backup"), "a script runs with the user's own rights");
    assert_eq!(refused(&server, &s1(), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await, needs("App"));
    let approval = |tool: &str, name: &str, arguments: Value| json!({ "tool": tool, "name": name, "arguments": arguments });
    for wrong in [approval("run_trigger", "Lint", json!({ "id": "push000001" })), approval("delete_trigger", "Push", json!({ "id": "push000001" }))] {
        assert_eq!(refused(&server, &s1(), "with_approval", wrong).await, said().approval_fields, "the user would say yes to something else");
    }
    assert!(api.runs.borrow().is_empty() && launched(&api).is_empty());
    ok(&server, &s1(), "with_approval", approval("run_trigger", "Push", json!({ "id": "push000001" }))).await;
    ok(&server, &s1(), "with_approval", approval("launch_pipeline", "App", json!({ "id": TEAM, "task": "go" }))).await;
    ok(&server, &EXTERNAL, "run_trigger", json!({ "id": "push000001" })).await;
    // the user's own chat
    ok(&server, &bot(), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await;
    assert_eq!((api.runs.borrow().len(), launched(&api)), (2, vec![TEAM.to_owned(), TEAM.to_owned()]));
    refused(&server, &EXTERNAL, "with_approval", approval("run_trigger", "Push", json!({ "id": "push000001" }))).await;
}

/// starts from an auto session, without asking, a plain trigger, one that only chains others, and a plain pipeline
#[tokio::test]
async fn starts_what_is_plain_without_asking() {
    let (api, server) = within("auto", vec![app(Vec::new())]);
    *api.triggers.borrow_mut() = vec![automation("plain00001", "Plain", json!({})), automation("chain00001", "Chain", json!({ "mayStart": ["plain00001"] }))];
    for id in ["plain00001", "chain00001"] {
        ok(&server, &s1(), "run_trigger", json!({ "id": id })).await;
    }
    ok(&server, &s1(), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await;
    assert_eq!((api.runs.borrow().len(), launched(&api)), (2, vec![TEAM.to_owned()]));
    assert!(!ok(&server, &s1(), "list_triggers", json!({})).await.contains("needsApproval"));
}

/// asks from a manual session for a trigger or a pipeline in a freer mode, its agents' included
#[tokio::test]
async fn asks_from_a_manual_session_for_a_freer_mode() {
    let agents = a_team("agentauto1", "Agents", PermissionMode::Manual, vec![a_member("m1", "Dev", json!({ "permissionMode": "auto" }))]);
    let manual = a_team("manual0001", "Manual", PermissionMode::Manual, Vec::new());
    let (api, server) = within("manual", vec![app(Vec::new()), agents, manual]);
    *api.triggers.borrow_mut() =
        vec![automation("auto000001", "Auto", json!({ "permissionMode": "auto" })), automation("manual0002", "Careful", json!({ "permissionMode": "manual" }))];
    assert_eq!(refused(&server, &s1(), "run_trigger", json!({ "id": "auto000001" })).await, needs("Auto"));
    for (id, name) in [(TEAM, "App"), ("agentauto1", "Agents")] {
        assert_eq!(refused(&server, &s1(), "launch_pipeline", json!({ "id": id, "task": "go" })).await, needs(name));
    }
    ok(&server, &s1(), "run_trigger", json!({ "id": "manual0002" })).await;
    ok(&server, &s1(), "launch_pipeline", json!({ "id": "manual0001", "task": "go" })).await;
    let flags = |text: String| parsed(&text).as_array().unwrap().iter().map(|row| row["needsApproval"].clone()).collect::<Vec<_>>();
    assert_eq!(flags(ok(&server, &s1(), "list_triggers", json!({})).await), [json!(true), json!(null)]);
    assert_eq!(flags(ok(&server, &s1(), "list_pipelines", json!({})).await), [json!(true), json!(true), json!(null)]);
    ok(&server, &s1(), "with_approval", json!({ "tool": "run_trigger", "name": "Auto", "arguments": { "id": "auto000001" } })).await;
    assert_eq!((api.runs.borrow().len(), launched(&api)), (2, vec!["manual0001".to_owned()]));
}

/// lets an automation's run launch a plain pipeline, asks for one with rights its trigger does not chain, and none in plan mode
#[tokio::test]
async fn lets_a_run_launch_what_its_trigger_chains() {
    let wide = a_team("widened001", "Wide", PermissionMode::Auto, vec![rules()]);
    let (api, server) = within("auto", vec![app(Vec::new()), wide]);
    let caller = |mode: &str| fake::session(json!({ "id": "s1", "name": "Ada", "permissionMode": mode, "trigger": { "id": "own0000001", "name": "Own" } }));
    api.sessions.borrow_mut()[0] = caller("auto");
    *api.triggers.borrow_mut() = vec![automation("own0000001", "Own", json!({})), automation("push000001", "Push", json!({ "team": "widened001" }))];
    ok(&server, &s1(), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await;
    assert_eq!(refused(&server, &s1(), "launch_pipeline", json!({ "id": "widened001", "task": "go" })).await, needs("Wide"));
    api.triggers.borrow_mut()[0].input.may_start = vec!["push000001".into()];
    // the user chained it
    ok(&server, &s1(), "launch_pipeline", json!({ "id": "widened001", "task": "go" })).await;
    ok(&server, &s1(), "run_trigger", json!({ "id": "push000001" })).await;
    api.sessions.borrow_mut()[0] = caller("plan");
    assert_eq!(refused(&server, &s1(), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await, said().pipeline_from_plan_run);
    assert_eq!(launched(&api), [TEAM, "widened001"]);
}

/// leaves a session on another agent without the rights, which nobody would be asked about
#[tokio::test]
async fn leaves_another_agent_without_the_rights() {
    let (api, server) = within("auto", Vec::new());
    api.sessions.borrow_mut()[0].provider = Some("codex".into());
    api.triggers.borrow_mut().push(automation("push000001", "Push", json!({ "allowedTools": ["Bash(git push *)"] })));
    assert_eq!(refused(&server, &s1(), "run_trigger", json!({ "id": "push000001" })).await, (said().approval_in_app)("Push"));
    refused(&server, &s1(), "with_approval", json!({ "tool": "run_trigger", "name": "Push", "arguments": { "id": "push000001" } })).await;
    assert!(api.runs.borrow().is_empty());
}
