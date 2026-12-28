use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{Trigger, TriggerRun};
use crate::state::teams::board::*;
use crate::state::teams::triggers::RunStatus;

fn at(day: i8, hour: i8) -> f64 {
    TimeZone::UTC.to_ambiguous_timestamp(date(2026, 12, day).at(hour, 0, 0, 0)).compatible().expect("a time").as_millisecond() as f64
}

fn now() -> f64 {
    at(18, 1)
}

fn trigger(id: &str, more: Value) -> Trigger {
    read(with(json!({ "id": id, "name": id, "cwd": "/work", "prompt": "go", "kind": "cron", "cron": "0 8 * * *", "enabled": true }), more))
}

fn run(id: &str, trigger: &str, hours_ago: f64, more: Value) -> TriggerRun {
    read(with(json!({ "id": id, "triggerId": trigger, "at": now() - hours_ago * 3_600_000.0, "source": "cron", "outcome": "started", "end": "succeeded" }), more))
}

fn triggers() -> Vec<Trigger> {
    vec![
        trigger("daily", json!({})),
        trigger("early", json!({ "cron": "0 3 * * *" })),
        trigger("hook", json!({ "kind": "webhook", "cron": "" })),
        trigger("off", json!({ "enabled": false })),
    ]
}

fn runs() -> Vec<TriggerRun> {
    vec![
        run("a", "daily", 17.0, json!({})),
        run("b", "early", 22.0, json!({ "end": "capped" })),
        run("c", "daily", 41.0, json!({ "end": "errored" })),
        run("d", "hook", 3.0, json!({ "source": "test" })),
        run("e", "daily", 24.0 * 9.0, json!({})),
        run("f", "daily", 24.0 * 10.0, json!({ "end": "errored" })),
    ]
}

/// filters by kind, by pause and by what is to check
#[test]
fn triggers_filtered() {
    let triggers = triggers();
    let kept = |filter| triggers.iter().filter(|each| matches_filter(filter, each, None)).map(|each| each.id.as_str()).collect::<Vec<_>>();
    assert_eq!(kept(BoardFilter::Webhook), ["hook"]);
    assert_eq!(kept(BoardFilter::Paused), ["off"]);
    assert!(matches_filter(BoardFilter::Check, &triggers[0], Some(RunTone::Capped)));
}

/// puts a question first, then a bad last run, then a run at work
#[test]
fn what_to_watch_first() {
    assert_eq!(watch_of(Some(Busy::Perm), Some(RunTone::Bad)), Some(WatchKind::Ask));
    assert_eq!(watch_of(Some(Busy::Work), Some(RunTone::Capped)), Some(WatchKind::Check));
    assert_eq!(watch_of(Some(Busy::Work), Some(RunTone::Ok)), Some(WatchKind::Work));
    assert_eq!(watch_of(None, Some(RunTone::Ok)), None);
    assert_eq!(watch_of(None, None), None);
}

/// counts a script run alone that failed as to check, and leaves one that found nothing quiet
#[test]
fn a_failed_script_is_to_check() {
    let failed = run("g", "alone", 1.0, json!({ "end": "errored" }));
    assert!(needs_check(last_tones(std::slice::from_ref(&failed), &[]).get("alone").copied()));
    let nothing = run("h", "alone", 0.0, json!({ "outcome": "skipped", "end": null, "times": 12 }));
    assert_eq!(tone_of(RunStatus::Nothing), RunTone::Idle);
    assert_eq!(last_tones(&[nothing, failed], &[]).get("alone"), Some(&RunTone::Idle));
}

/// finds the run whose script is at work
#[test]
fn the_script_at_work() {
    let working = run("i", "daily", 0.0, json!({ "outcome": "script", "end": null }));
    let all: Vec<TriggerRun> = [vec![working], runs()].concat();
    assert_eq!(script_run_of(&all, "daily").map(|run| run.id.as_str()), Some("i"));
    assert!(script_run_of(&runs(), "daily").is_none());
    assert!(script_run_of(&all[..1], "early").is_none());
}
