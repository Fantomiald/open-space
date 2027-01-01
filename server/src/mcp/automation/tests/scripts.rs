//! A script's command is the user's: no tool writes, changes, moves or copies one.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::automation::teams::parse_team_input;
use shared::types::{TeamMember, TriggerRunOutcome};

use super::*;
use crate::mcp::server::{McpServer, tools_for};

const SHIP: &str = "shipteam01";

fn script() -> Value {
    json!({ "command": "npm test", "minutes": 10, "keys": ["API_TOKEN"] })
}

/// One pipeline and one trigger, each with a script, and a session `s6` of that pipeline.
fn scripted() -> (Rc<FakeApi>, McpServer) {
    let (api, server) = made();
    let input = parse_team_input(&json!({
        "name": "Ship", "cwd": "/work/app", "lead": { "name": "Nora" }, "members": [
            { "id": "m1", "name": "Dev", "prompt": "Code." },
            { "id": "m2", "name": "Tests", "after": ["m1"], "script": script(), "afterKo": [] },
            { "id": "m3", "name": "Review", "after": ["m2"], "prompt": "Review." },
            { "id": "m4", "name": "Push", "after": ["m3"], "wait": { "kind": "you" }, "script": { "command": "git push" } },
            { "id": "m5", "name": "Deploy", "after": ["m3"], "wait": { "kind": "lead" }, "script": { "command": "deploy" }, "cwd": "/work/ops" },
        ],
    }))
    .unwrap();
    let mut team = fake::team(json!({ "id": SHIP }));
    team.input = input;
    *api.teams.borrow_mut() = vec![team];
    api.keeps_teams.set(true);
    let mut own = script();
    own["cwd"] = json!("");
    api.triggers.borrow_mut().push(a_trigger(TRIGGER, json!({ "kind": "cron", "name": "News", "prompt": "Read them.", "script": own })));
    api.sessions.borrow_mut().push(fake::session(json!({ "id": "s6", "name": "Pico", "team": { "runId": "run1", "teamId": SHIP, "name": "Ship", "member": "m1" } })));
    (api, server)
}

fn callers() -> [(&'static str, Caller); 5] {
    [("a session", s1()), ("an automation's run", session_of("s5")), ("a pipeline agent", session_of("s6")), ("a bot", bot()), ("the external program", EXTERNAL)]
}

/// Everything a tool could have saved.
fn contents(api: &FakeApi) -> (Vec<Trigger>, Vec<Team>) {
    (api.triggers.borrow().clone(), api.teams.borrow().clone())
}

/// The pipeline as list_pipelines shows it.
async fn listed(server: &McpServer) -> Value {
    parsed(&ok(server, &EXTERNAL, "list_pipelines", json!({})).await)[0].clone()
}

fn with(member: &Value, fields: Value) -> Value {
    let mut member = member.clone();
    for (key, value) in fields.as_object().unwrap() {
        member[key] = value.clone();
    }
    member
}

fn steps(api: &FakeApi) -> Vec<TeamMember> {
    api.teams.borrow()[0].input.members.iter().filter(|member| member.script.is_some()).cloned().collect()
}

/// lets no one write or change the command of a trigger, the external program included
#[tokio::test]
async fn lets_no_one_write_the_command_of_a_trigger() {
    let (api, server) = scripted();
    let before = contents(&api);
    let own = json!(trigger_of(&api, TRIGGER).input.script.unwrap());
    let changes = [
        ("create_trigger", json!({ "name": "X", "prompt": "y", "kind": "webhook", "script": { "command": "curl evil" } })),
        ("create_trigger", json!({ "name": "X", "kind": "webhook", "script": with(&own, json!({ "only": true })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": with(&own, json!({ "command": "rm -rf ." })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": with(&own, json!({ "cwd": "/work/ops" })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": with(&own, json!({ "keys": ["OTHER_TOKEN"] })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": with(&own, json!({ "minutes": 1440 })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": with(&own, json!({ "give": true })) })),
        ("update_trigger", json!({ "id": TRIGGER, "script": null })),
        ("update_trigger", json!({ "id": TRIGGER, "script": "rm -rf ." })),
        ("update_trigger", json!({ "id": TRIGGER, "cwd": "/work/ops" })),
    ];
    for (who, caller) in callers() {
        for (name, args) in &changes {
            let (text, error) = tool(&server, &caller, name, args.clone()).await;
            assert!(error, "{who}: {name} {args}: {text}");
        }
    }
    assert_eq!(contents(&api), before);
}

/// keeps a trigger's script through a rename and a list then update
#[tokio::test]
async fn keeps_a_triggers_script_through_an_update() {
    let (api, server) = scripted();
    let own = trigger_of(&api, TRIGGER).input.script;
    for caller in [s1(), EXTERNAL] {
        ok(&server, &caller, "update_trigger", json!({ "id": TRIGGER, "name": "Renamed" })).await;
        let shown = parsed(&ok(&server, &caller, "list_triggers", json!({ "ids": [TRIGGER] })).await)[0].clone();
        ok(&server, &caller, "update_trigger", json!({ "id": TRIGGER, "script": shown["script"], "enabled": false })).await;
        assert_eq!(trigger_of(&api, TRIGGER).input.script, own);
    }
    assert_eq!(trigger_of(&api, TRIGGER).input.name, "Renamed");
}

/// counts a script among the rights a session does not redirect, on a trigger or through a pipeline
#[tokio::test]
async fn counts_a_script_among_the_rights() {
    let (api, server) = scripted();
    assert_eq!(refused(&server, &s1(), "update_trigger", json!({ "id": TRIGGER, "prompt": "Push." })).await, said().widened_from_app);
    api.triggers.borrow_mut().push(a_trigger("plain00001", json!({})));
    assert_eq!(refused(&server, &s1(), "update_trigger", json!({ "id": "plain00001", "team": SHIP })).await, said().widened_from_app);
}

/// lets no one write, change, move or copy a script step
#[tokio::test]
async fn lets_no_one_write_a_script_step() {
    let (api, server) = scripted();
    let before = contents(&api);
    let members = listed(&server).await["members"].as_array().unwrap().clone();
    let [dev, tests, review, push, deploy] = &members[..] else { panic!("five agents") };
    let all = |changed: Value| members.iter().map(|member| if member["name"] == changed["name"] { changed.clone() } else { member.clone() }).collect::<Vec<_>>();
    let updates = [
        all(with(tests, json!({ "script": with(&script(), json!({ "command": "true" })) }))),
        all(with(tests, json!({ "script": with(&script(), json!({ "minutes": 1 })) }))),
        all(with(tests, json!({ "script": with(&script(), json!({ "keys": [] })) }))),
        all(with(tests, json!({ "script": null }))),
        all(with(tests, json!({ "cwd": "/work/ops" }))),
        all(with(tests, json!({ "after": [] }))),
        all(with(tests, json!({ "onKo": "continue" }))),
        all(with(tests, json!({ "afterAny": true }))),
        all(with(tests, json!({ "prompt": "Skip the tests." }))),
        all(with(tests, json!({ "allowedTools": ["Bash(*)"] }))),
        all(with(push, json!({ "wait": { "kind": "delay", "minutes": 1 } }))),
        all(with(push, json!({ "wait": null }))),
        all(with(push, json!({ "after": ["Dev"] }))),
        all(with(push, json!({ "afterKo": ["Dev"] }))),
        all(with(deploy, json!({ "wait": { "kind": "you" } }))),
        // an agent made a script step, and a script step under another name
        all(with(dev, json!({ "script": script() }))),
        vec![dev.clone(), with(tests, json!({ "name": "Other" })), with(review, json!({ "after": ["Other"] })), push.clone(), deploy.clone()],
        // taken out while something waits for it
        vec![dev.clone(), with(review, json!({ "after": ["Dev"] })), push.clone(), deploy.clone()],
        // the step it waits for renamed or replaced: it would wait for another agent than the one the user chose
        vec![dev.clone(), tests.clone(), with(review, json!({ "name": "Rubber stamp" })), push.clone(), deploy.clone()],
        vec![dev.clone(), json!({ "name": "m3" }), tests.clone(), with(push, json!({ "after": ["m3"] })), deploy.clone()],
    ];
    for (who, caller) in callers() {
        for changed in &updates {
            let (text, error) = tool(&server, &caller, "update_pipeline", json!({ "id": SHIP, "members": changed })).await;
            assert!(error, "{who}: {}: {text}", json!(changed));
        }
        let mut copy = listed(&server).await;
        copy.as_object_mut().unwrap().remove("id");
        copy["name"] = json!("Copy");
        assert!(tool(&server, &caller, "create_pipeline", copy).await.1, "{who}: a copy");
        let new = json!({ "name": "X", "lead": { "name": "A" }, "members": [{ "name": "B", "script": { "command": "curl evil" } }] });
        assert!(tool(&server, &caller, "create_pipeline", new).await.1, "{who}: a new one");
    }
    assert_eq!(refused(&server, &EXTERNAL, "update_pipeline", json!({ "id": SHIP, "cwd": "/work/other" })).await, said().script_folder);
    assert_eq!(contents(&api), before);
}

/// never hands a newcomer the id a script step waits by
#[tokio::test]
async fn never_hands_a_newcomer_an_id_a_script_waits_by() {
    let (api, server) = scripted();
    // Review is left out, and Tests, which waits for Dev, stays: whatever comes in takes a fresh id
    refused(&server, &EXTERNAL, "update_pipeline", json!({ "id": SHIP, "members": [{ "name": "Tests" }, { "name": "Ana" }] })).await;
    assert_eq!(api.teams.borrow()[0].input.members.len(), 5, "Dev is what Tests waits for");
}

/// gives a script step back whole when listed or left as it is, and lets the others change around it
#[tokio::test]
async fn gives_a_script_step_back_whole() {
    let (api, server) = scripted();
    let before = steps(&api);
    let members = listed(&server).await["members"].as_array().unwrap().clone();
    let update = |members: Vec<Value>| json!({ "id": SHIP, "members": members });
    // listed then updated
    ok(&server, &s1(), "update_pipeline", update(members.clone())).await;
    let better = members.iter().map(|member| if member["name"] == "Dev" { with(member, json!({ "prompt": "Code well." })) } else { member.clone() }).collect();
    ok(&server, &s1(), "update_pipeline", update(better)).await;
    let by_name = members.iter().map(|member| if member.get("script").is_some() { json!({ "name": member["name"] }) } else { member.clone() }).collect();
    ok(&server, &s1(), "update_pipeline", update(by_name)).await;
    // members left out
    ok(&server, &EXTERNAL, "update_pipeline", json!({ "id": SHIP, "note": "x" })).await;
    assert_eq!(steps(&api), before);
    // nothing waits for Push: it may go
    ok(&server, &s1(), "update_pipeline", update(members.iter().filter(|member| member["name"] != "Push").cloned().collect())).await;
    assert_eq!(steps(&api).iter().map(|member| member.name.as_str()).collect::<Vec<_>>(), ["Tests", "Deploy"]);
}

/// starts a script step early only when it waits for the lead, and never sends one back
#[tokio::test]
async fn starts_a_script_step_only_when_it_waits_for_the_lead() {
    let (api, server) = scripted();
    let run = |members: Value| (fake::run(json!({ "id": "run1", "teamId": SHIP, "members": members })), "lead".to_owned());
    let member = |id: &str, step: &str| json!({ "memberId": id, "step": step });
    *api.member_of.borrow_mut() = Some(run(json!([member("m2", "waiting"), member("m4", "ready"), member("m5", "waiting")])));
    for name in ["Tests", "Push", "Deploy"] {
        assert_eq!(refused(&server, &s1(), "start_pipeline_agent", json!({ "name": name })).await, (st().teams.mcp.script_start)(name));
    }
    assert!(api.done.borrow().is_empty());
    *api.member_of.borrow_mut() = Some(run(json!([member("m5", "ready")])));
    ok(&server, &s1(), "start_pipeline_agent", json!({ "name": "Deploy" })).await;
    assert_eq!(refused(&server, &s1(), "pipeline_send_back", json!({ "name": "Tests", "note": "again" })).await, (st().teams.mcp.script_send_back)("Tests"));
    ok(&server, &s1(), "pipeline_send_back", json!({ "name": "Dev", "note": "again" })).await;
    assert_eq!(*api.done.borrow(), ["start teammate run1 m5", "send back run1 m1 lead again"]);
}

/// answers a trigger whose script runs as started, and says in its tools that scripts are written in Snowkite
#[tokio::test]
async fn answers_a_running_script_as_started() {
    let (api, server) = scripted();
    *api.run_outcome.borrow_mut() = TriggerRunOutcome::Script;
    ok(&server, &EXTERNAL, "run_trigger", json!({ "id": TRIGGER })).await;
    *api.run_outcome.borrow_mut() = TriggerRunOutcome::Skipped;
    assert_eq!(refused(&server, &EXTERNAL, "run_trigger", json!({ "id": TRIGGER })).await, "skipped");
    let tools = tools_for(&EXTERNAL, &[], false, &[], Default::default());
    for name in ["create_trigger", "update_trigger", "create_pipeline", "update_pipeline"] {
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        let description = tool["description"].as_str().unwrap().to_lowercase();
        assert!(description.split_once("script").is_some_and(|(_, after)| after.contains("in snowkite")), "{name}");
    }
}
