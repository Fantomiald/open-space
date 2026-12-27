use serde_json::{Value, json};
use shared::automation::teams::{default_team, parse_team_input};
use shared::automation::triggers::{default_trigger, parse_trigger_input};
use shared::types::SpawnedPolicy;

use super::spawned::{RestRefusal, may_rest_when_done, rest_refusal, spawned_policy};
use super::test_session;

/// follow their trigger's or pipeline's choice, a pipeline launched before it kept, and any other caller's are kept
#[test]
fn follow_the_choice_of_their_trigger_or_pipeline() {
    let of_trigger = |id: &str| (id == "hidden1234").then_some(SpawnedPolicy::Hide);
    let of_run = |id: &str| (id == "run-keep").then_some(SpawnedPolicy::Keep);
    let policy = |changes: Value| spawned_policy(Some(&test_session(changes)), &of_trigger, &of_run);
    let team = |run: &str, member: &str| json!({ "team": { "runId": run, "teamId": "t", "name": "P", "member": member } });

    assert_eq!(policy(json!({ "trigger": { "id": "hidden1234", "name": "Night" } })), SpawnedPolicy::Hide);
    assert_eq!(policy(json!({ "trigger": { "id": "other12345", "name": "Gone" } })), SpawnedPolicy::Close);
    assert_eq!(policy(team("run-keep", "m1")), SpawnedPolicy::Keep);
    assert_eq!(policy(team("run-x", "lead")), SpawnedPolicy::Keep);
    assert_eq!(policy(json!({})), SpawnedPolicy::Keep, "a session of the user");
    assert_eq!(spawned_policy(None, &of_trigger, &of_run), SpawnedPolicy::Keep, "a bot or the external program");
}

/// rest only once nothing is left for the user nor held by their process
#[test]
fn rest_only_once_nothing_is_left() {
    let may = |changes: Value| {
        let mut done = json!({ "restWhenDone": true });
        for (key, value) in changes.as_object().unwrap() {
            done[key] = value.clone();
        }
        may_rest_when_done(&test_session(done))
    };
    assert!(may(json!({})));
    assert!(!may_rest_when_done(&test_session(json!({}))));
    assert!(!may(json!({ "state": "work" })));
    assert!(!may(json!({ "resting": true })));
    assert!(!may(json!({ "permissions": [{ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "", "canAlways": false }] })));
    assert!(!may(json!({ "queued": [{ "id": "q", "text": "more" }] })));
    assert!(!may(json!({ "subagents": [{ "id": "a", "name": "x", "type": "y" }] })));
    assert!(!may(json!({ "background": [{ "id": "b", "description": "x" }] })));
    assert!(!may(json!({ "pending": [{ "id": "p", "text": "a key to give", "since": 0 }] })));
    assert!(!may(json!({ "remoteSession": "cse_1" })));
    assert!(!may(json!({ "scheduled": 1 })));
    assert!(!may(json!({ "pausedUntil": 5 })));
    // an empty list and no wake-up hold nothing back
    assert!(may(json!({ "queued": [], "background": [], "pending": [], "scheduled": 0 })));
}

/// are put to rest by the session that started them, and once idle by one the user leads
#[test]
fn are_put_to_rest_by_the_session_that_started_them_or_once_idle() {
    let child = test_session(json!({ "id": "child", "spawnedBy": "parent" }));
    let of_user = |over: Value| {
        let mut raw = json!({ "id": "started-by-user", "state": "wait" });
        raw.as_object_mut().unwrap().extend(over.as_object().unwrap().clone());
        test_session(raw)
    };
    assert_eq!(rest_refusal("parent", true, Some(&child)), None);
    assert_eq!(rest_refusal("parent", true, Some(&of_user(json!({})))), Some(RestRefusal::NotYours));
    assert_eq!(rest_refusal("other", false, Some(&of_user(json!({})))), None);
    for busy in [json!({ "state": "work" }), json!({ "state": "perm" }), json!({ "queued": [{ "id": "q", "text": "next" }] })] {
        assert_eq!(rest_refusal("other", false, Some(&of_user(busy))), Some(RestRefusal::Busy));
    }
    assert_eq!(rest_refusal("self", false, Some(&test_session(json!({ "id": "self", "spawnedBy": "self" })))), Some(RestRefusal::NotYours));
    assert_eq!(rest_refusal("parent", false, None), Some(RestRefusal::Unknown));
}

/// keep the choice in the triggers and pipelines, absent from a file of before
#[test]
fn keep_the_choice_in_the_triggers_and_pipelines() {
    let filled = |mut base: Value, changes: Value| {
        for (key, value) in changes.as_object().unwrap() {
            base[key] = value.clone();
        }
        base
    };
    let trigger = |name: &str| {
        let mut input = serde_json::to_value(default_trigger()).unwrap();
        input.as_object_mut().unwrap().remove("spawned");
        filled(input, json!({ "name": name, "cwd": "/w", "prompt": "go" }))
    };
    let before = parse_trigger_input(&trigger("Old"), &default_trigger()).unwrap();
    assert_eq!(before.spawned, SpawnedPolicy::Close);
    let hidden = parse_trigger_input(&filled(trigger("H"), json!({ "spawned": "hide" })), &default_trigger()).unwrap();
    assert_eq!(hidden.spawned, SpawnedPolicy::Hide);
    let odd = parse_trigger_input(&json!({ "spawned": "explode" }), &hidden).unwrap();
    assert_eq!(odd.spawned, SpawnedPolicy::Hide, "a value that does not fit leaves it as it was");

    let mut team = serde_json::to_value(default_team()).unwrap();
    team.as_object_mut().unwrap().remove("spawned");
    let team = filled(team, json!({ "name": "P", "cwd": "/w", "lead": { "name": "Nora" } }));
    assert_eq!(parse_team_input(&filled(team.clone(), json!({ "spawned": "keep" }))).unwrap().spawned, Some(SpawnedPolicy::Keep));
    assert_eq!(parse_team_input(&team).unwrap().spawned, None);
}
