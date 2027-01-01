use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::TeamRun;
use crate::state::teams::run_list::{RunKind, run_days, run_kind, run_stage};
use crate::state::teams::runs::Seen;
use crate::words;

fn run(id: &str, at: f64, more: Value) -> TeamRun {
    let plain = json!({ "id": id, "teamId": "t", "teamName": "Release", "at": at, "task": id, "members": [{ "memberId": "dev", "name": "Dev", "step": "started" }, { "memberId": "qa", "name": "Kiki", "step": "waiting" }] });
    read(with(plain, more))
}

fn members(steps: [&str; 2]) -> Value {
    json!({ "members": [{ "memberId": "dev", "name": "Dev", "step": steps[0] }, { "memberId": "qa", "name": "Kiki", "step": steps[1] }] })
}

fn kind(run: &TeamRun) -> RunKind {
    run_kind(run, &[], &Seen::new())
}

#[test]
fn says_where_a_run_stands() {
    let ended = |steps| with(members(steps), json!({ "ended": true }));
    let kinds = [
        members(["ready", "waiting"]),
        ended(["done", "done"]),
        ended(["done", "started"]),
        json!({ "error": "No folder" }),
        json!({ "halted": true }),
        members(["done", "done"]),
        members(["done", "waiting"]),
    ];
    let kinds = kinds.map(|more| kind(&run("a", 1.0, more)));
    assert_eq!(kinds, [RunKind::Ask, RunKind::Done, RunKind::Halted, RunKind::Failed, RunKind::Halted, RunKind::Done, RunKind::Work]);
}

#[test]
fn puts_those_that_wait_for_the_user_first_then_the_days() {
    let day = 86_400_000.0;
    let over = json!({ "ended": true });
    let runs = [
        run("old", day, over.clone()),
        run("new", 2.0 * day, over.clone()),
        run("newer", 2.0 * day + 5.0, over),
        run("work", 9.0 * day, json!({})),
        run("asks", 3.0 * day, members(["ready", "waiting"])),
    ];
    let all: Vec<&TeamRun> = runs.iter().collect();
    let shown = |query: &str| {
        let days = run_days(&all, kind, query, &TimeZone::UTC);
        days.iter().map(|day| (day.day.clone().unwrap_or_default(), day.runs.iter().map(|run| run.id.clone()).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>()
    };
    let said = |day: &str, runs: &str| (day.to_owned(), runs.to_owned());
    assert_eq!(shown(""), [said("", "asks work"), said("1970-01-03", "newer new"), said("1970-01-02", "old")]);
    assert_eq!(shown(" NEWER "), [said("1970-01-03", "newer")]);
    assert_eq!(shown("kiki").len(), 3, "an agent finds its runs");
}

#[test]
fn says_what_a_run_is_at() {
    words::follow(Some("en"));
    let stage = |more: Value| run_stage(&run("a", 1.0, more), &[], &Seen::new());
    let crew = json!({ "crew": { "cwd": "/w", "permissionMode": "auto", "language": "en", "lead": { "name": "Bob" }, "members": [{ "id": "dev", "name": "Dev", "wait": { "kind": "you", "label": "Ship it?" } }], "agents": {} } });
    assert_eq!(stage(with(members(["ready", "waiting"]), crew)), "Dev: Ship it?");
    assert_eq!(stage(json!({ "error": "No folder" })), "No folder");
    assert_eq!(stage(with(members(["done", "waiting"]), json!({ "ended": true }))), (words::t().teams.pipes.progress)(1.0, 2.0), "never said to be over when it is not");
}
