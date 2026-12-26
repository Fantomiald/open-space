use serde_json::{Value, json};

use super::{read, team, with};
use crate::protocol::{Message, Session, TeamInput};
use crate::state::Effects;
use crate::state::store::{Connection, Store};
use crate::state::teams::writer::*;
use crate::state::teams::{Change, NoticeKind, Teams};

/// A store and the piece, as the window holds them: each message told to both, what the last one did kept.
struct Window {
    store: Store,
    teams: Teams,
}

impl Window {
    fn hear(&mut self, message: Value) -> Effects {
        let message: Message = read(message);
        let mut effects = Effects::default();
        self.store.hear(&message, &mut effects);
        let mut effects = Effects::default();
        self.teams.hear(&message, &mut effects);
        effects
    }

    fn pipelines(&mut self, list: &[(&str, &str, &str)]) -> Effects {
        let teams: Vec<Value> =
            list.iter().map(|(id, name, note)| with(serde_json::to_value(team(vec![])).expect("written"), json!({ "id": id, "name": name, "note": note }))).collect();
        self.hear(json!({ "t": "teams", "state": { "teams": teams, "runs": [] } }))
    }

    fn says(&mut self, id: &str, state: &str, more: Value) -> Effects {
        let session = with(json!({ "id": id, "state": state, "hidden": true }), more);
        self.hear(json!({ "t": "session", "session": session }))
    }

    /// The pipeline `p1` known, then a change of `team_id` asked of Claude.
    fn asks(team_id: &str) -> (Self, Effects) {
        let mut window = Self { store: Store::default(), teams: Teams::default() };
        window.hear(json!({ "t": "hello", "sessions": [] }));
        assert_eq!(window.store.connection(), Connection::Live);
        window.pipelines(&[("p1", "Release", "")]);
        let mut effects = Effects::default();
        let options = read(json!({ "cwd": "/w", "text": "x" }));
        assert!(window.teams.describe_team(&window.store, team_id, "remove the go", options, &mut effects));
        (window, effects)
    }

    fn step(&self, id: &str) -> Step {
        self.teams.writer(id).expect("writing").step
    }
}

fn notices(effects: &Effects) -> Vec<(NoticeKind, String)> {
    let said = effects.changes.iter().filter_map(|change| match change {
        crate::state::Change::Teams(Change::Notice(kind, text)) => Some((*kind, text.clone())),
        _ => None,
    });
    said.collect()
}

/// opens no session, shows the change, then says it once the turn ends
#[test]
fn a_change_is_said_once_the_turn_ends() {
    let (mut window, asked) = Window::asks("p1");
    assert_eq!(asked.send, [json!({ "t": "create", "options": { "cwd": "/w", "text": "x", "background": "pipeline" } })]);
    let mut again = Effects::default();
    assert!(!window.teams.describe_team(&window.store, "p1", "again", read(json!({ "cwd": "/w" })), &mut again));
    assert!(again.send.is_empty());
    window.says("w1", "starting", json!({}));
    window.says("w1", "work", json!({}));
    window.pipelines(&[("p1", "Release", "changed")]);
    assert_eq!(window.teams.revision("p1"), 1);
    let ended = window.says("w1", "wait", json!({ "turns": 1 }));
    assert_eq!(window.step("p1"), Step::Done);
    let said = notices(&ended);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, NoticeKind::Success);
    assert!(said[0].1.contains("Release"));
}

/// names the pipeline it created
#[test]
fn a_new_pipeline_is_named() {
    let (mut window, _) = Window::asks("");
    window.says("w1", "work", json!({}));
    window.pipelines(&[("p1", "Release", ""), ("p2", "Night", "")]);
    assert!(notices(&window.says("w1", "wait", json!({ "turns": 1 })))[0].1.contains("Night"));
}

/// does not claim a change when Claude only answered, nor when its turn failed
#[test]
fn an_answer_alone_is_no_change() {
    let (mut window, _) = Window::asks("p1");
    window.says("w1", "work", json!({}));
    window.says("w1", "wait", json!({ "turns": 1 }));
    assert_eq!(window.step("p1"), Step::Unchanged);
    let (mut window, _) = Window::asks("p1");
    window.says("w2", "work", json!({}));
    window.says("w2", "wait", json!({ "turns": 1, "turnFailed": true }));
    assert_eq!(window.step("p1"), Step::Failed);
}

/// keeps writing while it asks something, and another new session is not taken for it
#[test]
fn a_question_keeps_it_writing() {
    let (mut window, _) = Window::asks("p1");
    window.says("other", "work", json!({ "hidden": false }));
    assert_eq!(window.teams.writer("p1").expect("writing").session_id, None);
    window.says("w1", "work", json!({}));
    window.says("w1", "perm", json!({}));
    assert_eq!(window.step("p1"), Step::Writing);
}

/// gives up when the session could not start
#[test]
fn an_error_before_the_session_gives_up() {
    let (mut window, _) = Window::asks("p1");
    window.hear(json!({ "t": "toast", "kind": "error", "text": "no" }));
    assert!(window.teams.writer("p1").is_none());
}

/// tells the page’s own saves, late ones included, from the changes of others
#[test]
fn own_saves_are_told_from_the_others() {
    let [a, b, c, other] = ["a", "b", "c", "other"].map(|note| TeamInput { note: note.into(), ..team(vec![]) });
    let mut sent = Sent::default();
    sent.sending("p1", &a, &b);
    sent.sending("p1", &a, &c);
    let mut changed = |before: &TeamInput, after: &TeamInput| sent.changed_elsewhere([("p1", before)], [("p1", after)]);
    assert!(changed(&a, &b).is_empty());
    assert!(changed(&b, &c).is_empty());
    assert_eq!(changed(&c, &other), ["p1"]);
    assert!(changed(&other, &other).is_empty());
}

/// does not end a writer before its first turn
#[test]
fn a_writer_does_not_end_before_its_first_turn() {
    let session = |state: &str| -> Session { read(json!({ "id": "w", "state": state })) };
    assert_eq!(writer_end(busy(&session("starting")), &session("wait")), None);
}

#[test]
fn what_ended_while_the_server_was_away_is_told_on_its_return() {
    let (mut window, _) = Window::asks("p1");
    window.says("w1", "work", json!({}));
    window.hear(json!({ "t": "hello", "sessions": [{ "id": "w1", "state": "wait", "turns": 1, "hidden": true }] }));
    assert_eq!(window.step("p1"), Step::Unchanged);
}

#[test]
fn a_request_the_server_never_started_does_not_write_for_ever() {
    let (mut window, _) = Window::asks("p1");
    window.hear(json!({ "t": "hello", "sessions": [] }));
    assert!(window.teams.writer("p1").is_none());
}

#[test]
fn a_session_removed_takes_its_writer_with_it() {
    let (mut window, _) = Window::asks("p1");
    window.says("w1", "work", json!({}));
    window.hear(json!({ "t": "forgotten", "sessionId": "w1" }));
    assert!(window.teams.writer("p1").is_none());
}
