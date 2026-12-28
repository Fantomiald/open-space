//! What the piece keeps of the server's messages, and what a click sends.

use serde_json::{Value, json};

use super::{read, team, with};
use crate::protocol::{ClientMessage, Message, TeamInput, TriggerInput};
use crate::rules::teams::TeamError;
use crate::rules::triggers::{TriggerError, default_trigger};
use crate::state::teams::{Change, NotSaved, NoticeKind, Teams};
use crate::state::{Effects, State};

fn said(state: &mut State, message: Value) -> Effects {
    state.hear(&read::<Message>(message))
}

fn live() -> State {
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    state
}

fn pipeline(note: &str) -> Value {
    with(serde_json::to_value(TeamInput { note: note.into(), ..team(vec![super::member("m1", &[])]) }).expect("written"), json!({ "id": "p1" }))
}

fn teams(state: &mut State, list: Value, runs: Value) -> Effects {
    said(state, json!({ "t": "teams", "state": { "teams": list, "runs": runs } }))
}

fn input(state: &State) -> TeamInput {
    state.teams.pipelines().teams[0].input.clone()
}

fn save(state: &mut State, id: Option<&str>, read_at: u32, input: &TeamInput) -> (Result<(), NotSaved>, Effects) {
    let mut effects = Effects::default();
    let saved = state.teams.save_team(&state.store, id, read_at, input, &mut effects);
    (saved, effects)
}

fn changed(effects: &Effects, change: Change) -> bool {
    effects.changes.contains(&change.into())
}

#[test]
fn a_pipeline_saved_elsewhere_while_edited_here_is_told_and_not_overwritten() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let read_at = state.teams.revision("p1");
    let mut draft = input(&state);
    draft.note = "mine".into();
    let told = teams(&mut state, json!([pipeline("theirs")]), json!([]));
    assert!(changed(&told, Change::Rewritten("p1".into())));
    let (saved, effects) = save(&mut state, Some("p1"), read_at, &draft);
    assert_eq!(saved, Err(NotSaved::Elsewhere));
    assert!(effects.send.is_empty());
    // read again, the draft saves
    let read_at = state.teams.revision("p1");
    assert_eq!(save(&mut state, Some("p1"), read_at, &draft).0, Ok(()));
}

#[test]
fn a_pipeline_removed_elsewhere_is_not_saved_again() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let draft = input(&state);
    teams(&mut state, json!([]), json!([]));
    assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Err(NotSaved::Elsewhere));
}

#[test]
fn own_saves_one_after_the_other_change_no_revision() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let mut draft = input(&state);
    for note in ["a", "b", ""] {
        draft.note = note.into();
        assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Ok(()), "{note}");
    }
    for note in ["a", "b", ""] {
        teams(&mut state, json!([pipeline(note)]), json!([]));
    }
    assert_eq!(state.teams.revision("p1"), 0);
}

#[test]
fn a_save_on_the_default_account_says_it_and_its_echo_is_its_own() {
    let mut state = live();
    teams(&mut state, json!([with(pipeline(""), json!({ "account": "work" }))]), json!([]));
    let mut draft = input(&state);
    draft.account = None;
    let (saved, effects) = save(&mut state, Some("p1"), 0, &draft);
    assert_eq!(saved, Ok(()));
    assert_eq!(effects.send[0]["team"]["account"], "", "nothing said would keep the old one");
    // the server holds no account for the default one
    teams(&mut state, json!([pipeline("")]), json!([]));
    assert_eq!(state.teams.revision("p1"), 0);
}

#[test]
fn a_save_is_checked_as_the_server_checks_it() {
    let mut state = live();
    let (saved, effects) = save(&mut state, None, 0, &TeamInput { name: String::new(), ..team(vec![]) });
    assert_eq!(saved, Err(NotSaved::Pipeline(TeamError::Name)));
    assert!(effects.send.is_empty());
    let (saved, effects) = save(&mut state, None, 0, &TeamInput { name: "  Padded  ".into(), ..team(vec![]) });
    assert_eq!(saved, Ok(()));
    assert_eq!(effects.send[0]["t"], "saveTeam");
    assert_eq!(effects.send[0]["team"]["name"], "Padded");
    assert_eq!(effects.send[0].get("id"), None);
}

#[test]
fn nothing_is_taken_for_sent_while_the_server_is_away() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    state.lost();
    let draft = input(&state);
    assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Err(NotSaved::NoServer));
    let mut effects = Effects::default();
    assert!(!state.teams.launch_team(&state.store, "p1", "task", None, &mut effects));
    assert!(!state.teams.tell(&state.store, ClientMessage::DeleteTeam { id: "p1".into() }, &mut effects));
    assert!(effects.send.is_empty());
}

fn run(session: &str) -> Value {
    json!({ "id": "run1", "teamId": "p1", "teamName": "T", "members": [], "leadSessionId": session })
}

fn launch(state: &mut State) -> Effects {
    let mut effects = Effects::default();
    assert!(state.teams.launch_team(&state.store, "p1", "ship it", Some(""), &mut effects));
    effects
}

#[test]
fn a_launch_shows_its_lead_once_the_run_is_there() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    assert_eq!(launch(&mut state).send, [json!({ "t": "launchTeam", "id": "p1", "task": "ship it", "account": "" })]);
    let told = teams(&mut state, json!([pipeline("")]), json!([run("lead1")]));
    assert!(changed(&told, Change::Launched("lead1".into())));
    let again = teams(&mut state, json!([pipeline("")]), json!([run("lead1")]));
    assert!(!changed(&again, Change::Launched("lead1".into())));
}

#[test]
fn a_launch_refused_says_why() {
    let mut state = live();
    launch(&mut state);
    let told = said(&mut state, json!({ "t": "teamError", "error": "folder" }));
    assert!(changed(&told, Change::LaunchRefused("p1".into())));
    assert_eq!(state.teams.team_error(), Some("folder"));
}

#[test]
fn a_launch_lost_with_the_connection_takes_the_window_nowhere_later() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    launch(&mut state);
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    let told = teams(&mut state, json!([pipeline("")]), json!([run("lead1")]));
    assert!(!changed(&told, Change::Launched("lead1".into())));
}

#[test]
fn a_go_is_sent_with_its_words_trimmed_and_go_only_to_say_no() {
    let mut state = live();
    let mut effects = Effects::default();
    assert!(state.teams.approve_member(&state.store, "r", "m1", "  go on  ", true, &mut effects));
    assert!(state.teams.approve_member(&state.store, "r", "m1", "  ", false, &mut effects));
    assert_eq!(
        effects.send,
        [json!({ "t": "approveTeamMember", "runId": "r", "memberId": "m1", "words": "go on" }), json!({ "t": "approveTeamMember", "runId": "r", "memberId": "m1", "go": false }),]
    );
}

fn trigger(prompt: &str) -> Value {
    let input = TriggerInput { name: "Recap".into(), cwd: "/p".into(), prompt: prompt.into(), ..default_trigger() };
    with(serde_json::to_value(input).expect("written"), json!({ "id": "t1", "token": "k", "createdAt": 1 }))
}

fn triggers(state: &mut State, list: Value) -> Effects {
    said(state, json!({ "t": "triggers", "state": { "triggers": list, "runs": [] } }))
}

fn save_trigger(state: &mut State, read_at: u32, input: &TriggerInput) -> (Result<(), NotSaved>, Effects) {
    let mut effects = Effects::default();
    let saved = state.teams.save_trigger(&state.store, Some("t1"), read_at, input, &mut effects);
    (saved, effects)
}

#[test]
fn a_trigger_saved_elsewhere_is_told_and_not_overwritten() {
    let mut state = live();
    triggers(&mut state, json!([trigger("Sum up.")]));
    let mut draft = state.teams.automations().triggers[0].input.clone();
    draft.prompt = "Mine.".into();
    let told = triggers(&mut state, json!([trigger("Theirs.")]));
    assert!(changed(&told, Change::TriggerRewritten("t1".into())));
    let (saved, effects) = save_trigger(&mut state, 0, &draft);
    assert_eq!(saved, Err(NotSaved::Elsewhere));
    assert!(effects.send.is_empty());
    let read_at = state.teams.trigger_revision("t1");
    let (saved, effects) = save_trigger(&mut state, read_at, &draft);
    assert_eq!(saved, Ok(()));
    assert_eq!(effects.send[0]["t"], "saveTrigger");
    assert_eq!(effects.send[0]["trigger"]["prompt"], "Mine.");
    triggers(&mut state, json!([trigger("Mine.")]));
    assert_eq!(state.teams.trigger_revision("t1"), read_at);
}

#[test]
fn a_trigger_is_checked_before_it_is_sent() {
    let mut state = live();
    triggers(&mut state, json!([trigger("Sum up.")]));
    let draft = TriggerInput { name: String::new(), ..state.teams.automations().triggers[0].input.clone() };
    assert_eq!(save_trigger(&mut state, 0, &draft).0, Err(NotSaved::Trigger(TriggerError::Name)));
    said(&mut state, json!({ "t": "triggerError", "error": "folder" }));
    assert_eq!(state.teams.trigger_error(), Some("folder"));
}

#[test]
fn the_thread_of_an_external_run_follows_once_read() {
    let mut teams = Teams::default();
    let mut effects = Effects::default();
    let event = |seq: u64| json!({ "seq": seq, "at": 0, "ev": { "k": "say", "who": "chef", "text": "a" } });
    let mut hear = |teams: &mut Teams, message: Value| teams.hear(&read::<Message>(message), &mut effects);
    hear(&mut teams, json!({ "t": "automatonEvents", "runId": "r", "events": [event(1)] }));
    assert!(teams.run_log("r").is_none(), "not read yet");
    hear(&mut teams, json!({ "t": "automatonLog", "runId": "r", "events": [event(1)] }));
    hear(&mut teams, json!({ "t": "automatonEvents", "runId": "r", "events": [event(1), event(2)] }));
    assert_eq!(teams.run_log("r").expect("read").events.iter().map(|each| each.seq).collect::<Vec<_>>(), [1, 2]);
    hear(&mut teams, json!({ "t": "automata", "state": { "folder": "ok", "running": [{ "id": "r" }] } }));
    assert_eq!(teams.automata().running.len(), 1);
    hear(&mut teams, json!({ "t": "agents", "agents": [{ "id": "developer", "name": "Dev" }] }));
    assert_eq!(teams.agents()[0].agent.name, "Dev");
    hear(&mut teams, json!({ "t": "agentRoles", "cwd": "/w", "roles": [{ "name": "qa" }] }));
    assert_eq!(teams.roles_in("/w").len(), 1);
    assert!(teams.roles_in("/other").is_empty());
}

#[test]
fn a_save_lost_in_a_cut_is_said_on_the_way_back() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let mut draft = input(&state);
    draft.note = "mine".into();
    assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Ok(()));
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    let told = teams(&mut state, json!([pipeline("")]), json!([]));
    assert!(changed(&told, Change::Rewritten("p1".into())));
    assert!(told.changes.iter().any(|change| matches!(change, crate::state::Change::Teams(Change::Notice(NoticeKind::Error, text)) if text.starts_with("T: "))));
    // said once
    assert!(!changed(&teams(&mut state, json!([pipeline("")]), json!([])), Change::Rewritten("p1".into())));
}

#[test]
fn a_save_that_arrived_before_a_cut_says_nothing_on_the_way_back() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let mut draft = input(&state);
    draft.note = "mine".into();
    assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Ok(()));
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    let told = teams(&mut state, json!([pipeline("mine")]), json!([]));
    assert!(!changed(&told, Change::Rewritten("p1".into())));
    assert_eq!(state.teams.revision("p1"), 0);
}

#[test]
fn a_trigger_save_lost_in_a_cut_is_said_on_the_way_back() {
    let mut state = live();
    triggers(&mut state, json!([trigger("Sum up.")]));
    let mut draft = state.teams.automations().triggers[0].input.clone();
    draft.prompt = "Mine.".into();
    assert_eq!(save_trigger(&mut state, 0, &draft).0, Ok(()));
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    let told = triggers(&mut state, json!([trigger("Sum up.")]));
    assert!(changed(&told, Change::TriggerRewritten("t1".into())));
    assert!(told.changes.iter().any(|change| matches!(change, crate::state::Change::Teams(Change::Notice(NoticeKind::Error, text)) if text.starts_with("Recap: "))));
}

/// My save and another's cross: the draft read again from theirs must be read again when mine lands on top.
#[test]
fn a_save_that_lands_after_anothers_is_told_too() {
    let mut state = live();
    teams(&mut state, json!([pipeline("")]), json!([]));
    let mut draft = input(&state);
    draft.note = "mine".into();
    assert_eq!(save(&mut state, Some("p1"), 0, &draft).0, Ok(()));
    assert!(changed(&teams(&mut state, json!([pipeline("theirs")]), json!([])), Change::Rewritten("p1".into())));
    assert!(changed(&teams(&mut state, json!([pipeline("mine")]), json!([])), Change::Rewritten("p1".into())));
    // nothing is left to be told as lost after a cut
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    assert!(!changed(&teams(&mut state, json!([pipeline("mine")]), json!([])), Change::Rewritten("p1".into())));
}
