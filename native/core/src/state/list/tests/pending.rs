//! src/state/pending.test.ts, and what is put off for later (src/state/pending-later.ts).

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::Session;
use crate::state::list::Change;
use crate::state::list::pending::pending_entries;
use crate::state::{Effects, State};

fn session(id: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "name": id, "cwd": format!("/work/{id}"), "state": "wait", "turns": 1, "createdAt": 0 }), more))
}

fn view(sessions: &[Session]) -> Vec<(&str, Vec<&str>, Option<String>)> {
    pending_entries(sessions).into_iter().map(|entry| (entry.session.id.as_str(), entry.items.iter().map(|item| item.text.as_str()).collect(), entry.git)).collect()
}

fn item(id: &str, text: &str, since: u64) -> Value {
    json!({ "id": id, "text": text, "since": since })
}

fn git(dirty: u64, unpushed: u64, no_upstream: bool) -> Value {
    json!({ "dirty": dirty, "unpushed": unpushed, "noUpstream": no_upstream, "branch": "main" })
}

/// lists each session with something pending, the one waiting longest first, what it said oldest first
#[test]
fn lists_each_session_with_something_pending() {
    let all = [
        session("margot", json!({ "pending": [item("a", "PR à ouvrir", 300)], "git": git(3, 2, false) })),
        session("theo", json!({ "pending": [item("c", "Migration à lancer", 200), item("b", "Clé Stripe à fournir", 100)] })),
        session("lea", json!({ "git": git(0, 1, true) })),
    ];
    assert_eq!(
        view(&all),
        [
            ("theo", vec!["Clé Stripe à fournir", "Migration à lancer"], None),
            ("margot", vec!["PR à ouvrir"], Some("Commiter 3 fichiers · Pousser 2 commits".to_owned())),
            ("lea", vec![], Some("Pousser la branche".to_owned())),
        ]
    );
}

/// says what git says of a folder once, with the first session open in it
#[test]
fn says_what_git_says_of_a_folder_once() {
    let shop = |id: &str, more: Value| session(id, with(json!({ "cwd": "/work/shop", "git": git(3, 0, false) }), more));
    let all = [shop("margot", json!({ "pending": [item("a", "PR à ouvrir", 100)] })), shop("theo", json!({})), shop("lea", json!({}))];
    assert_eq!(view(&all), [("margot", vec!["PR à ouvrir"], Some("Commiter 3 fichiers".to_owned()))]);
}

#[test]
fn a_folder_on_a_machine_is_not_the_same_path_here() {
    let shop = |id: &str, more: Value| session(id, with(json!({ "cwd": "/work/shop", "git": git(3, 0, false) }), more));
    let all = [shop("a", json!({})), shop("b", json!({ "machine": "mac-1" })), shop("c", json!({ "machine": "mac-1" }))];
    let said = || Some("Commiter 3 fichiers".to_owned());
    assert_eq!(view(&all), [("a", vec![], said()), ("b", vec![], said())]);
}

/// leaves out closed sessions and those with nothing pending, and says one file in the singular
#[test]
fn leaves_out_closed_sessions_and_those_with_nothing_pending() {
    let all = [
        session("gone", json!({ "state": "closed", "pending": [item("a", "Pas poussé", 1)] })),
        session("clean", json!({})),
        session("tidy", json!({ "git": git(0, 0, false) })),
        session("one", json!({ "git": git(1, 0, false) })),
    ];
    assert_eq!(view(&all), [("one", vec![], Some("Commiter 1 fichier".to_owned()))]);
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
