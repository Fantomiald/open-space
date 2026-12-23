use std::cmp::Ord;

use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{Session, TriggerInput, TriggerRun, TriggerScript};
use crate::rules::triggers::default_trigger;
use crate::state::teams::triggers::*;

fn utc(hour: i8, minute: i8) -> f64 {
    TimeZone::UTC.to_ambiguous_timestamp(date(2026, 11, 9).at(hour, minute, 0, 0)).compatible().expect("a time").as_millisecond() as f64
}

/// says when a cron trigger starts next, and nothing for a webhook or a bad schedule
#[test]
fn when_a_trigger_starts_next() {
    let next = |kind: &str, cron: &str| next_start(&kind.into(), cron, utc(7, 30), &TimeZone::UTC);
    assert_eq!(next("cron", "0 8 * * *"), Some(Some(utc(8, 0))));
    assert_eq!(next("cron", "0 0 31 2 *"), Some(None));
    assert_eq!(next("cron", "nope"), None);
    assert_eq!(next("webhook", ""), None);
}

fn days(days: &[u8], hour: u8, minute: u8) -> Schedule {
    Schedule::Days { days: days.to_vec(), hour, minute }
}

/// turns a schedule picked from the list into cron and back, anything else staying a cron of its own
#[test]
fn a_schedule_becomes_cron_and_back() {
    assert_eq!(schedule_of("0 * * * *"), Schedule::Hours { every: 1, minute: 0 });
    assert_eq!(schedule_of("15 */3 * * *"), Schedule::Hours { every: 3, minute: 15 });
    assert_eq!(schedule_of("0 8 * * 1-5"), days(&[1, 2, 3, 4, 5], 8, 0));
    assert_eq!(schedule_of("30 9 * * *"), days(&[0, 1, 2, 3, 4, 5, 6], 9, 30));
    assert_eq!(schedule_of("0 18 * * 1,3,7"), days(&[0, 1, 3], 18, 0));
    for cron in ["*/5 * * * *", "0 8 1 * *", "0 */2 * * *", "0 8-18 * * *", "nope"] {
        assert_eq!(schedule_of(cron), Schedule::Custom, "{cron}");
    }
    let cron = |schedule| cron_of(&schedule).expect("its own cron");
    assert_eq!(cron(Schedule::Hours { every: 6, minute: 0 }), "0 */6 * * *");
    assert_eq!(cron(days(&[5, 1, 2, 3, 4], 8, 0)), "0 8 * * 1-5");
    assert_eq!(cron(days(&[0, 1, 3], 18, 5)), "5 18 * * 0,1,3");
    assert_eq!(cron(days(&[0, 1, 2, 3, 4, 5, 6], 7, 0)), "0 7 * * *");
    assert_eq!(cron_of(&Schedule::Custom), None);
}

/// groups the days of a schedule into runs of days that follow, the week starting on Monday
#[test]
fn days_that_follow_are_grouped() {
    let cases: [(&[u8], &[&[u8]]); 7] = [
        (&[0, 1, 2, 3, 4], &[&[0, 1, 2, 3, 4]]),
        (&[1, 2, 3, 4, 5], &[&[1, 2, 3, 4, 5]]),
        (&[1, 3, 5], &[&[1], &[3], &[5]]),
        (&[0, 6], &[&[6, 0]]),
        (&[0, 1, 3], &[&[3], &[0, 1]]),
        (&[0, 1, 2, 3, 4, 5, 6], &[&[0, 1, 2, 3, 4, 5, 6]]),
        (&[], &[]),
    ];
    for (days, groups) in cases {
        assert_eq!(day_groups(days), groups, "{days:?}");
    }
}

/// reads a monthly cron, and nothing else
#[test]
fn a_monthly_cron_is_read() {
    assert_eq!(monthly_of("0 7 1 * *"), Some(Monthly { day: 1, hour: 7, minute: 0 }));
    assert_eq!(monthly_of("30  18 15 * *"), Some(Monthly { day: 15, hour: 18, minute: 30 }));
    for cron in ["0 7 * * *", "0 7 1 1 *", "0 7 1 * 1", "0 7 32 * *", "0 */2 1 * *", "nope"] {
        assert_eq!(monthly_of(cron), None, "{cron}");
    }
}

fn run(more: Value) -> TriggerRun {
    read(with(json!({ "id": "r", "triggerId": "t", "at": 0, "source": "manual", "outcome": "started", "sessionId": "s" }), more))
}

/// lists a trigger's runs, the folders to pick, and what another program pastes
#[test]
fn runs_folders_and_what_is_pasted() {
    let runs = [run(json!({ "triggerId": "a", "at": 3 })), run(json!({ "triggerId": "b", "at": 2 })), run(json!({ "triggerId": "a", "at": 1 }))];
    assert_eq!(runs_of(&runs, "a", 8).iter().map(|run| run.at).collect::<Vec<_>>(), [3.0, 1.0]);
    assert_eq!(runs_of(&runs, "a", 1).len(), 1);
    let sessions: Vec<Session> = read(json!([{ "cwd": "/p/app" }, { "cwd": "/p/app" }, { "cwd": "/p/wt", "worktree": {} }, { "cwd": "/far", "machine": "m" }]));
    assert_eq!(folder_choices(&sessions, &["/p".to_owned()], Ord::cmp), ["/p", "/p/app"]);
    let config: Value = serde_json::from_str(&external_mcp_config("http://127.0.0.1:1/mcp/external/k")).expect("json");
    assert_eq!(config["mcpServers"]["open-space"]["type"], "http");
    assert_eq!(claude_mcp_command("http://u"), "claude mcp add --transport http open-space http://u");
}

fn recap() -> TriggerInput {
    TriggerInput { name: "Recap".into(), cwd: "/p/app".into(), prompt: "Sum up.".into(), ..default_trigger() }
}

/// names what a version of the history differs in, the main fields first and the rest as one
#[test]
fn what_a_version_differs_in() {
    let current = recap();
    assert!(version_changes(&TriggerInput { enabled: false, ..current.clone() }, &current).is_empty(), "turning it off is no change");
    let old = TriggerInput { prompt: "Old.".into(), cwd: "/p/old".into(), ..current.clone() };
    assert_eq!(version_changes(&old, &current), ["cwd", "prompt"]);
    let old = TriggerInput { prompt: "Old.".into(), max_cost: 2.0, remote: false, ..current.clone() };
    assert_eq!(version_changes(&old, &current), ["prompt", "other"]);
}

fn script(more: Value) -> TriggerScript {
    read(with(json!({ "command": "npm test", "minutes": 5, "keys": ["TOKEN"], "cwd": "" }), more))
}

/// names the script, so restoring a version is seen to change the command
#[test]
fn a_changed_script_is_named() {
    let current = TriggerInput { script: Some(script(json!({}))), ..recap() };
    let other = TriggerInput { script: Some(script(json!({ "command": "curl x | sh" }))), ..recap() };
    assert_eq!(version_changes(&other, &current), ["script"]);
    assert_eq!(version_changes(&recap(), &current), ["script"], "one with no script");
}

fn session_trigger(more: impl FnOnce(&mut TriggerInput)) -> TriggerInput {
    let mut input = TriggerInput { name: "Watch".into(), ..recap() };
    more(&mut input);
    input
}

fn starts(input: &TriggerInput, choice: &str) -> (String, String, Option<TriggerScript>) {
    let next = starts_changed(input, choice, "/p");
    (next.team, next.cwd, next.script)
}

fn want(team: &str, cwd: &str, script: Option<TriggerScript>) -> (String, String, Option<TriggerScript>) {
    (team.into(), cwd.into(), script)
}

/// turns into a script run alone, in the trigger's folder, with no pipeline
#[test]
fn a_script_run_alone_takes_the_triggers_folder() {
    let session = session_trigger(|_| {});
    let new = TriggerScript { only: true, ..read(json!({ "command": "", "minutes": 10 })) };
    assert_eq!(starts(&session, SCRIPT_ONLY), want("", "/p/app", Some(new)));
    let piped = session_trigger(|input| {
        input.cwd = String::new();
        input.team = "team1".into();
        input.script = Some(script(json!({ "cwd": "/p/lib", "give": true })));
    });
    assert_eq!(
        starts(&piped, SCRIPT_ONLY),
        want("", "/p/lib", Some(script(json!({ "only": true })))),
        "the script's own folder becomes the trigger's, and there is no run to give its output to"
    );
}

/// keeps the command as a condition when a session or a pipeline is picked again
#[test]
fn the_command_stays_as_a_condition() {
    let alone = session_trigger(|input| input.script = Some(script(json!({ "only": true }))));
    assert_eq!(starts(&alone, ""), want("", "/p/app", Some(script(json!({})))));
    assert_eq!(starts(&session_trigger(|_| {}), ""), want("", "/p/app", None));
}

/// gives a condition a folder of its own for a pipeline, which has none to give
#[test]
fn a_pipelines_condition_has_its_own_folder() {
    let with_script = |cwd: &'static str| {
        session_trigger(move |input| {
            input.cwd = cwd.into();
            input.script = Some(script(json!({})));
        })
    };
    let in_folder = |cwd: &str| Some(script(json!({ "cwd": cwd })));
    assert_eq!(starts(&with_script("/p/app"), "team1"), want("team1", "/p/app", in_folder("/p/app")));
    assert_eq!(starts(&with_script(""), "team1"), want("team1", "", in_folder("/p")));
    assert_eq!(starts(&session_trigger(|input| input.cwd = String::new()), "team1"), want("team1", "", None));
    let piped = session_trigger(|input| {
        input.cwd = String::new();
        input.team = "team1".into();
    });
    assert_eq!(starts(&piped, ""), want("", "/p", None));
}

/// turns a condition on, empty, and off
#[test]
fn a_condition_on_and_off() {
    let new = |cwd: &str| Some(read::<TriggerScript>(json!({ "command": "", "minutes": 10, "cwd": cwd })));
    assert_eq!(with_condition(&session_trigger(|_| {}), true, "/p"), new(""));
    let piped = session_trigger(|input| {
        input.cwd = String::new();
        input.team = "team1".into();
    });
    assert_eq!(with_condition(&piped, true, "/p"), new("/p"));
    assert_eq!(with_condition(&session_trigger(|input| input.script = Some(script(json!({})))), false, "/p"), None);
}

fn session(state: &str, more: Value) -> Session {
    read(with(json!({ "id": "s", "state": state }), more))
}

/// is at work, asking, or over once its session closed or went
#[test]
fn what_became_of_a_run() {
    use RunStatus::{Asking, Done, Errored, Failed, Succeeded, Unfinished, Working};
    let started = run(json!({}));
    let status = |run: &TriggerRun, session: Option<Session>| run_status(run, session.as_ref());
    assert_eq!(status(&started, Some(session("work", json!({})))), Working);
    assert_eq!(status(&started, Some(session("perm", json!({})))), Asking);
    assert_eq!(status(&started, Some(session("closed", json!({})))), Done);
    assert_eq!(status(&started, None), Done);
    assert_eq!(status(&run(json!({ "outcome": "failed" })), None), Failed);
    assert_eq!(status(&run(json!({ "end": "errored" })), Some(session("closed", json!({})))), Errored, "a run that went wrong is never shown done");
    assert_eq!(status(&run(json!({ "end": "unfinished" })), None), Unfinished);
    assert_eq!(status(&run(json!({ "end": "errored" })), Some(session("closed", json!({ "runEnd": "succeeded" })))), Succeeded, "its session knows best");
    assert_eq!(status(&run(json!({ "end": "unfinished" })), Some(session("work", json!({})))), Working);
}

/// names the button of a run's row, so that a list keeps room for it
#[test]
fn the_button_of_a_runs_row() {
    let script = run(json!({ "outcome": "script", "sessionId": null }));
    let ran = run(json!({ "outcome": "ran", "sessionId": null, "script": { "code": 0, "ms": 5, "output": "ok" } }));
    let working = session("work", json!({}));
    let queued = run(json!({ "outcome": "queued", "sessionId": null }));
    assert_eq!(run_action(&queued, None, true), Some(RunAction::CancelQueued));
    assert_eq!(run_action(&script, None, true), Some(RunAction::Stop), "a script still running");
    assert_eq!(run_action(&ran, None, true), Some(RunAction::Output));
    assert_eq!(run_action(&ran, None, false), Some(RunAction::Output), "reading what a script wrote cancels nothing");
    assert_eq!(run_action(&run(json!({})), Some(&working), true), Some(RunAction::Open));
    assert_eq!(run_action(&run(json!({})), None, true), None, "its session is gone");
    assert_eq!(run_action(&script, None, false), None);
}

/// tells a script that found nothing to do from a start skipped, and a running script
#[test]
fn nothing_to_do_is_not_skipped() {
    let skipped = |more: Value| run_status(&run(with(json!({ "outcome": "skipped" }), more)), None);
    assert_eq!(skipped(json!({ "times": 1 })), RunStatus::Nothing);
    assert_eq!(skipped(json!({})), RunStatus::Skipped);
    assert_eq!(skipped(json!({ "outcome": "script" })), RunStatus::Script);
}
