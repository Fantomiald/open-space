use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{Session, TeamPost, TeamRun};
use crate::rules::mentions::Names;
use crate::state::teams::runs::*;
use crate::state::thread::feed::PublishedPage;

fn session(id: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "state": "wait", "turns": 1, "lastSeq": 1, "permissions": [], "subagents": [] }), more))
}

fn run(members: Value) -> TeamRun {
    read(json!({ "id": "run00001", "teamId": "t", "teamName": "T", "at": 1000, "members": members }))
}

fn state(run: &TeamRun) -> RunState {
    run_state(Some(run), &[], &BTreeMap::new())
}

/// a run with an interrupted agent waits for the user
#[test]
fn an_interrupted_agent_waits_for_the_user() {
    assert_eq!(state(&run(json!([{ "memberId": "m1", "step": "interrupted" }]))), RunState::Asking);
}

/// a run stopped on a failed agent is failed, not resting
#[test]
fn a_failed_agent_makes_the_run_failed() {
    assert_eq!(state(&run(json!([{ "memberId": "m1", "step": "failed" }, { "memberId": "m2", "step": "waiting" }]))), RunState::Failed);
}

/// a run with a failed agent and another waiting for a go waits for the user
#[test]
fn a_go_to_give_comes_before_a_failure() {
    assert_eq!(state(&run(json!([{ "memberId": "m1", "step": "failed" }, { "memberId": "m2", "step": "ready" }]))), RunState::Asking);
}

fn ids(sessions: &[&Session]) -> Vec<String> {
    sessions.iter().map(|session| session.id.clone()).collect()
}

fn tagged(id: &str, run: &str, state: &str) -> Session {
    session(id, json!({ "state": state, "team": { "runId": run, "teamId": "t", "name": "Team", "member": "lead" } }))
}

/// the sessions of a closed run leave the list, those of a running one and plain sessions stay
#[test]
fn a_closed_run_takes_its_sessions_off_the_list() {
    let sessions = [tagged("a", "old", "wait"), tagged("b", "live", "wait"), session("c", json!({}))];
    let runs: Vec<TeamRun> = read(json!([{ "id": "old", "ended": true }, { "id": "live" }]));
    assert_eq!(ids(&outside_ended_runs(&sessions, &runs, &HashSet::new())), ["b", "c"]);
    assert_eq!(ids(&outside_ended_runs(&sessions, &runs, &HashSet::from(["old".to_owned()]))), ["a", "b", "c"]);
}

/// a resting session of a run no longer kept leaves the list, a live one stays
#[test]
fn a_session_of_a_forgotten_run_stays_only_while_it_lives() {
    let sessions = [tagged("a", "gone", "closed"), tagged("b", "gone", "work")];
    assert_eq!(ids(&outside_ended_runs(&sessions, &[], &HashSet::new())), ["b"]);
}

/// a session its automaton hides stays out of the list, unless it asks something or failed
#[test]
fn a_hidden_session_shows_only_when_it_needs_the_user() {
    let hidden = |id, state| session(id, json!({ "state": state, "hidden": true }));
    let sessions = [session("shown", json!({})), hidden("quiet", "work"), hidden("resting", "wait"), hidden("asks", "perm"), hidden("failed", "error")];
    assert_eq!(ids(&outside_ended_runs(&sessions, &[], &HashSet::new())), ["shown", "asks", "failed"]);
    assert_eq!(sessions.iter().filter(|session| not_hidden(session)).count(), 3);
}

/// memberSpan times a step of a run from the room: from its start to its end, or since its start while it works
#[test]
fn a_step_is_timed_from_the_room() {
    let mut run = run(json!([
        { "memberId": "a", "step": "done" }, { "memberId": "b", "step": "done", "verdict": "ko" },
        { "memberId": "c", "step": "started" }, { "memberId": "d", "step": "waiting" },
    ]));
    run.feed = Some(read(json!([
        { "id": 1, "at": 61000, "kind": "done", "members": ["a"] }, { "id": 2, "at": 61000, "kind": "unlock", "members": ["b"] },
        { "id": 3, "at": 301000, "kind": "ko", "from": "b", "text": "red" }, { "id": 4, "at": 400000, "kind": "unlock", "members": ["c"] },
    ])));
    let span = |run: &TeamRun, at: usize, session: Option<&Session>| member_span(run, &run.members[at], session);
    assert_eq!(span(&run, 0, None), (Some(1000.0), Some(61000.0)));
    assert_eq!(span(&run, 1, None), (Some(61000.0), Some(301000.0)));
    assert_eq!(span(&run, 2, None), (Some(400000.0), None));
    assert_eq!(span(&run, 3, None), (None, None));
    run.feed = None;
    let spoke = session("s", json!({ "stateSince": 90000 }));
    assert_eq!(span(&run, 0, Some(&spoke)), (Some(1000.0), Some(90000.0)), "one who spoke has no done post: its session says");
}

/// lastSentence keeps the last plain sentence of what an agent said, cut short
#[test]
fn the_last_sentence_an_agent_said() {
    assert_eq!(last_sentence("Tests run. **All green**, merged in `main`.", 140), "All green, merged in main.");
    assert_eq!(last_sentence("", 140), "");
    assert_eq!(last_sentence(&"a".repeat(200), 20).encode_utf16().count(), 20);
}

fn progress_run(members: Value) -> TeamRun {
    let own = |id: &str, after: &[&str], after_ko: &[&str]| json!({ "id": id, "name": id, "after": after, "afterKo": after_ko });
    let mut run = run(members);
    run.lead_session_id = Some("lead".into());
    run.crew = Some(read(json!({ "lead": { "name": "Lead" }, "members": [own("dev", &[], &["review"]), own("review", &["dev"], &[]), own("qa", &["review"], &[])] })));
    run
}

fn reason(run: &TeamRun, sessions: &[Session]) -> RunReason {
    run_progress(run, sessions, &BTreeMap::from([("lead".to_owned(), 1)])).reason
}

fn lead(more: Value) -> Session {
    session("lead", more)
}

/// an agent that finished its turn never makes the run done while the others go on
#[test]
fn one_agent_done_does_not_finish_the_run() {
    let run = progress_run(
        json!([{ "memberId": "dev", "step": "done", "sessionId": "d" }, { "memberId": "review", "step": "started", "sessionId": "r" }, { "memberId": "qa", "step": "waiting" }]),
    );
    assert_eq!(reason(&run, &[lead(json!({})), session("d", json!({})), session("r", json!({ "state": "work" }))]), RunReason::Working);
}

/// a KO is the user's only when no agent takes it back
#[test]
fn a_ko_nobody_takes_back_is_the_users() {
    let ko = json!({ "memberId": "review", "step": "done", "verdict": "ko", "reason": "red", "sessionId": "r" });
    let qa = json!({ "memberId": "qa", "step": "waiting" });
    let taken = progress_run(json!([{ "memberId": "dev", "step": "started", "returnTo": "review", "sentBack": 1, "sessionId": "d" }, ko, qa]));
    assert_eq!(reason(&taken, &[lead(json!({})), session("d", json!({ "state": "work" })), session("r", json!({}))]), RunReason::Working);
    let mut left = progress_run(json!([{ "memberId": "dev", "step": "done", "sessionId": "d" }, ko, qa]));
    let rest = [session("d", json!({})), session("r", json!({}))];
    let with_lead = |state: &str| [&[lead(json!({ "state": state }))][..], &rest].concat();
    assert_eq!(reason(&left, &with_lead("wait")), RunReason::Ko);
    assert_eq!(reason(&left, &with_lead("work")), RunReason::Working, "the lead is deciding");
    left.halted = Some(true);
    assert_eq!(reason(&left, &[lead(json!({}))]), RunReason::Ko);
}

/// an agent quiet without a verdict waits for the user, or for the pull request it watches
#[test]
fn a_quiet_agent_waits_for_an_answer_or_its_pull_request() {
    let run = progress_run(
        json!([{ "memberId": "dev", "step": "started", "nudged": true, "sessionId": "d" }, { "memberId": "review", "step": "waiting" }, { "memberId": "qa", "step": "waiting" }]),
    );
    assert_eq!(reason(&run, &[lead(json!({})), session("d", json!({}))]), RunReason::Answer);
    let watching = session("d", json!({ "pullRequests": [{ "watched": true, "state": "open" }] }));
    assert_eq!(reason(&run, &[lead(json!({})), watching]), RunReason::Waiting);
}

/// a run is finished once every agent is, until the lead's last words are read
#[test]
fn a_run_is_finished_until_its_lead_is_read() {
    let run = progress_run(json!([{ "memberId": "dev", "step": "done" }, { "memberId": "review", "step": "done" }, { "memberId": "qa", "step": "done" }]));
    assert_eq!(reason(&run, &[lead(json!({ "lastSeq": 2 }))]), RunReason::Finished);
    assert_eq!(reason(&run, &[lead(json!({}))]), RunReason::Resting);
}

/// the agents a KO sent back are read from the posts after it, up to its next KO
#[test]
fn the_agents_a_ko_sent_back() {
    let posts: Vec<TeamPost> = read(json!([
        { "id": 1, "at": 1, "kind": "ko", "from": "review", "text": "red" }, { "id": 2, "at": 2, "kind": "sentBack", "from": "review", "members": ["dev"] },
        { "id": 3, "at": 3, "kind": "ko", "from": "review", "text": "still red" }, { "id": 4, "at": 4, "kind": "sentBack", "members": ["dev"] },
    ]));
    assert_eq!(ko_taken_by(&posts, 0), ["dev"]);
    assert!(ko_taken_by(&posts, 2).is_empty());
    assert!(ko_taken_by(&posts, 1).is_empty());
}

fn script_run(step: &str, more: Value) -> TeamRun {
    let first = with(json!({ "memberId": "m1", "step": step, "script": { "code": null, "ms": 0, "output": "" } }), more);
    run(json!([first, { "memberId": "m2", "step": "waiting" }]))
}

/// a run whose only live step is a script is working, not resting
#[test]
fn a_script_at_work_is_the_run_at_work() {
    let run = script_run("started", json!({}));
    assert_eq!(run_progress(&run, &[], &BTreeMap::new()), RunProgress { reason: RunReason::Working, members: vec![] });
    assert_eq!(state(&run), RunState::Working);
    assert!(script_runs(&run.members[0]));
    assert!(!script_runs(&read(json!({ "memberId": "m2", "step": "started", "sessionId": "s" }))), "an agent is read from its session");
    assert!(!script_runs(&script_run("done", json!({})).members[0]));
}

/// a script step is timed by its own run: since it started, then for as long as it took
#[test]
fn a_script_is_timed_by_its_own_run() {
    let running = script_run("started", json!({ "startedAt": 5000 }));
    assert_eq!(member_span(&running, &running.members[0], None), (Some(5000.0), None));
    let done = script_run("done", json!({ "startedAt": 5000, "verdict": "ok", "script": { "code": 0, "ms": 2000, "output": "" } }));
    assert_eq!(member_span(&done, &done.members[0], None), (Some(5000.0), Some(7000.0)));
}

/// a script step shows how its last run ended, never the empty one of a run that goes on or was cut
#[test]
fn a_script_shows_how_its_last_run_ended() {
    let ended = json!({ "code": 1, "ms": 40, "output": "red" });
    let outcome = |run: &TeamRun| script_end(run.members.first()).map(|end| (end.code, end.output.clone()));
    let red = Some((Some(1), "red".to_owned()));
    assert_eq!(outcome(&script_run("done", json!({ "verdict": "ko", "script": ended }))), red);
    assert_eq!(outcome(&script_run("waiting", json!({ "script": ended }))), red, "waiting to run again");
    for step in ["started", "interrupted", "failed", "waiting"] {
        assert_eq!(outcome(&script_run(step, json!({}))), None, "{step}");
    }
    assert!(script_end(Some(&read(json!({ "memberId": "m2", "step": "done" })))).is_none());
    assert!(script_end(None).is_none());
}

/// only the post of a script step's last run carries how it ended: older ones are their words alone
#[test]
fn only_the_last_post_of_a_script_carries_its_outcome() {
    let mut run = script_run("done", json!({ "script": { "code": 0, "ms": 40, "output": "all green\n" } }));
    run.feed = Some(read(json!([
        { "id": 1, "at": 1, "kind": "say", "from": "m1", "text": "all green" },
        { "id": 2, "at": 2, "kind": "say", "from": "m2", "text": "all green" },
        { "id": 3, "at": 3, "kind": "say", "from": "m1", "text": "all green" },
    ])));
    let feed = run.feed.clone().expect("said");
    assert!(post_outcome(&run, &feed[0]).is_none(), "an earlier run of the same script");
    assert!(post_outcome(&run, &feed[1]).is_none(), "not a script step");
    assert_eq!(post_outcome(&run, &feed[2]).map(|outcome| outcome.ms), Some(40.0));
    run.members = script_run("done", json!({ "script": { "code": 0, "ms": 9, "output": "" } })).members;
    assert!(post_outcome(&run, &feed[2]).is_none(), "the last run wrote nothing: this post is the one before");
}

#[test]
fn a_pipeline_counts_its_live_runs_and_finds_one() {
    let mut runs: Vec<TeamRun> = read(json!([
        { "id": "r1", "teamId": "t", "members": [{ "memberId": "m1", "step": "failed" }] },
        { "id": "r2", "teamId": "t", "members": [{ "memberId": "m1", "step": "ready" }] },
        { "id": "r3", "teamId": "t", "ended": true },
        { "id": "r4", "teamId": "other" },
    ]));
    assert_eq!(live_counts("t", &runs, &[], &BTreeMap::new()), LiveCounts { live: 2, asking: 1, failed: 1 });
    assert_eq!(live_run_of("t", &runs).map(|run| run.id.as_str()), Some("r1"));
    assert_eq!(failed_member(&runs[0]).map(|member| member.member_id.as_str()), Some("m1"));
    assert_eq!(team_run_of(&tagged("a", "r2", "wait"), &runs).map(|run| run.id.as_str()), Some("r2"));
    runs[0].lead_session_id = Some("a".into());
    assert_eq!(ids(&run_sessions(&runs[0], &[session("a", json!({})), session("b", json!({}))])), ["a"]);
}

#[test]
fn a_permission_or_a_question_of_any_agent_waits_for_the_user() {
    let run = progress_run(json!([{ "memberId": "dev", "step": "started", "sessionId": "d" }]));
    let asks = session("d", json!({ "state": "perm", "permissions": [{ "requestId": "1", "questions": [] }] }));
    let progress = run_progress(&run, &[lead(json!({})), asks], &BTreeMap::new());
    assert_eq!((progress.reason, progress.members), (RunReason::Question, vec!["dev".to_owned()]));
    let asks = lead(json!({ "state": "perm" }));
    let progress = run_progress(&run, &[asks], &BTreeMap::new());
    assert_eq!((progress.reason, progress.members), (RunReason::Permission, vec!["lead".to_owned()]));
}

/// addressedParts sets apart each paragraph that opens on a name
#[test]
fn each_paragraph_that_opens_on_a_name_is_set_apart() {
    let names = Names::new(&["Julien", "Review", "QA"].map(str::to_owned));
    let parts = |text: &str| addressed_parts(text, &names);
    assert_eq!(
        parts("Fini.\n\nTests ok.\n\n@Julien un choix.\n\nSa suite.\n\n@Review relis. @QA teste."),
        ["Fini.\n\nTests ok.", "@Julien un choix.\n\nSa suite.", "@Review relis. @QA teste."]
    );
    assert_eq!(parts("@Review relis."), ["@Review relis."]);
    assert_eq!(parts("Voir @QA.\n\n@inconnu rien.\n@QA même paragraphe."), ["Voir @QA.\n\n@inconnu rien.\n@QA même paragraphe."]);
    assert_eq!(parts("```\na\n\n@QA code\n```\n\n@QA vrai"), ["```\na\n\n@QA code\n```", "@QA vrai"]);
}

/// handedIn gives an agent's last words whole, not the file or the page it sent after
#[test]
fn what_an_agent_handed_in_is_its_last_words_whole() {
    let report = format!("{}end", "line\n".repeat(300));
    let run: TeamRun = read(json!({ "id": "r", "teamId": "t", "teamName": "T", "at": 1, "members": [], "feed": [
        { "id": 1, "at": 1, "kind": "say", "from": "a", "text": "first" },
        { "id": 2, "at": 2, "kind": "say", "from": "a", "text": report },
        { "id": 3, "at": 3, "kind": "message", "from": "a", "text": "the shot", "files": [{ "title": "a.png", "stored": null, "image": true, "size": 1 }] },
        { "id": 4, "at": 4, "kind": "say", "from": "b", "text": "other" },
    ] }));
    assert_eq!(handed_in(&run, "a"), Some(&*report));
    assert_eq!(handed_in(&run, "c"), None);
}

/// roomPages lists the pages the agents published, the latest first, with Snowkite's copy
#[test]
fn the_pages_of_a_room_are_listed_the_latest_first() {
    let page = |id: u64, name: &str| json!({ "id": id, "at": id, "kind": "message", "from": "a", "page": { "title": name, "url": format!("https://claude.ai/artifact/{name}"), "stored": format!("{name}.html"), "bundle": null } });
    let posts: Vec<TeamPost> = read(json!([page(1, "one"), { "id": 2, "at": 2, "kind": "say", "from": "a", "text": "x" }, page(3, "two")]));
    let listed = |name: &str| PublishedPage { url: format!("https://claude.ai/artifact/{name}"), title: name.to_owned(), copy: Some(format!("/attachments/{name}.html")) };
    assert_eq!(room_pages(&posts), [listed("two"), listed("one")]);
}
