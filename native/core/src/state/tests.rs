//! Several sessions shown at once: each has its own log, rows and text being written.

use serde_json::{Value, json};

use super::{Change, Effects, State, desk, thread};
use crate::protocol::parse;

fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str) -> Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait" })
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn log(state: &mut State, id: &str, text: &str) -> Effects {
    hear(state, json!({ "t": "log", "sessionId": id, "events": [{ "seq": 1, "ev": say(text) }] }))
}

fn ask(id: &str, after: u64) -> Value {
    json!({ "t": "log", "sessionId": id, "after": after })
}

/// Sessions "a", "b" and "c", with "a" and "b" shown side by side and their logs received.
fn two() -> State {
    let mut state = State::default();
    hear(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b"), session("c")] }));
    assert_eq!(state.show_beside("b").send, [ask("b", 0)]);
    log(&mut state, "a", "of a");
    log(&mut state, "b", "of b");
    state
}

#[test]
fn two_sessions_side_by_side_each_keep_their_own() {
    let mut state = two();
    // the newest opens first, as in the page
    assert_eq!(state.desk.shown(), ["b", "a"]);
    assert_eq!(state.opened(), Some("b"));
    assert_eq!((state.said("a"), state.said("b")), (vec!["of a"], vec!["of b"]));
    let effects = hear(&mut state, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": "going on" }));
    assert_eq!(effects.changes, [Change::Store(super::store::Change::Writing("a".into()))]);
    assert_eq!((state.writing("a"), state.writing("b")), (Some("going on"), None));
    let effects = hear(&mut state, json!({ "t": "ev", "sessionId": "b", "seq": 2, "ev": say("more") }));
    assert!(effects.changes.contains(&Change::Thread(thread::Change::Rows("b".into(), 1))), "{effects:?}");
    assert_eq!((state.rows("a").len(), state.rows("b").len()), (1, 2));
}

#[test]
fn a_session_shown_again_beside_is_only_focused() {
    let mut state = two();
    let effects = state.show_beside("a");
    assert_eq!((state.desk.shown(), state.opened()), (&["b".to_owned(), "a".to_owned()][..], Some("a")));
    assert_eq!(effects, Effects { changes: vec![Change::Desk(desk::Change::Shown), Change::Desk(desk::Change::Keep("layout".into()))], send: vec![] });
    assert_eq!(state.show("b").send, Vec::<Value>::new(), "it was there: nothing is asked again");
    assert_eq!(state.opened(), Some("b"));
}

#[test]
fn a_session_no_longer_shown_keeps_its_log_for_a_while() {
    let mut state = two();
    state.close("b");
    assert_eq!((state.opened(), state.rows("b").len(), state.rows("a").len()), (Some("a"), 1, 1));
    // it is still held: going back to it asks for nothing
    assert_eq!(state.show_beside("b").send, Vec::<Value>::new());
    // beside them while there is room
    assert_eq!(state.show("c").send, [ask("c", 0)]);
    assert_eq!(state.desk.shown(), ["c", "b", "a"]);
    assert_eq!(state.rows("b").len(), 1);
}

#[test]
fn a_server_that_comes_back_is_asked_for_every_log_shown() {
    let mut state = two();
    state.lost();
    let effects = hear(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    assert_eq!(effects.send.len(), 2);
    assert!(effects.send.contains(&ask("a", 1)) && effects.send.contains(&ask("b", 1)), "{:?}", effects.send);
}

#[test]
fn a_session_removed_leaves_the_other_on_screen_with_the_keyboard() {
    let mut state = two();
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "b" }));
    assert_eq!((state.desk.shown(), state.opened()), (&["a".to_owned()][..], Some("a")));
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!((state.desk.shown().len(), state.opened()), (0, None));
}

#[test]
fn closing_what_is_not_shown_changes_nothing() {
    let mut state = two();
    assert_eq!(state.close("c"), Effects::default());
    assert_eq!(state.close("nobody"), Effects::default());
}
