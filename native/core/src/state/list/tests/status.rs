//! src/state/status.test.ts, and what a pipeline run says of itself in "your turn".

use std::collections::HashSet;

use serde_json::{Value, json};

use super::{ids, read, session};
use crate::protocol::{Session, TeamRun};
use crate::state::list::labels::status_label;
use crate::state::list::queue::{AttentionKind, Seen};
use crate::state::list::status::*;

/// several tabs say together the state of one of them, the most urgent, a question as a question
#[test]
fn several_sessions_say_together_the_most_urgent_state() {
    use Status::*;
    assert_eq!(most_telling([None, Some(Working), Some(Question), Some(Finished)]), Some(Question));
    assert_eq!(most_telling([Some(Question), Some(Permission)]), Some(Permission));
    assert_eq!(most_telling([Some(Compacting), Some(Finished), Some(Error)]), Some(Error));
    assert_eq!(most_telling([None, Some(Compacting)]), Some(Compacting));
    assert_eq!(most_telling([None, Some(Paused)]), None);
    let words = &crate::words::t().session.states;
    let said = [Permission, Question, Error, Finished, Working, Compacting, Paused].map(status_label);
    let attention = &words.attention;
    assert_eq!(said, [attention.permission, attention.question, attention.error, attention.finished, words.work, words.compacting.manual, words.paused]);
}

/// leaves out the sessions of a closed pipeline run and the hidden ones, as the list itself
#[test]
fn the_resting_section_leaves_out_closed_runs_and_hidden_sessions() {
    let resting = |id: &str, state: &str, more: Value| {
        let mut resting = json!({ "resting": true });
        for (key, value) in more.as_object().unwrap() {
            resting[key] = value.clone();
        }
        session(id, state, resting)
    };
    let team = |run: &str, member: &str| json!({ "team": { "runId": run, "teamId": "t", "name": "Team", "member": member } });
    let all = [
        resting("mine", "closed", json!({})),
        resting("old-lead", "closed", team("old", "lead")),
        resting("old-agent", "wait", team("old", "m1")),
        resting("live-agent", "closed", team("live", "m2")),
        resting("hidden", "closed", json!({ "hidden": true })),
        resting("automaton", "closed", json!({ "trigger": { "id": "x", "name": "x" } })),
    ];
    let runs: Vec<TeamRun> = read(json!([{ "id": "old", "ended": true }, { "id": "live" }]));
    assert_eq!(ids(&resting_sessions(&all, &runs, &Seen::new(), &HashSet::new())), ["mine", "live-agent"]);
    assert_eq!(ids(&resting_sessions(&all, &runs, &Seen::new(), &HashSet::from(["old"]))), ["mine", "old-lead", "old-agent", "live-agent"], "a run filed in a section stays");
}

#[test]
fn a_live_run_is_one_line_of_your_turn_and_its_agents_are_not_listed_apart() {
    let member = |id: &str, member: &str, state: &str| session(id, state, json!({ "team": { "runId": "r", "teamId": "t", "name": "Flow", "member": member } }));
    let all: [Session; 3] = [member("lead", "lead", "wait"), member("m1", "m1", "wait"), session("alone", "perm", json!({}))];
    let runs: Vec<TeamRun> = read(json!([{ "id": "r", "leadSessionId": "lead", "members": [{ "memberId": "m1", "sessionId": "m1" }] }]));
    let queue = |reason: RunReason| user_queue(&all, &runs, &Seen::new(), |_| reason).iter().map(|item| (item.session.id.clone(), item.kind)).collect::<Vec<_>>();
    let alone = ("alone".to_owned(), AttentionKind::Permission);
    assert_eq!(queue(RunReason::Working), std::slice::from_ref(&alone));
    assert_eq!(queue(RunReason::Halted), std::slice::from_ref(&alone));
    for (reason, kind) in
        [(RunReason::Go, AttentionKind::Question), (RunReason::Ko, AttentionKind::Error), (RunReason::Failed, AttentionKind::Error), (RunReason::Finished, AttentionKind::Finished)]
    {
        assert_eq!(queue(reason), [alone.clone(), ("lead".to_owned(), kind)]);
    }
}

/// leaves out a closed pipeline run and an agent's finished turn, as the list does
#[test]
fn the_count_of_who_waits_leaves_out_a_closed_run_and_a_finished_agent() {
    let member = |id: &str, run: &str, member: &str| session(id, "wait", json!({ "team": { "runId": run, "teamId": "t", "name": "Flow", "member": member } }));
    let all: [Session; 3] = [session("mine", "wait", json!({})), member("old", "old", "lead"), member("agent", "live", "m1")];
    let runs: Vec<TeamRun> = read(json!([
        { "id": "old", "ended": true, "members": [] },
        { "id": "live", "members": [{ "memberId": "m1", "step": "done", "sessionId": "agent" }, { "memberId": "m2", "step": "waiting" }] }
    ]));
    let waiting = user_queue(&all, &runs, &Seen::new(), |_| RunReason::Working);
    assert_eq!(waiting.iter().map(|item| item.session.id.as_str()).collect::<Vec<_>>(), ["mine"]);
}

/// The pipelines read a session on their own: a mark counts there too.
#[test]
fn a_lead_marked_as_unread_makes_its_run_wait_to_be_read() {
    use crate::state::teams::runs::{RunReason as Reason, run_progress};
    let run: TeamRun = read(json!({ "id": "r", "leadSessionId": "lead", "members": [] }));
    let seen = Seen::from([("lead".to_owned(), 5)]);
    let reason = |more: Value| run_progress(&run, &[session("lead", "wait", more)], &seen).reason;
    assert_ne!(reason(json!({})), Reason::Finished);
    assert_eq!(reason(json!({ "unread": true })), Reason::Finished);
}
