//! The pipelines: saved, launched, run, and what their own agents say and do.

use serde_json::{Value, json};
use shared::types::PermissionMode;

use super::*;
use crate::mcp::server::{SendBackRefusal, TeamGone, TeamSaid};

fn app(members: Vec<Value>) -> Team {
    a_team(TEAM, "App", PermissionMode::Auto, members)
}

fn saved(api: &FakeApi, at: usize) -> Value {
    api.saved_teams.borrow()[at].clone()
}

fn done(api: &FakeApi) -> Vec<String> {
    api.done.borrow().clone()
}

/// A run with its own copy of these members.
fn run_with(members: Value, fields: Value) -> shared::types::TeamRun {
    let crew = json!({ "cwd": "/work/app", "permissionMode": "auto", "language": "en", "lead": { "name": "Nora", "prompt": "", "model": "", "effort": "" }, "members": members, "agents": {} });
    let mut given = json!({ "id": "abcdefgh34", "teamId": TEAM, "crew": crew });
    for (key, value) in fields.as_object().unwrap() {
        given[key] = value.clone();
    }
    fake::run(given)
}

/// keeps the missions and the library out of reach of mission sessions and automation runs, and their folder and mode locked
#[tokio::test]
async fn keeps_pipelines_out_of_reach_of_their_agents_and_of_runs() {
    let (api, server) = made();
    *api.teams.borrow_mut() = vec![app(Vec::new())];
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s6", "name": "Pico", "team": { "runId": "abcdefgh34", "teamId": TEAM, "name": "App", "member": "m1" } })));
    for caller in [session_of("s6"), session_of("s5")] {
        for (name, args) in [
            ("create_pipeline", json!({ "name": "X", "lead": { "name": "A" }, "members": [] })),
            ("update_pipeline", json!({ "id": TEAM, "name": "Y" })),
            ("launch_pipeline", json!({ "id": TEAM, "task": "go" })),
            ("create_agent", json!({ "name": "Domo" })),
        ] {
            // an automation's run may launch a pipeline
            if name == "launch_pipeline" && caller == session_of("s5") {
                continue;
            }
            assert_eq!(refused(&server, &caller, name, args).await, st().teams.mcp.not_from_team, "{name} {caller:?}");
        }
    }
    assert!(done(&api).is_empty());
    api.triggers.borrow_mut().push(a_trigger(TRIGGER, json!({ "team": TEAM })));
    ok(&server, &session_of("s5"), "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await;
    assert_eq!(api.launches.borrow().len(), 1);
    assert_eq!(refused(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "permissionMode": "acceptEdits" })).await, st().teams.mcp.locked);
    assert_eq!(refused(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "cwd": "/work/other" })).await, st().teams.mcp.locked);
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "cwd": "/work/app", "name": "Y" })).await;
    ok(&server, &EXTERNAL, "update_pipeline", json!({ "id": TEAM, "permissionMode": "acceptEdits" })).await;
}

/// keeps the ids of the agents an update names again, so a running group still knows them
#[tokio::test]
async fn keeps_the_ids_of_the_agents_named_again() {
    let (api, server) = made();
    let members = vec![a_member("m1", "Ana", json!({})), a_member("m2", "Bo", json!({})), a_member("m3", "Cy", json!({ "after": ["m2"] }))];
    *api.teams.borrow_mut() = vec![app(members)];
    ok(&server, &EXTERNAL, "update_pipeline", json!({ "id": TEAM, "members": [{ "name": "bo" }, { "name": "Cy", "after": ["Bo"] }, { "name": "Dee" }] })).await;
    let given: Vec<Value> = saved(&api, 0)["members"].as_array().unwrap().iter().map(|member| json!([member["id"], member["after"]])).collect();
    assert_eq!(given, [json!(["m2", []]), json!(["m3", ["m2"]]), json!(["m1", []])]);
}

/// keeps an agent's permission rules and own folder out of a session's reach; left out, they are kept
#[tokio::test]
async fn keeps_an_agents_rules_and_folder_from_a_session() {
    let (api, server) = made();
    *api.teams.borrow_mut() = vec![app(vec![a_member("m1", "Ana", json!({ "allowedTools": ["Bash(gh pr view *)"], "cwd": "/work/other" }))])];
    let update = |member: Value| json!({ "id": TEAM, "members": [member] });
    let create = |member: Value| json!({ "name": "X", "lead": { "name": "A" }, "members": [member] });
    let rules_from_page = st().teams.mcp.rules_from_page;
    assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "allowedTools": ["Bash(*)"] }))).await, rules_from_page);
    assert_eq!(refused(&server, &s1(), "create_pipeline", create(json!({ "name": "B", "allowedTools": ["Bash(*)"] }))).await, rules_from_page);
    // rules written as one text are rules too: the server reads them from a list or from text
    for text in [json!("Bash(*)"), json!(""), json!(null), json!({ "0": "Bash(*)" })] {
        assert_eq!(refused(&server, &s1(), "create_pipeline", create(json!({ "name": "B", "allowedTools": text }))).await, rules_from_page, "{text}");
        assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "allowedTools": text }))).await, rules_from_page, "{text}");
    }
    let locked = st().teams.mcp.locked;
    assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "cwd": "/work/app" }))).await, locked);
    assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!({ "name": "Anna", "cwd": "/work/other" }))).await, locked);
    assert_eq!(refused(&server, &s1(), "create_pipeline", create(json!({ "name": "B", "cwd": "/work/other" }))).await, locked);
    assert!(api.saved_teams.borrow().is_empty());
    ok(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "prompt": "Review" }))).await;
    let kept = saved(&api, 0)["members"][0].clone();
    assert_eq!(json!([kept["allowedTools"], kept["cwd"], kept["prompt"]]), json!([["Bash(gh pr view *)"], "/work/other", "Review"]));
    // the rules it has, given back as listed, change nothing
    ok(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "allowedTools": ["Bash(gh pr view *)"] }))).await;
    ok(&server, &EXTERNAL, "update_pipeline", update(json!({ "name": "Ana", "allowedTools": ["Bash(*)"] }))).await;
}

/// keeps the agent a pipeline agent works on out of a session's reach; left out, it is kept
#[tokio::test]
async fn keeps_the_agent_of_a_pipeline_agent_from_a_session() {
    let (api, server) = made();
    *api.teams.borrow_mut() = vec![app(vec![a_member("m1", "Ana", json!({ "provider": "codex" }))])];
    let update = |member: Value| json!({ "id": TEAM, "members": [member] });
    let provider_from_page = said().provider_from_page;
    for provider in ["gemini", "claude", "nobody"] {
        assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "provider": provider }))).await, provider_from_page, "{provider}");
    }
    let made_one = json!({ "name": "X", "lead": { "name": "A" }, "members": [{ "name": "B", "provider": "codex" }] });
    assert_eq!(refused(&server, &s1(), "create_pipeline", made_one).await, provider_from_page);
    assert!(api.saved_teams.borrow().is_empty());
    // the same agent is no change
    ok(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "provider": "codex", "prompt": "Review" }))).await;
    ok(&server, &s1(), "update_pipeline", update(json!({ "name": "Ana", "prompt": "Again" }))).await;
    let last = saved(&api, 1)["members"][0].clone();
    assert_eq!(json!([last["provider"], last["prompt"]]), json!(["codex", "Again"]));
    ok(&server, &EXTERNAL, "update_pipeline", update(json!({ "name": "Ana", "provider": "gemini" }))).await;
}

/// keeps an agent's modes and upright spot when an update leaves them out, and locks a session out of changing them
#[tokio::test]
async fn keeps_an_agents_modes_and_spot() {
    let (api, server) = made();
    let spot = json!({ "x": 1, "y": 2 });
    let ana = a_member("m1", "Ana", json!({ "permissionMode": "plan", "fastMode": true, "ultracode": true, "uprightSpot": spot }));
    let mut team = app(vec![ana]);
    team.input.lead.upright_spot = serde_json::from_value(spot.clone()).unwrap();
    team.input.upright_start = serde_json::from_value(spot.clone()).unwrap();
    *api.teams.borrow_mut() = vec![team];
    let update = |members: Value| json!({ "id": TEAM, "members": members });
    let locked = st().teams.mcp.locked;
    assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!([{ "name": "Ana", "permissionMode": "acceptEdits" }]))).await, locked);
    assert_eq!(refused(&server, &s1(), "update_pipeline", update(json!([{ "name": "Bo", "permissionMode": "plan" }]))).await, locked);
    assert!(api.saved_teams.borrow().is_empty());
    ok(&server, &s1(), "update_pipeline", update(json!([{ "name": "Ana", "permissionMode": "plan" }, { "name": "Bo", "permissionMode": "auto" }]))).await;
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "lead": { "name": "Nora" }, "members": [{ "name": "Ana", "prompt": "Review" }] })).await;
    let second = saved(&api, 1);
    let kept = &second["members"][0];
    assert_eq!(json!([kept["permissionMode"], kept["fastMode"], kept["ultracode"], kept["uprightSpot"]]), json!(["plan", true, true, spot]));
    assert_eq!(json!([second["lead"]["uprightSpot"], second["uprightStart"]]), json!([spot, spot]));
    ok(&server, &EXTERNAL, "update_pipeline", update(json!([{ "name": "Ana", "permissionMode": "acceptEdits" }]))).await;
}

/// locks a lead's restrictions as an agent's, and keeps them when the lead is given without any
#[tokio::test]
async fn keeps_a_leads_restrictions() {
    let (api, server) = made();
    let mut team = app(Vec::new());
    team.input.lead.restrict =
        serde_json::from_value(json!({ "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false, "tools": ["Workflow"] })).unwrap();
    *api.teams.borrow_mut() = vec![team];
    let user = std::env::home_dir().unwrap().join(".claude/CLAUDE.md");
    let lead = |restrict: Value| json!({ "name": "Nora", "restrict": restrict });
    for claude_md in [json!(["**/CLAUDE.md"]), json!([user])] {
        let restrict = json!({ "claudeMd": claude_md });
        for (name, args) in
            [("update_pipeline", json!({ "id": TEAM, "lead": lead(restrict.clone()) })), ("create_pipeline", json!({ "name": "X", "lead": lead(restrict.clone()), "members": [] }))]
        {
            assert_eq!(refused(&server, &s1(), name, args).await, said().claude_md_from_page, "{name} {restrict}");
        }
    }
    assert!(api.saved_teams.borrow().is_empty());
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "lead": { "name": "Nora" } })).await;
    assert_eq!(saved(&api, 0)["lead"]["restrict"]["tools"], json!(["Workflow"]), "left out, they are kept");
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "lead": lead(json!({})) })).await;
    assert_eq!(saved(&api, 1)["lead"]["restrict"], json!({}), "given empty, they are cleared");
    ok(&server, &EXTERNAL, "update_pipeline", json!({ "id": TEAM, "lead": lead(json!({ "claudeMd": [user] })) })).await;
}

/// asks the user before a session launches a pipeline whose lead leaves out their own CLAUDE.md
#[tokio::test]
async fn counts_a_leads_left_out_rules_as_a_right() {
    let (api, server) = made();
    let mut team = app(Vec::new());
    team.input.lead.restrict = serde_json::from_value(json!({ "plugins": [], "mcpServers": [], "claudeMd": ["**/CLAUDE.md"], "skills": [], "autoMemoryOff": false })).unwrap();
    *api.teams.borrow_mut() = vec![team];
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s1", "name": "Ada", "permissionMode": "auto" })));
    let listed = ok(&server, &s1(), "list_pipelines", json!({ "ids": [TEAM] })).await;
    assert_eq!(parsed(&listed)[0]["needsApproval"], true);
}

/// launches with this run's own models, and sends an agent back from a session of the group
#[tokio::test]
async fn launches_with_own_models_and_sends_back() {
    let (api, server) = made();
    ok(&server, &EXTERNAL, "launch_pipeline", json!({ "id": TEAM, "task": "go", "members": [{ "name": "Bo", "model": "sonnet", "effort": "low" }] })).await;
    assert_eq!(json!(api.launches.borrow()[0].3), json!([{ "name": "Bo", "model": "sonnet", "effort": "low" }]));
    *api.member_of.borrow_mut() = Some((run_with(json!([a_member("m2", "Bo", json!({}))]), json!({})), "m1".into()));
    assert_eq!(ok(&server, &s1(), "pipeline_send_back", json!({ "name": "@bo", "note": "Fix the 500" })).await, "sent back to Bo");
    assert_eq!(done(&api).last().unwrap(), "send back abcdefgh34 m2 m1 Fix the 500");
    for (refusal, words) in [
        (SendBackRefusal::NotDone, st().teams.mcp.send_back.not_done),
        (SendBackRefusal::Own, st().teams.mcp.send_back.self_),
        (SendBackRefusal::TooMany, st().teams.mcp.send_back.too_many),
        (SendBackRefusal::Ended, st().teams.mcp.send_back.ended),
        (SendBackRefusal::Unknown, st().teams.mcp.send_back.unknown),
    ] {
        api.send_back.set(Some(refusal));
        assert_eq!(refused(&server, &s1(), "pipeline_send_back", json!({ "name": "Bo", "note": "again" })).await, words);
    }
}

/// launches with an account of its own for some agents, by name, email or id, and refuses one that is unknown
#[tokio::test]
async fn launches_with_an_account_for_some_agents() {
    let (api, server) = made();
    let members = json!([{ "name": "Bo", "account": "perso@example.com" }, { "name": "Nora", "account": "main", "model": "sonnet" }, { "name": "Léo" }]);
    ok(&server, &EXTERNAL, "launch_pipeline", json!({ "id": TEAM, "task": "go", "members": members })).await;
    assert_eq!(json!(api.launches.borrow()[0].3), json!([{ "name": "Bo", "account": "perso" }, { "name": "Nora", "model": "sonnet", "account": "main" }, { "name": "Léo" }]));
    let words = refused(&server, &EXTERNAL, "launch_pipeline", json!({ "id": TEAM, "task": "go", "members": [{ "name": "Bo", "account": "Boulot" }] })).await;
    assert!(words.contains("No such account"), "{words}");
    assert_eq!(api.launches.borrow().len(), 1, "nothing launched");
}

/// tells a launch made by an automation's run from one made by a session the user follows
#[tokio::test]
async fn tells_a_launch_of_a_run_from_one_of_a_session() {
    let (api, server) = made();
    api.triggers.borrow_mut().push(a_trigger(TRIGGER, json!({ "team": "abcdefgh34", "kind": "cron" })));
    let launch = json!({ "id": "abcdefgh34", "task": "go" });
    ok(&server, &session_of("s5"), "launch_pipeline", launch.clone()).await;
    api.sessions.borrow_mut()[0].trigger = None;
    ok(&server, &session_of("s5"), "launch_pipeline", launch.clone()).await;
    ok(&server, &EXTERNAL, "launch_pipeline", launch).await;
    assert_eq!(api.launches.borrow().iter().map(|launch| launch.4).collect::<Vec<_>>(), [true, false, false]);
}

/// sets a pipeline's account and the one of a launch, by name, email or main, and refuses an unknown one
#[tokio::test]
async fn sets_the_account_of_a_pipeline_and_of_a_launch() {
    let (api, server) = made();
    *api.teams.borrow_mut() = vec![app(Vec::new())];
    for change in [json!({ "account": "Perso" }), json!({ "account": "main" }), json!({ "account": "" }), json!({ "name": "B" })] {
        let mut args = change;
        args["id"] = json!(TEAM);
        ok(&server, &EXTERNAL, "update_pipeline", args).await;
    }
    let accounts: Vec<Value> = api.saved_teams.borrow().iter().map(|raw| raw.get("account").cloned().unwrap_or(json!("left out"))).collect();
    assert_eq!(accounts, ["perso", "main", "", "left out"]);
    let unknown = json!({ "name": "X", "lead": { "name": "A" }, "members": [], "account": "Boulot" });
    assert!(refused(&server, &EXTERNAL, "create_pipeline", unknown).await.contains("No such account"));
    ok(&server, &EXTERNAL, "launch_pipeline", json!({ "id": TEAM, "task": "go", "account": "perso@example.com" })).await;
    ok(&server, &EXTERNAL, "launch_pipeline", json!({ "id": TEAM, "task": "go" })).await;
    assert_eq!(api.launches.borrow().iter().map(|launch| launch.2.clone()).collect::<Vec<_>>(), [Some("perso".to_owned()), None]);
}

/// tells an agent of a stopped pipeline that its words and starts wait
#[tokio::test]
async fn tells_an_agent_of_a_stopped_pipeline() {
    let (api, server) = made();
    let run = run_with(json!([a_member("m2", "Léo", json!({}))]), json!({ "halted": true }));
    *api.member_of.borrow_mut() = Some((run, "lead".into()));
    *api.said.borrow_mut() = Ok(TeamSaid { to: Vec::new(), paused: false, halted: true });
    assert_eq!(ok(&server, &session_of("s5"), "pipeline_say", json!({ "text": "@Léo go" })).await, st().teams.mcp.halted);
    assert_eq!(refused(&server, &session_of("s5"), "start_pipeline_agent", json!({ "name": "Léo" })).await, st().teams.mcp.halted_start);
}

/// tells a session of a closed group that its words were not passed on
#[tokio::test]
async fn tells_a_session_of_a_closed_group() {
    let (api, server) = made();
    *api.member_of.borrow_mut() = Some((fake::run(json!({ "id": "abcdefgh34" })), "m1".into()));
    *api.said.borrow_mut() = Err(TeamGone::Ended);
    assert_eq!(refused(&server, &s1(), "pipeline_say", json!({ "text": "hello" })).await, st().teams.mcp.ended);
}

/// stops, halts, continues, reopens and renames a pipeline run, never from its own agents
#[tokio::test]
async fn acts_on_a_pipeline_run() {
    let (api, server) = made();
    refused(&server, &bot(), "pipeline_run", json!({ "runId": "run1", "action": "stop" })).await;
    refused(&server, &EXTERNAL, "pipeline_run", json!({ "runId": "nope", "action": "stop" })).await;
    assert_eq!(refused(&server, &EXTERNAL, "pipeline_run", json!({ "runId": "run1", "action": "burn" })).await, said().bad_action);
    assert_eq!(refused(&server, &EXTERNAL, "pipeline_run", json!({ "runId": "run1" })).await, said().bad_action, "nothing asked");
    ok(&server, &EXTERNAL, "pipeline_run", json!({ "runId": "run1", "action": "stop" })).await;
    ok(&server, &s1(), "pipeline_run", json!({ "runId": "run1", "action": "halt", "name": "Release 2" })).await;
    assert_eq!(refused(&server, &s1(), "pipeline_run", json!({ "runId": "run1", "action": "continue" })).await, said().pipeline_nothing, "not halted");
    assert_eq!(refused(&server, &s1(), "pipeline_run", json!({ "runId": "run1", "action": "reopen" })).await, "This run cannot reopen.");
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s1", "team": { "runId": "run1", "teamId": TEAM, "name": "App", "member": "m1" } })));
    assert_eq!(refused(&server, &s1(), "pipeline_run", json!({ "runId": "run1", "action": "stop" })).await, st().teams.mcp.not_from_team);
    assert_eq!(done(&api), ["stop run run1", "rename run run1 Release 2", "halt run run1", "continue run run1", "reopen run run1"]);
}

/// lets a messenger's agent launch a pipeline, its words relayed as the task
#[tokio::test]
async fn lets_a_bot_launch_a_pipeline() {
    let (api, server) = made();
    let reply = ok(&server, &bot(), "launch_pipeline", json!({ "id": "team0001", "task": "ship the fix" })).await;
    assert_eq!(parsed(&reply), json!({ "runId": "run00001", "leadSessionId": "s7" }));
    let launches = api.launches.borrow();
    assert_eq!((launches[0].0.as_str(), launches[0].1.as_str(), launches[0].4), ("team0001", "ship the fix", false));
}

/// takes a pipeline agent's verdict from its own session only, never from the lead
#[tokio::test]
async fn takes_a_verdict_from_its_own_session() {
    let (api, server) = made();
    assert_eq!(ok(&server, &s1(), "pipeline_verdict", json!({ "ok": false, "reason": "tests red" })).await, "ko");
    assert_eq!(refused(&server, &session_of("s2"), "pipeline_verdict", json!({ "ok": true, "reason": "" })).await, st().teams.mcp.verdict_lead);
    // not a messenger's tool
    refused(&server, &bot(), "pipeline_verdict", json!({ "ok": true, "reason": "" })).await;
    assert_eq!(done(&api), ["verdict s1 false tests red", "verdict s2 true "]);
}

#[tokio::test]
async fn serves_the_pipelines_own_agents() {
    let (api, server) = made();
    for name in ["pipeline_status", "pipeline_say", "start_pipeline_agent", "pipeline_rename", "pipeline_tag", "pipeline_send_back"] {
        assert_eq!(refused(&server, &s1(), name, json!({ "name": "Bo", "tag": "x", "text": "x" })).await, st().teams.mcp.not_in_team, "{name}");
    }
    let members = json!([a_member("m2", "Bo", json!({ "wait": { "kind": "lead" } }))]);
    let ready = json!([{ "memberId": "m2", "step": "ready" }]);
    *api.member_of.borrow_mut() = Some((run_with(members, json!({ "members": ready, "tags": ["Acme"] })), "lead".into()));
    assert_eq!(ok(&server, &s1(), "pipeline_status", json!({})).await, "null");
    assert_eq!(refused(&server, &s1(), "pipeline_say", json!({ "text": "  " })).await, said().no_text);
    *api.said.borrow_mut() = Ok(TeamSaid { to: vec!["Bo".into()], paused: false, halted: false });
    assert_eq!(ok(&server, &s1(), "pipeline_say", json!({ "text": " @Bo go " })).await, "sent to Bo");
    *api.said.borrow_mut() = Ok(TeamSaid::default());
    assert_eq!(ok(&server, &s1(), "pipeline_say", json!({ "text": "done", "news": true })).await, "posted");
    *api.said.borrow_mut() = Ok(TeamSaid { paused: true, ..TeamSaid::default() });
    assert_eq!(ok(&server, &s1(), "pipeline_say", json!({ "text": "later" })).await, st().teams.mcp.paused);
    assert_eq!(refused(&server, &s1(), "start_pipeline_agent", json!({ "name": "Zed" })).await, (st().teams.mcp.no_teammate)(&["Bo".to_owned()]));
    assert_eq!(ok(&server, &s1(), "start_pipeline_agent", json!({ "name": "@bo" })).await, "started");
    assert_eq!(parsed(&ok(&server, &s1(), "pipeline_rename", json!({ "name": "  Ticket \n PROJ-1 " })).await), json!({ "name": "Ticket PROJ-1" }));
    refused(&server, &s1(), "pipeline_rename", json!({ "name": "  " })).await;
    assert_eq!(parsed(&ok(&server, &s1(), "pipeline_tag", json!({ "tag": "one , two" })).await), json!({ "tags": ["Acme", "one two"] }));
    assert_eq!(parsed(&ok(&server, &s1(), "pipeline_tag", json!({ "tag": "acme", "remove": true })).await), json!({ "tags": [] }));
    assert_eq!(refused(&server, &s1(), "pipeline_tag", json!({ "tag": "nope", "remove": true })).await, (said().no_such_tag)(&["Acme".to_owned()]));
    assert_eq!(refused(&server, &s1(), "pipeline_tag", json!({ "tag": "Acme" })).await, said().no_tag);
    api.member_of.borrow_mut().as_mut().unwrap().1 = "m2".into();
    assert_eq!(refused(&server, &s1(), "start_pipeline_agent", json!({ "name": "Bo" })).await, st().teams.mcp.lead_only);
    assert_eq!(refused(&server, &s1(), "pipeline_rename", json!({ "name": "X" })).await, st().teams.mcp.rename_lead_only);
    assert_eq!(
        done(&api),
        [
            "say s1 false @Bo go",
            "say s1 true done",
            "say s1 false later",
            "start teammate abcdefgh34 m2",
            "rename run abcdefgh34 Ticket PROJ-1",
            "tag run abcdefgh34 Acme|one two",
            "tag run abcdefgh34 "
        ]
    );
}

/// passes on the lots of an agent, its four fields and nothing else, and the names its KO gives
#[tokio::test]
async fn passes_on_the_lots_and_the_names_of_a_ko() {
    let (api, server) = made();
    *api.member_of.borrow_mut() = Some((run_with(json!([]), json!({})), "m1".to_owned()));
    let lot = json!({ "name": "API", "task": "Test the routes.", "folders": ["api", 3], "model": "opus", "script": { "command": "rm -rf ." }, "permissionMode": "auto", "allowedTools": ["Bash(*)"] });
    let said = ok(&server, &s1(), "pipeline_recruit", json!({ "lots": [lot, "x"] })).await;
    assert_eq!(said, (st().teams.mcp.recruit.done)(&["API".to_owned()]));
    assert_eq!(done(&api), [r#"recruit s1 [Lot { name: "API", task: "Test the routes.", folders: ["api"], model: "opus" }]"#]);
    ok(&server, &s1(), "pipeline_verdict", json!({ "ok": false, "reason": "open", "agents": ["API"] })).await;
    assert_eq!(done(&api).last().map(String::as_str), Some("verdict s1 false open API"));
    refused(&server, &bot(), "pipeline_recruit", json!({ "lots": [] })).await;
    *api.member_of.borrow_mut() = None;
    assert_eq!(refused(&server, &s1(), "pipeline_recruit", json!({ "lots": [lot] })).await, st().teams.mcp.not_in_team);
}

/// sets who may recruit, keeps it when a session says nothing of it, and counts the places
#[tokio::test]
async fn sets_who_may_recruit() {
    let (api, server) = made();
    let members = |recruit: Value| json!([{ "name": "Scout", "recruit": recruit }, { "name": "Review", "after": ["Scout"] }]);
    ok(
        &server,
        &s1(),
        "create_pipeline",
        json!({ "name": "App", "lead": { "name": "Nora" }, "members": members(json!({ "max": 3, "models": ["sonnet"], "agent": "developer" })) }),
    )
    .await;
    assert_eq!(saved(&api, 0)["members"][0]["recruit"], json!({ "max": 3, "models": ["sonnet"], "agent": "developer" }));
    let error = refused(&server, &s1(), "create_pipeline", json!({ "name": "App", "lead": { "name": "Nora" }, "members": vec![json!({ "name": "Scout", "recruit": {} }); 1].into_iter().chain((0..8).map(|at| json!({ "name": format!("A{at}") }))).collect::<Vec<_>>() })).await;
    assert_eq!(error, st().teams.errors.too_many);
    *api.teams.borrow_mut() = vec![app(vec![a_member("m1", "Scout", json!({ "recruit": { "max": 2, "models": [] } }))])];
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "members": [{ "name": "Scout", "prompt": "Look." }] })).await;
    assert_eq!(api.saved_teams.borrow().last().expect("saved")["members"][0]["recruit"]["max"], 2);
    ok(&server, &s1(), "update_pipeline", json!({ "id": TEAM, "members": [{ "name": "Scout", "recruit": null }] })).await;
    assert_eq!(api.saved_teams.borrow().last().expect("saved")["members"][0]["recruit"], Value::Null);
}
