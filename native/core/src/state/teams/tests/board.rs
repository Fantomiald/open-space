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

/// counts the week, its success and its trend, what to check and the next start
#[test]
fn the_week_is_counted() {
    let stats = board_stats(&triggers(), &runs(), &[], now(), &TimeZone::UTC);
    assert_eq!(stats, BoardStats { runs: 3, capped: 1, success: Some(33), trend: Some(-17), check: 1, next: Some(Next { at: at(18, 3), count: 1 }) });
}

/// counts the runs of each of the last seven days, today last
#[test]
fn the_runs_of_the_last_seven_days() {
    assert_eq!(week_bars(&runs(), now(), &TimeZone::UTC), [0, 0, 0, 0, 1, 2, 0]);
}

/// filters, sorts by next start, and shows the last five runs oldest first
#[test]
fn triggers_filtered_sorted_and_their_last_runs() {
    let triggers = triggers();
    let kept = |filter| triggers.iter().filter(|each| matches_filter(filter, each, None)).map(|each| each.id.as_str()).collect::<Vec<_>>();
    assert_eq!(kept(BoardFilter::Webhook), ["hook"]);
    assert_eq!(kept(BoardFilter::Paused), ["off"]);
    assert!(matches_filter(BoardFilter::Check, &triggers[0], Some(RunTone::Capped)));
    let sorted = sort_triggers(&triggers, BoardSort::Next, now(), &TimeZone::UTC, Ord::cmp);
    assert_eq!(sorted.iter().map(|each| each.id.as_str()).collect::<Vec<_>>(), ["early", "daily", "hook", "off"]);
    let by_name = sort_triggers(&triggers, BoardSort::Name, now(), &TimeZone::UTC, Ord::cmp);
    assert_eq!(by_name[0].id, "daily");
    use RunStatus::{Errored, Succeeded};
    assert_eq!(last_five(&runs(), "daily", &[]), [None, Some(Errored), Some(Succeeded), Some(Errored), Some(Succeeded)]);
}

/// puts the runs of the last day and the starts of the next on one track
#[test]
fn a_day_behind_and_a_day_ahead() {
    let marks = day_marks(&triggers(), &runs(), &[], now(), DAY, &TimeZone::UTC);
    let seen: Vec<_> = marks.iter().map(|mark| (mark.trigger_id.as_str(), mark.tone)).collect();
    assert_eq!(seen, [("early", Some(RunTone::Capped)), ("daily", Some(RunTone::Ok)), ("early", None), ("daily", None)]);
    assert!(marks.iter().all(|mark| (0.0..=1.0).contains(&mark.left)));
    let hours: Vec<_> = day_ticks(now(), DAY, 6, &TimeZone::UTC).iter().map(|tick| tick.hour).collect();
    assert_eq!(hours, [6, 12, 18, 0, 6, 12, 18, 0]);
}

/// gives each of the last 14 days the worst end of its runs, tests left out
#[test]
fn the_worst_end_of_each_day() {
    let tones = day_tones(&runs(), "daily", &[], now(), 14, &TimeZone::UTC);
    assert_eq!(tones.len(), 14);
    for (day, tone) in [(13, None), (12, Some(RunTone::Ok)), (11, Some(RunTone::Bad)), (4, Some(RunTone::Ok)), (3, Some(RunTone::Bad))] {
        assert_eq!(tones[day], tone, "{day}");
    }
    assert!(day_tones(&runs(), "hook", &[], now(), 14, &TimeZone::UTC).iter().all(Option::is_none));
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
    let alone = [trigger("alone", json!({ "script": { "command": "false", "minutes": 1, "only": true } }))];
    let failed = run("g", "alone", 1.0, json!({ "end": "errored" }));
    assert_eq!(board_stats(&alone, std::slice::from_ref(&failed), &[], now(), &TimeZone::UTC).check, 1);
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
