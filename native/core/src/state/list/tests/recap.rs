//! src/state/recap.test.ts.

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{Absence, PermissionPrompt, RunEnd, Session, Trigger, TriggerRun};
use crate::state::list::queue::Seen;
use crate::state::list::recap::*;
use crate::state::list::status::RunReason;

fn session(id: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "name": id, "cwd": "/work", "state": "wait", "stateSince": 1500, "createdAt": 0, "turns": 2, "lastSeq": 5 }), more))
}

fn prompt(more: Value) -> PermissionPrompt {
    read(with(json!({ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": true }), more))
}

fn prompt_value(more: Value) -> Value {
    with(json!({ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": true }), more)
}

fn question(more: Value) -> Value {
    with(json!({ "question": "Which one?", "header": "Pick", "multiSelect": false, "options": [{ "label": "A", "description": "" }, { "label": "B", "description": "" }] }), more)
}

fn trigger(id: &str) -> Trigger {
    read(json!({ "id": id, "name": id }))
}

fn run(trigger_id: &str, at: u64, more: Value) -> TriggerRun {
    read(with(json!({ "id": format!("{trigger_id}{at}"), "triggerId": trigger_id, "at": at, "source": "cron", "outcome": "started", "end": "succeeded" }), more))
}

/// What the triggers' logic says of these runs: how each one ended.
fn judge(run: &TriggerRun, _: Option<&Session>) -> RunVerdict {
    match run.end {
        Some(RunEnd::Errored | RunEnd::Capped) => RunVerdict::Failed,
        Some(RunEnd::Succeeded) => RunVerdict::Ok,
        _ => RunVerdict::Other,
    }
}

#[derive(Default)]
struct Given {
    sessions: Vec<Session>,
    triggers: Vec<Trigger>,
    runs: Vec<TriggerRun>,
    dismissed: Vec<String>,
    seen: Seen,
}

impl Given {
    fn recap(&self) -> Recap<'_> {
        recap_of(&RecapInput {
            sessions: &self.sessions,
            team_runs: &[],
            seen: &self.seen,
            triggers: &self.triggers,
            runs: &self.runs,
            dismissed: &self.dismissed,
            absence: Absence { from: 1000.0, to: 2000.0 },
            reason: &|_| RunReason::Resting,
            judge: &judge,
        })
    }
}

fn of(sessions: Vec<Session>) -> Given {
    Given { sessions, ..Given::default() }
}

fn todo(since: u64) -> Value {
    json!([{ "id": "p", "text": "choose", "since": since }])
}

/// puts what blocks a session first, the longest wait on top, even from before the absence
#[test]
fn puts_what_blocks_a_session_first_the_longest_wait_on_top() {
    let given = of(vec![
        session("todo", json!({ "pending": todo(1100) })),
        session("late", json!({ "state": "perm", "stateSince": 1800, "permissions": [prompt_value(json!({}))] })),
        session("early", json!({ "state": "perm", "stateSince": 10, "permissions": [prompt_value(json!({ "questions": [question(json!({}))] }))] })),
    ]);
    let asks: Vec<(&str, &str)> = given
        .recap()
        .asks
        .iter()
        .map(|ask| {
            let kind = match ask.kind {
                AskKind::Question { .. } => "question",
                AskKind::Permission { .. } => "permission",
                AskKind::Elsewhere { .. } => "elsewhere",
                AskKind::Pending { .. } => "pending",
            };
            (ask.session.id.as_str(), kind)
        })
        .collect();
    assert_eq!(asks, [("early", "question"), ("late", "permission"), ("todo", "pending")]);
}

/// leaves out the points older than the absence and those of a session back at work
#[test]
fn leaves_out_old_points_and_those_of_a_session_back_at_work() {
    let given = of(vec![session("old", json!({ "stateSince": 10, "pending": todo(10) })), session("busy", json!({ "state": "work", "pending": todo(1100) }))]);
    assert!(given.recap().asks.is_empty());
}

/// shows a session once: waiting on the user, it is not among the finished ones
#[test]
fn shows_a_session_once() {
    let given = of(vec![session("todo", json!({ "pending": todo(1100) }))]);
    let recap = given.recap();
    assert_eq!((recap.asks.len(), recap.finished.len()), (1, 0));
}

/// lists what finished during the absence and was not read, with the result of that turn only
#[test]
fn lists_what_finished_and_was_not_read() {
    let mut given = of(vec![
        session("done", json!({ "result": { "text": "It works.", "turn": 2 } })),
        session("newer", json!({ "stateSince": 1900, "result": { "text": "Older turn.", "turn": 1 } })),
        session("read", json!({})),
        session("before", json!({ "stateSince": 900 })),
        session("after", json!({ "stateSince": 2100 })),
    ]);
    given.seen = Seen::from([("read".to_owned(), 5)]);
    let finished: Vec<(&str, Option<&str>)> = given.recap().finished.iter().map(|each| (each.session.id.as_str(), each.result)).collect();
    assert_eq!(finished, [("newer", None), ("done", Some("It works."))]);
}

fn failed<'a>(recap: &Recap<'a>) -> Vec<String> {
    recap.failures.iter().map(|failure| failure.name.to_owned()).collect()
}

/// keeps the last run of each automaton: failed unless put away, or counted when it went well
#[test]
fn keeps_the_last_run_of_each_automaton() {
    let ended = |end: &str| json!({ "end": end });
    let runs = vec![
        run("ok", 1500, json!({})),
        run("bad", 1500, ended("capped")),
        run("fixed", 1500, ended("errored")),
        run("fixed", 1800, json!({})),
        run("old", 10, ended("errored")),
        run("again", 1500, ended("errored")),
        run("again", 2500, json!({})),
    ];
    let dismissed = run_key(&runs[1]);
    assert_eq!(dismissed, "bad:1500");
    let mut given = Given { triggers: ["ok", "bad", "fixed", "old", "again"].map(trigger).into(), runs, ..Given::default() };
    let recap = given.recap();
    assert_eq!((failed(&recap), recap.quiet_triggers), (vec!["bad".to_owned()], 2));
    given.dismissed = vec![dismissed];
    assert!(given.recap().failures.is_empty());
}

/// tells a failed session apart, once, its run included
#[test]
fn tells_a_failed_session_apart_once() {
    let mut given = of(vec![session("crash", json!({ "state": "error", "error": "exit 1" }))]);
    given.triggers = vec![trigger("t")];
    given.runs = vec![run("t", 1400, json!({ "end": "errored", "sessionId": "crash" }))];
    let recap = given.recap();
    assert!(matches!(recap.failures.as_slice(), [RecapFailure { what: Failure::Session(_), .. }]));
}

/// opens by itself for something to settle, a failure or three finished sessions
#[test]
fn opens_by_itself_for_something_to_settle_or_three_finished() {
    let finished = |count: usize| of((0..count).map(|index| session(&format!("s{index}"), json!({}))).collect());
    assert!(!worth_opening(&finished(2).recap()));
    assert!(worth_opening(&finished(3).recap()));
    assert!(worth_opening(&of(vec![session("crash", json!({ "state": "error" }))]).recap()));
    assert!(recap_empty(&finished(0).recap()));
}

/// allows only a request shown whole
#[test]
fn allows_only_a_request_shown_whole() {
    assert!(allowed_here(&prompt(json!({}))));
    let long = "x".repeat(300);
    for more in [
        json!({ "detail": "a\nb" }),
        json!({ "detail": "rm a      && rm b" }),
        json!({ "detail": "rm a\u{feff}\u{feff}&& rm b" }),
        json!({ "detail": "cut…" }),
        json!({ "detail": long }),
        json!({ "detail": "" }),
        json!({ "detail": " \u{a0} " }),
        json!({ "secrets": ["KEY"] }),
        json!({ "keys": { "forks": [] } }),
        json!({ "questions": [] }),
        json!({ "diff": { "path": "a", "status": "modified", "added": 1, "removed": 0, "patch": "" } }),
    ] {
        assert!(!allowed_here(&prompt(more.clone())), "{more}");
    }
}

/// takes one question with one choice, the others open the session
#[test]
fn takes_one_question_with_one_choice() {
    let asked = |questions: Value| answered_here(&prompt(json!({ "questions": questions }))).is_some();
    assert!(asked(json!([question(json!({}))])));
    assert!(!asked(json!([question(json!({})), question(json!({}))])));
    assert!(!asked(json!([question(json!({ "multiSelect": true }))])));
    assert!(answered_here(&prompt(json!({}))).is_none());
}

#[test]
fn a_day_back_is_the_absence_when_none_is_known() {
    assert_eq!(last_day(100_000_000.0), Absence { from: 13_600_000.0, to: 100_000_000.0 });
}
