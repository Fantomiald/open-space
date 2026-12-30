use serde_json::{Value, json};

use super::{Attached, Change, OwnMessage};
use crate::protocol::parse;
use crate::state::{Effects, State};

fn said(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "state": "wait", "resumable": true });
    session.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    session
}

fn rewound(id: &str, cut: u64) -> Value {
    json!({ "t": "session", "session": session(id, json!({ "rewound": { "cut": cut } })) })
}

const THERE: &str = "abcd1234_x";

fn open() -> State {
    let mut state = State::default();
    let team = json!({ "team": { "runId": "r", "member": "dev" } });
    let sessions = [
        session("a", json!({})),
        session("b", json!({})),
        session("teamed", team),
        session("codex", json!({ "provider": "codex" })),
        session("new", json!({ "resumable": false })),
    ];
    said(
        &mut state,
        json!({ "t": "hello", "sessions": sessions, "machines": [{ "id": "abcd1234", "name": "Studio", "state": "online", "sessions": [session(THERE, json!({ "machine": "abcd1234" }))] }] }),
    );
    let theirs = [session(THERE, json!({ "machine": "abcd1234" }))];
    said(&mut state, json!({ "t": "machine", "id": "abcd1234", "sessions": theirs, "hello": {} }));
    state.show("a");
    state
}

fn message(text: &str) -> OwnMessage {
    OwnMessage { text: text.into(), attached: vec![Attached::Picture("p.png".into()), Attached::File { id: "0123456789abcdef/a b.csv".into(), name: "a b.csv".into() }] }
}

fn draft<'a>(state: &'a State, id: &str) -> &'a str {
    state.store.drafts().read(id)
}

fn field(id: &str) -> crate::state::Change {
    Change::Field(id.into()).into()
}

#[test]
fn a_message_gone_back_before_comes_back_in_the_field_once_the_session_did() {
    let mut state = open();
    let (sent, effects) = state.go_back("a", 4, true, Some(message("ask again")));
    assert!(sent);
    assert_eq!(effects.send, [json!({ "t": "rewind", "sessionId": "a", "before": 4, "files": true })]);
    // it works at it: nothing yet
    said(&mut state, json!({ "t": "session", "session": session("a", json!({})) }));
    assert_eq!(draft(&state, "a"), "");
    let effects = said(&mut state, rewound("a", 9));
    assert!(effects.changes.contains(&field("a")), "{:?}", effects.changes);
    assert_eq!(draft(&state, "a"), "ask again");
    assert_eq!(state.rewind.take_files("a"), message("").attached);
    assert!(state.rewind.take_files("a").is_empty(), "attached once");
    // told once
    assert!(!said(&mut state, rewound("a", 9)).changes.contains(&field("a")));
}

#[test]
fn what_was_being_typed_stays_over_what_comes_back_and_the_undo_leaves_both() {
    let mut state = open();
    state.write_draft("a", "half typed ");
    state.go_back("a", 4, false, Some(message("ask again")));
    said(&mut state, rewound("a", 9));
    assert_eq!(draft(&state, "a"), "half typed\n\nask again");
    let (sent, effects) = state.undo_back("a");
    assert!(sent);
    assert_eq!(effects.send, [json!({ "t": "undoRewind", "sessionId": "a" })]);
    assert_eq!(draft(&state, "a"), "half typed\n\nask again");
}

#[test]
fn the_undo_takes_what_came_back_out_of_the_field_unless_it_was_changed_since() {
    let mut state = open();
    state.go_back("a", 4, false, Some(message("ask again")));
    said(&mut state, rewound("a", 9));
    let (_, effects) = state.undo_back("a");
    assert_eq!(draft(&state, "a"), "");
    assert!(effects.changes.contains(&field("a")));

    state.go_back("a", 4, false, Some(message("ask again")));
    said(&mut state, rewound("a", 12));
    state.write_draft("a", "ask again, better");
    let (_, effects) = state.undo_back("a");
    assert_eq!(draft(&state, "a"), "ask again, better");
    assert!(!effects.changes.contains(&field("a")));
    // that of another session is left alone
    state.write_draft("b", "ask again");
    state.undo_back("b");
    assert_eq!(draft(&state, "b"), "ask again");
}

#[test]
fn a_second_rewind_waits_for_its_own_cut() {
    let mut state = open();
    said(&mut state, rewound("a", 9));
    state.go_back("a", 2, false, Some(message("the first one")));
    // still the one before
    said(&mut state, rewound("a", 9));
    assert_eq!(draft(&state, "a"), "");
    said(&mut state, rewound("a", 11));
    assert_eq!(draft(&state, "a"), "the first one");
}

#[test]
fn a_rewind_refused_or_from_after_an_answer_puts_nothing_in_the_field() {
    let mut state = open();
    state.go_back("a", 4, true, Some(message("ask again")));
    said(&mut state, json!({ "t": "toast", "kind": "error", "text": "it is working" }));
    said(&mut state, rewound("a", 9));
    assert_eq!(draft(&state, "a"), "");
    state.go_back("a", 4, true, None);
    said(&mut state, rewound("a", 10));
    assert_eq!(draft(&state, "a"), "");
}

#[test]
fn a_rewind_that_went_through_while_the_connection_was_lost_gives_the_message_back() {
    let mut state = open();
    state.go_back("a", 4, true, Some(message("ask again")));
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a", json!({ "rewound": { "cut": 9 } }))] }));
    assert_eq!(draft(&state, "a"), "ask again");
}

#[test]
fn nothing_leaves_nor_waits_without_a_server() {
    let mut state = open();
    state.lost();
    assert!(!state.go_back("a", 4, true, Some(message("ask again"))).0);
    said(&mut state, json!({ "t": "hello", "sessions": [session("a", json!({ "rewound": { "cut": 9 } }))] }));
    assert_eq!(draft(&state, "a"), "", "another window went back, not this one");
}

#[test]
fn a_fork_takes_the_message_to_the_field_of_the_new_session() {
    let mut state = open();
    let (sent, effects) = state.fork_before("a", Some(4), Some(message("ask again")));
    assert!(sent);
    assert_eq!(effects.send, [json!({ "t": "fork", "sessionId": "a", "before": 4 })]);
    // the one it goes on from, and one that starts on a machine, are not it
    said(&mut state, rewound("a", 9));
    said(&mut state, json!({ "t": "session", "session": session("abcd1234_y", json!({ "machine": "abcd1234" })) }));
    let effects = said(&mut state, json!({ "t": "session", "session": session("c", json!({ "forkOf": "conv" })) }));
    assert_eq!([draft(&state, "a"), draft(&state, "abcd1234_y"), draft(&state, "c")], ["", "", "ask again"]);
    assert_eq!(state.opened(), Some("c"));
    assert!(effects.changes.contains(&field("c")));
    assert_eq!(state.rewind.take_files("c").len(), 2);
}

#[test]
fn a_fork_lost_with_the_connection_gives_its_message_to_no_other_session() {
    let mut state = open();
    state.fork_before("a", Some(4), Some(message("ask again")));
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a", json!({}))] }));
    said(&mut state, json!({ "t": "session", "session": session("c", json!({})) }));
    assert_eq!(draft(&state, "c"), "");
}

/// What only this computer's own sessions of Claude, alone, can do.
#[test]
fn a_pipeline_another_agent_and_a_conversation_not_kept_do_not_go_back() {
    let mut state = open();
    for id in ["teamed", "codex", "new", "gone"] {
        assert!(!state.go_back(id, 4, true, Some(message("x"))).0, "{id}");
        let (sent, effects) = state.fork_before(id, None, None);
        assert!(!sent && effects.send.is_empty(), "{id}");
    }
    let (sent, effects) = state.go_back(THERE, 4, true, None);
    assert!(sent && effects.send[0]["sessionId"] == THERE);
}

#[test]
fn what_was_sent_with_a_message_comes_back_with_it() {
    let file = json!({ "id": "0123456789abcdef/a b.csv", "name": "a b.csv" });
    let mut state = open();
    said(
        &mut state,
        json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "ev": { "k": "start", "text": "ask again", "images": ["p.png"], "files": [file] } }, { "seq": 2, "ev": { "k": "say", "who": "chef", "text": "yes" } }] }),
    );
    assert_eq!(OwnMessage::of(&state.items("a")[0]), Some(message("ask again")));
    assert_eq!(OwnMessage::of(&state.items("a")[1]), None);
}

#[test]
fn an_agent_goes_back_once_it_was_asked_something() {
    let goes_back = |more: Value| super::goes_back(&serde_json::from_value(session("codex", more)).unwrap());
    assert!(goes_back(json!({ "provider": "codex", "turns": 1, "resumable": false })));
    assert!(goes_back(json!({ "provider": "codex", "turns": 0, "resumable": false, "providerFork": "codex" })));
    assert!(goes_back(json!({ "provider": "codex", "turns": 0, "resumable": false, "pendingHandoff": { "from": "codex", "since": null } })));
    assert!(!goes_back(json!({ "provider": "codex", "turns": 0, "resumable": false })));
    assert!(!goes_back(json!({ "resumable": false })), "Claude Code before its first answer");
}
