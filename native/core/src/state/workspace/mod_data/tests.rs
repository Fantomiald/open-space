use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::*;
use crate::protocol::{CostReport, Mod, ModService, Quota, TeamsState};
use crate::state::workspace::modview::ModData;

/// only gives a mod what it may ask for
#[test]
fn only_gives_a_mod_what_it_may_ask_for() {
    for name in ["sessions", "quota", "costs", "pipeline", "connection"] {
        assert_eq!(ModData::parse(name).map(ModData::name), Some(name));
    }
    for name in ["secrets", "preferences", "__proto__", "1", ""] {
        assert_eq!(ModData::parse(name), None, "{name}");
    }
}

#[test]
fn the_quota_is_each_windows_share_and_when_it_starts_again() {
    assert_eq!(quota_for_mods(None), Value::Null);
    let quota: Quota = serde_json::from_value(json!({ "fiveHour": 0.5, "resetsAt": 9, "windows": [{ "name": "week", "utilization": 0.1 }], "seenAt": 3 })).unwrap();
    assert_eq!(quota_for_mods(Some(&quota)), json!({ "fiveHour": 0.5, "resetsAt": 9.0, "windows": [{ "name": "week", "utilization": 0.1, "resetsAt": null }] }));
}

/// adds up the costs by day, model and project, every day there even an empty one
#[test]
fn adds_up_the_costs_by_day_model_and_project() {
    // 10 November 2026, noon
    let now = 1_794_312_000_000.0;
    let tokens = json!({ "output": 1_000_000 });
    let report: CostReport = serde_json::from_value(json!({
        "scanning": false,
        "models": [
            { "day": "2026-11-10", "model": "claude-opus-5-5", "tokens": tokens, "turns": 3 },
            { "day": "2026-11-09", "model": "claude-haiku-5-5", "tokens": tokens, "turns": 1 },
            { "day": "2026-01-01", "model": "claude-opus-5-5", "tokens": tokens, "turns": 9 },
        ],
        "projects": [
            { "day": "2026-11-10", "project": "/Users/me/Futur/office", "model": "claude-opus-5-5", "tokens": tokens },
            { "day": "2026-11-09", "project": "/Users/me/Futur/shop", "model": "claude-haiku-5-5", "tokens": tokens },
        ],
    }))
    .unwrap();
    let costs = costs_for_mods(Some(&report), now, 7, &TimeZone::UTC);
    let days = costs["days"].as_array().unwrap();
    assert_eq!(days.len(), 7);
    assert_eq!(days[6], json!({ "day": "2026-11-10", "usd": 20.0, "turns": 3 }));
    assert_eq!(days[0]["day"], "2026-11-04");
    assert_eq!(costs["today"], 20.0);
    assert_eq!(costs["total"], 20.5, "the day of January is not among the last 7");
    assert_eq!(costs["projects"], json!([{ "name": "office", "usd": 20.0 }, { "name": "shop", "usd": 0.5 }]));
    assert_eq!(costs["models"][0], json!({ "name": "Opus 5.5", "usd": 20.0 }));
    assert_eq!(costs_for_mods(None, now, 30, &TimeZone::UTC), Value::Null);
}

fn teams(runs: Value) -> TeamsState {
    serde_json::from_value(json!({
        "teams": [{ "id": "ticket01", "name": "Ticket", "members": [{ "id": "m1", "name": "Dev", "job": "Code" }, { "id": "m2", "name": "QA", "job": "" }] }],
        "runs": runs,
    }))
    .unwrap()
}

fn run(id: &str, at: u64, steps: [&str; 2], team: &str) -> Value {
    json!({ "id": id, "teamId": team, "at": at, "task": format!("task {id}"), "members": [{ "memberId": "m1", "step": steps[0] }, { "memberId": "m2", "step": steps[1] }] })
}

/// tells its own runs only, the latest first, each step by its state
#[test]
fn tells_its_own_runs_only() {
    let state = teams(json!([run("a", 1, ["done", "started"], "ticket01"), run("b", 2, ["blocked", "waiting"], "ticket01"), run("c", 3, ["done", "done"], "other001")]));
    let seen = pipeline_for_mods(&state, Some("ticket01"));
    assert_eq!((seen["id"].as_str(), seen["name"].as_str()), (Some("ticket01"), Some("Ticket")));
    assert_eq!(seen["steps"], json!([{ "name": "Dev", "job": "Code" }, { "name": "QA", "job": "" }]));
    let runs = seen["runs"].as_array().unwrap();
    assert_eq!(runs.iter().map(|run| run["task"].as_str().unwrap()).collect::<Vec<_>>(), ["task b", "task a"]);
    assert_eq!(
        runs[0]["steps"],
        json!([{ "name": "Dev", "state": "now", "blocked": true, "startedAt": null }, { "name": "QA", "state": "next", "blocked": false, "startedAt": null }])
    );
    assert_eq!((runs[0]["ended"].as_bool(), runs[0]["halted"].as_bool()), (Some(false), Some(false)));
    let states: Vec<&str> = runs[1]["steps"].as_array().unwrap().iter().map(|step| step["state"].as_str().unwrap()).collect();
    assert_eq!(states, ["done", "now"]);
}

/// tells nothing to a mod that names no pipeline, or one that is gone
#[test]
fn tells_nothing_to_a_mod_that_names_no_pipeline() {
    assert_eq!(pipeline_for_mods(&teams(json!([])), None), Value::Null);
    assert_eq!(pipeline_for_mods(&TeamsState::default(), Some("ticket01")), Value::Null);
}

/// needs only its keys, and nothing connects on a linked phone
#[test]
fn needs_only_its_keys_and_nothing_connects_on_a_linked_phone() {
    let of = |service, connected, uses: Option<&str>| Mod { connection: Some(service), connected, uses: uses.map(str::to_owned), ..Mod::default() };
    let said = connection_for_mods(&of(ModService::Jira, true, None), true, 3);
    assert_eq!(said, json!({ "service": "jira", "connected": true, "problem": null, "through": "keys", "at": "3 " }));
    assert_eq!(connection_for_mods(&of(ModService::Jira, false, None), true, 0)["problem"], "connect");
    assert_eq!(connection_for_mods(&of(ModService::Sentry, true, Some("one")), true, 0)["through"], "account");
    let phone = connection_for_mods(&of(ModService::Jira, true, None), false, 0);
    assert_eq!((&phone["problem"], &phone["connected"]), (&json!("computer"), &json!(false)));
}
