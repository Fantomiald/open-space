//! src/state/pending.test.ts, and what is put off for later (src/state/pending-later.ts).

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::Session;
use crate::state::list::Change;
use crate::state::list::pending::git_summary;
use crate::state::{Effects, State};

fn session(id: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "name": id, "cwd": format!("/work/{id}"), "state": "wait", "turns": 1, "createdAt": 0 }), more))
}

fn item(id: &str, text: &str, since: u64) -> Value {
    json!({ "id": id, "text": text, "since": since })
}

fn git(dirty: u64, unpushed: u64, no_upstream: bool) -> Value {
    json!({ "dirty": dirty, "unpushed": unpushed, "noUpstream": no_upstream, "branch": "main" })
}

/// says what is not committed and what is not pushed, one file in the singular, and nothing of a folder with neither
#[test]
fn says_what_git_says_of_a_folder() {
    let said = |dirty, unpushed, no_upstream| git_summary(&read(git(dirty, unpushed, no_upstream)));
    assert_eq!(said(3, 2, false).as_deref(), Some("Commiter 3 fichiers · Pousser 2 commits"));
    assert_eq!(said(0, 1, true).as_deref(), Some("Pousser la branche"));
    assert_eq!(said(3, 0, false).as_deref(), Some("Commiter 3 fichiers"));
    assert_eq!(said(1, 0, false).as_deref(), Some("Commiter 1 fichier"));
    assert_eq!(said(0, 0, false), None);
}

#[test]
fn what_is_put_off_waits_until_the_lines_or_git_change() {
    let mut state = State::default();
    let before = session("a", json!({ "pending": [item("p1", "choose", 1)], "git": git(1, 0, false) }));
    let put_off = |state: &mut State| {
        let mut effects = Effects::default();
        state.list.put_off(&before, &mut effects);
        effects
    };
    let effects = put_off(&mut state);
    assert_eq!(effects.changes, [Change::PutOff.into()]);
    assert!(effects.send.is_empty());
    assert!(state.list.is_put_off(&before));
    assert!(put_off(&mut state).changes.is_empty(), "nothing new to remember");
    for changed in [
        json!({ "pending": [item("p2", "choose", 1)], "git": git(1, 0, false) }),
        json!({ "pending": [item("p1", "choose", 1)], "git": git(2, 0, false) }),
        json!({ "pending": [item("p1", "choose", 1)] }),
    ] {
        assert!(!state.list.is_put_off(&session("a", changed)));
    }
    assert!(!state.list.is_put_off(&session("b", json!({ "pending": [item("p1", "choose", 1)], "git": git(1, 0, false) }))), "one by one");
}

/// What the installed app remembers is read back by this window: the same words as `JSON.stringify` wrote.
#[test]
fn what_the_page_had_put_off_is_still_put_off() {
    let mut state = State::default();
    let kept = r#"{"a":"[[\"p1\"],{\"dirty\":1,\"unpushed\":2,\"noUpstream\":false,\"branch\":\"été\"}]","b":"[[],null]"}"#;
    state.list.restore(serde_json::from_str(kept).unwrap());
    let a = session("a", json!({ "pending": [item("p1", "x", 1)], "git": { "dirty": 1, "unpushed": 2, "noUpstream": false, "branch": "été" } }));
    assert!(state.list.is_put_off(&a));
    assert!(state.list.is_put_off(&session("b", json!({}))));
    assert_eq!(serde_json::to_string(state.list.later()).unwrap(), kept);
}
