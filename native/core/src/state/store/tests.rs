use std::time::{Duration, Instant};

use crate::protocol::{Message, parse};
use crate::state::store::Connection;
use crate::state::store::drafts::Drafts;
use crate::state::store::log::CLIENT_LOG_LIMIT;
use crate::state::{Change, Effects, Row, State, desk, store};
use serde_json::{Value, json};

fn said(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str) -> Value {
    json!({ "id": id, "name": id.to_uppercase(), "title": "Work", "state": "wait", "cwd": "/w", "stateSince": 5 })
}

/// A window on two sessions, "a" open with its log received up to `events`.
fn open(events: Vec<Value>) -> State {
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    state.show("a");
    let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "at": 0, "ev": ev })).collect();
    said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": false }));
    state
}

fn live(state: &mut State, seq: u64, ev: Value) -> Effects {
    said(state, json!({ "t": "ev", "sessionId": "a", "seq": seq, "at": 0, "ev": ev }))
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn partial(state: &mut State, text: &str) -> Effects {
    said(state, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }))
}

fn ask(session: &str, after: u64) -> Value {
    json!({ "t": "log", "sessionId": session, "after": after })
}

fn writing(session: &str) -> Change {
    Change::Store(store::Change::Writing(session.into()))
}

fn shown() -> Change {
    Change::Desk(desk::Change::Shown)
}

#[test]
fn a_turn_that_stops_leaves_no_partial_text() {
    let mut state = open(vec![]);
    partial(&mut state, "Half a");
    live(&mut state, 1, json!({ "k": "state", "state": "work" }));
    assert_eq!(state.writing("a"), Some("Half a"));
    live(&mut state, 2, json!({ "k": "state", "state": "wait" }));
    assert_eq!(state.writing("a"), None);
}

#[test]
fn partial_text_of_another_session_is_ignored() {
    let mut state = open(vec![]);
    said(&mut state, json!({ "t": "partial", "sessionId": "b", "who": "chef", "text": "elsewhere" }));
    assert_eq!(state.writing("a"), None);
}

#[test]
fn a_seq_seen_twice_adds_nothing() {
    let mut state = open(vec![say("one")]);
    assert_eq!(live(&mut state, 1, say("one")), Effects::default());
    said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": say("one") }], "truncated": false }));
    assert_eq!(state.rows("a").len(), 1);
}

#[test]
fn a_jump_in_seq_asks_the_log_again() {
    let mut state = open(vec![say("one")]);
    assert_eq!(live(&mut state, 4, say("four")).send, [ask("a", 1)]);
    // until it answers, what comes live is in it
    assert_eq!(live(&mut state, 5, say("five")), Effects::default());
    assert_eq!(state.rows("a").len(), 1);
    let events = json!([{ "seq": 4, "at": 0, "ev": say("four") }, { "seq": 5, "at": 0, "ev": say("five") }]);
    said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": true }));
    assert_eq!(state.rows("a").len(), 3);
}

#[test]
fn a_live_event_before_the_log_does_not_hide_it() {
    let mut state = State::default();
    assert_eq!(said(&mut state, json!({ "t": "hello", "sessions": [session("a")] })).send, [ask("a", 0)]);
    live(&mut state, 2, say("two"));
    let events = json!([{ "seq": 1, "at": 0, "ev": say("one") }, { "seq": 2, "at": 0, "ev": say("two") }]);
    said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": false }));
    assert_eq!(state.rows("a"), [Row::Say("one".into()), Row::Say("two".into())]);
}

#[test]
fn coming_back_asks_what_came_after_the_last_seq() {
    let mut state = open(vec![say("one"), say("two")]);
    partial(&mut state, "lost");
    assert_eq!(state.lost().changes, vec![Change::Store(store::Change::Server)]);
    assert!(state.gone());
    // what was on screen stays there while the server is away
    assert_eq!(state.writing("a"), Some("lost"));
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(effects.send, [ask("a", 2)]);
    assert!(effects.changes.contains(&writing("a")));
    assert!(!state.gone());
    assert_eq!(state.writing("a"), None);
    assert_eq!(state.rows("a").len(), 2);
}

#[test]
fn a_session_removed_while_the_server_was_gone_is_no_longer_shown() {
    let mut state = open(vec![say("one")]);
    state.lost();
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("b")] }));
    assert!(effects.changes.contains(&shown()));
    assert_eq!(effects.send, Vec::<Value>::new());
    assert_eq!(state.opened(), None);
    assert!(state.rows("a").is_empty());
}

#[test]
fn another_conversation_is_asked_from_its_start_and_the_one_left_is_kept() {
    let mut state = open(vec![say("one")]);
    let effects = state.show("b");
    assert_eq!((effects.changes, effects.send), (vec![shown()], vec![ask("b", 0)]));
    // the one left behind goes on being told, so that going back to it shows it at once
    live(&mut state, 2, say("two"));
    assert_eq!(state.rows("a").len(), 2);
    assert_eq!(state.show("a").send, Vec::<Value>::new());
    assert_eq!(state.show("a"), Effects::default());
}

#[test]
fn a_session_is_added_updated_and_forgotten() {
    let mut state = open(vec![say("one")]);
    let mut renamed = session("b");
    renamed["name"] = "Renamed".into();
    assert_eq!(said(&mut state, json!({ "t": "session", "session": renamed })).changes, vec![Change::Store(store::Change::Session("b".into()))]);
    assert_eq!(state.sessions()[1].name, "Renamed");
    // and what the list sorts and filters by
    assert_eq!(state.sessions()[1].state_since, 5.0);
    assert_eq!(said(&mut state, json!({ "t": "session", "session": session("c") })).changes, vec![Change::Store(store::Change::Sessions)]);
    assert_eq!(state.sessions().len(), 3);
    assert_eq!(said(&mut state, json!({ "t": "forgotten", "sessionId": "a" })).changes, vec![Change::Store(store::Change::Sessions), shown()]);
    assert_eq!(state.opened(), None);
    assert!(state.rows("a").is_empty());
}

#[test]
fn hello_and_mods_list_the_mods() {
    let mut state = State::default();
    let one = json!({ "id": "demo", "name": "Demo", "url": "http://demo.localhost:1/", "version": 3, "width": 300 });
    said(&mut state, json!({ "t": "hello", "sessions": [], "mods": [one] }));
    assert_eq!(*state.mods()[0].url, "http://demo.localhost:1/");
    assert_eq!(said(&mut state, json!({ "t": "mods", "mods": [] })).changes, vec![Change::Store(store::Change::Mods)]);
    assert!(state.mods().is_empty());
}

#[test]
fn what_is_not_known_is_ignored() {
    let mut state = open(vec![]);
    assert!(parse("not json").is_none());
    assert_eq!(said(&mut state, json!({ "t": "quota", "quota": null })), Effects::default());
    assert_eq!(live(&mut state, 1, json!({ "k": "artifact", "title": "x" })), Effects::default());
    assert_eq!(state.store.log("a").unwrap().last_seq(), 1);
    assert!(state.rows("a").is_empty());
}

#[test]
fn the_first_hello_opens_the_first_session_not_at_rest() {
    let mut state = State::default();
    let mut resting = session("r");
    resting["resting"] = true.into();
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [resting, session("a")] }));
    assert_eq!(effects.send, [ask("a", 0)]);
    assert_eq!(state.opened(), Some("a"));
    assert!(effects.changes.contains(&shown()));
}

// ---- the logs, as src/state/log.ts keeps them

fn logged(seqs: impl IntoIterator<Item = u64>) -> Vec<Value> {
    seqs.into_iter().map(|seq| json!({ "seq": seq, "at": seq, "ev": say(&seq.to_string()) })).collect()
}

fn log_of(state: &mut State, id: &str, seqs: impl IntoIterator<Item = u64>) -> Effects {
    said(state, json!({ "t": "log", "sessionId": id, "events": logged(seqs) }))
}

fn seqs(state: &State, id: &str) -> Vec<u64> {
    state.store.log(id).expect("a log").events().iter().map(|logged| logged.seq).collect()
}

/// merges only events newer than the log, in order
#[test]
fn merges_only_events_newer_than_the_log_in_order() {
    let mut state = open(vec![say("one"), say("two")]);
    log_of(&mut state, "a", [4, 2, 3]);
    assert_eq!(seqs(&state, "a"), [1, 2, 3, 4]);
}

/// appends the next live event, ignores duplicates, reports gaps
#[test]
fn appends_the_next_live_event_ignores_duplicates_reports_gaps() {
    let mut state = open(vec![say("one")]);
    assert_eq!(live(&mut state, 2, say("two")).send, Vec::<Value>::new());
    assert_eq!(live(&mut state, 2, say("two")), Effects::default());
    assert_eq!(live(&mut state, 5, say("five")).send, [ask("a", 2)]);
    assert_eq!(seqs(&state, "a"), [1, 2]);
}

/// keeps a bounded number of events
#[test]
fn keeps_a_bounded_number_of_events() {
    let mut state = open(vec![]);
    log_of(&mut state, "a", 1..=CLIENT_LOG_LIMIT as u64 + 50);
    let kept = seqs(&state, "a");
    assert_eq!((kept.len(), kept[0]), (CLIENT_LOG_LIMIT, 51));
}

/// keeps a full log at its bound when a live event comes
#[test]
fn keeps_a_full_log_at_its_bound_when_a_live_event_comes() {
    let mut state = open(vec![]);
    let full = CLIENT_LOG_LIMIT as u64;
    log_of(&mut state, "a", 1..=full);
    live(&mut state, full + 1, say("next"));
    let kept = seqs(&state, "a");
    assert_eq!((kept.len(), kept[0], kept[kept.len() - 1]), (CLIENT_LOG_LIMIT, 2, full + 1));
    // and its row is made, though the log did not grow
    assert_eq!(state.rows("a").last(), Some(&Row::Say("next".into())));
}

/// A state on sessions "s1" to "s5", "s1" shown.
fn five() -> State {
    let mut state = State::default();
    let sessions = ["s1", "s2", "s3", "s4", "s5"].map(session);
    said(&mut state, json!({ "t": "hello", "sessions": sessions }));
    state
}

/// lets go of the logs of the sessions closed long ago, and asks for one again when it opens
#[test]
fn lets_go_of_the_logs_of_the_sessions_closed_long_ago_and_asks_for_one_again_when_it_opens() {
    let mut state = five();
    for id in ["s1", "s2", "s3", "s4", "s5"] {
        state.show(id);
        log_of(&mut state, id, [1]);
    }
    let held: Vec<bool> = ["s1", "s2", "s3", "s4", "s5"].iter().map(|id| state.store.log(id).is_some()).collect();
    assert_eq!(held, [false, true, true, true, true]);
    said(&mut state, json!({ "t": "ev", "sessionId": "s1", "seq": 2, "ev": say("late") }));
    assert!(state.store.log("s1").is_none());
    assert_eq!(state.show("s1").send, [ask("s1", 0)]);
    assert!(!state.store.log("s1").unwrap().loaded());
    // the three closed last are s3, s4 and s5: s2 was closed before them
    let held: Vec<bool> = ["s2", "s3", "s4", "s5"].iter().map(|id| state.store.log(id).is_some()).collect();
    assert_eq!(held, [false, true, true, true]);
}

/// forgets everything kept for a forgotten session
#[test]
fn forgets_everything_kept_for_a_forgotten_session() {
    let mut state = five();
    state.show("s4");
    log_of(&mut state, "s4", [1]);
    state.show("s5");
    said(&mut state, json!({ "t": "aside", "sessionId": "s4", "aside": { "question": "why?" } }));
    said(&mut state, json!({ "t": "partial", "sessionId": "s4", "who": "chef", "text": "half" }));
    state.write_draft("s4", "typed");
    state.mark_seen("s4", true);
    said(&mut state, json!({ "t": "session", "session": { "id": "s4", "lastSeq": 3 } }));
    state.mark_seen("s4", true);
    said(&mut state, json!({ "t": "forgotten", "sessionId": "s4" }));
    assert!(state.store.log("s4").is_none());
    assert_eq!(state.store.aside("s4"), None);
    assert_eq!(state.writing("s4"), None);
    assert_eq!(state.store.drafts().read("s4"), "");
    assert!(!state.store.seen().contains_key("s4"));
}

// ---- the messages being written, as src/state/partials.ts keeps them

fn writes(state: &mut State, id: &str, who: &str, text: &str) -> Effects {
    said(state, json!({ "t": "partial", "sessionId": id, "who": who, "text": text }))
}

fn event(state: &mut State, id: &str, ev: Value) -> Effects {
    said(state, json!({ "t": "ev", "sessionId": id, "seq": 1, "ev": ev }))
}

/// keeps the text so far, by session and by writer
#[test]
fn keeps_the_text_so_far_by_session_and_by_writer() {
    let mut state = State::default();
    writes(&mut state, "a", "chef", "He");
    writes(&mut state, "a", "chef", "Hello");
    writes(&mut state, "a", "sub", "Looking");
    writes(&mut state, "b", "chef", "Other");
    assert_eq!((state.writing("a"), state.store.writing_by("a", "sub"), state.writing("b")), (Some("Hello"), Some("Looking"), Some("Other")));
}

/// drops a draft once its message arrives whole, and all of them when the turn ends
#[test]
fn drops_a_draft_once_its_message_arrives_whole_and_all_of_them_when_the_turn_ends() {
    let mut state = State::default();
    writes(&mut state, "a", "chef", "Hello");
    writes(&mut state, "a", "sub", "Looking");
    let effects = event(&mut state, "a", say("Hello."));
    assert_eq!(effects.changes, [writing("a")]);
    assert_eq!((state.writing("a"), state.store.writing_by("a", "sub")), (None, Some("Looking")));
    assert_eq!(event(&mut state, "a", json!({ "k": "state", "state": "work" })), Effects::default());
    event(&mut state, "a", json!({ "k": "state", "state": "perm" }));
    assert_eq!(state.store.writing_by("a", "sub"), None);
}

/// drops the message half written before it: the server sends it again while it is still being written
#[test]
fn a_reconnection_drops_the_message_half_written_before_it() {
    let mut state = open(vec![]);
    partial(&mut state, "Half a");
    said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(state.writing("a"), None);
}

/// lets go of what was kept for a session removed while the page was away
#[test]
fn a_reconnection_lets_go_of_what_was_kept_for_a_session_removed_meanwhile() {
    let mut state = five();
    for id in ["s1", "s2"] {
        state.show(id);
        log_of(&mut state, id, [1]);
        said(&mut state, json!({ "t": "aside", "sessionId": id, "aside": { "question": "why?" } }));
        state.write_draft(id, "typed");
    }
    state.lost();
    said(&mut state, json!({ "t": "hello", "sessions": [session("s1")] }));
    assert_eq!((state.store.log("s1").is_some(), state.store.log("s2").is_some()), (true, false));
    assert_eq!((state.store.aside("s1").is_some(), state.store.aside("s2")), (true, None));
    assert_eq!((state.store.drafts().read("s1"), state.store.drafts().read("s2")), ("typed", ""));
}

#[test]
fn the_server_gone_and_back_in_the_middle_of_a_message_loses_nothing() {
    let mut state = open(vec![say("one")]);
    live(&mut state, 2, json!({ "k": "state", "state": "work" }));
    partial(&mut state, "Half a");
    state.lost();
    assert_eq!((state.writing("a"), state.rows("a").len()), (Some("Half a"), 1));
    // the message ended while it was away: it comes with the log
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(effects.send, [ask("a", 2)]);
    said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 3, "ev": say("Half a sentence, whole.") }] }));
    assert_eq!(state.rows("a").last(), Some(&Row::Say("Half a sentence, whole.".into())));
    assert_eq!(state.writing("a"), None);
}

#[test]
fn a_log_that_was_never_answered_is_asked_again_by_the_next_connection() {
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
    // the server goes before it answers
    state.lost();
    assert_eq!(said(&mut state, json!({ "t": "hello", "sessions": [session("a")] })).send, [ask("a", 0)]);
    assert!(!state.store.log("a").unwrap().loaded());
    log_of(&mut state, "a", [1]);
    assert!(state.store.log("a").unwrap().loaded());
}

// ---- the connection

#[test]
fn a_server_that_says_no_is_told_apart_from_one_that_is_gone() {
    let mut state = State::default();
    assert_eq!((state.store.connection(), state.gone()), (Connection::Connecting, false));
    said(&mut state, json!({ "t": "hello", "sessions": [] }));
    assert_eq!(state.store.connection(), Connection::Live);
    assert_eq!(state.lost().changes, [Change::Store(store::Change::Server)]);
    assert_eq!((state.store.connection(), state.gone()), (Connection::Stopped, true));
    assert_eq!(state.lost(), Effects::default());
    assert_eq!(state.refused().changes, [Change::Store(store::Change::Server)]);
    assert_eq!((state.store.connection(), state.gone()), (Connection::Unpaired, true));
}

// ---- what was seen

/// tells the server what this page saw, and counts as seen what another screen saw
#[test]
fn what_was_seen_here_is_told_and_what_another_screen_saw_counts() {
    let mut state = State::default();
    let of = |id: &str, seen: Option<u64>| json!({ "id": id, "state": "wait", "lastSeq": if id == "phone" { 9 } else { 5 }, "seenSeq": seen });
    said(&mut state, json!({ "t": "hello", "sessions": [of("phone", Some(7)), of("mac", None)] }));
    assert_eq!(state.store.seen().get("phone"), Some(&7), "seen on the phone before this window opened");
    let effects = said(&mut state, json!({ "t": "session", "session": of("phone", Some(9)) }));
    assert!(effects.changes.contains(&Change::Store(store::Change::Seen)));
    assert_eq!(state.store.seen().get("phone"), Some(&9), "seen on the phone while this window is open");
    assert_eq!(state.mark_seen("mac", true).send, [json!({ "t": "seen", "sessionId": "mac", "seq": 5 })]);
    assert_eq!(state.mark_seen("mac", true), Effects::default(), "nothing new seen, nothing sent");
}

#[test]
fn nothing_is_seen_while_the_user_is_away() {
    let mut state = open(vec![]);
    said(&mut state, json!({ "t": "session", "session": { "id": "a", "lastSeq": 4 } }));
    assert_eq!(state.mark_seen("a", false), Effects::default());
    assert_eq!(state.mark_seen("nobody", true), Effects::default());
    assert!(!state.store.seen().contains_key("a"));
}

#[test]
fn what_was_kept_from_the_last_start_is_given_back() {
    let mut state = State::default();
    let mut drafts = Drafts::default();
    drafts.write("a", "half typed");
    drafts.write("gone", "old");
    state.store.restore([("a".to_owned(), 3)].into(), drafts);
    said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(state.store.seen().get("a"), Some(&3));
    assert_eq!((state.store.drafts().read("a"), state.store.drafts().read("gone")), ("half typed", ""));
}

// ---- what the server says beside the sessions

fn changed(effects: &Effects, change: store::Change) -> bool {
    effects.changes.contains(&Change::Store(change))
}

#[test]
fn the_crew_and_the_side_questions_are_kept() {
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a")], "crew": [{ "name": "Ada", "self": true }] }));
    assert_eq!(state.store.crew()[0].name, "Ada");
    let effects = said(&mut state, json!({ "t": "crew", "crew": [] }));
    assert_eq!((effects.changes, state.store.crew().len()), (vec![Change::Store(store::Change::Crew)], 0));
    let asked = json!({ "question": "why?", "answer": "because", "state": "answered" });
    let effects = said(&mut state, json!({ "t": "aside", "sessionId": "a", "aside": asked }));
    assert_eq!(effects.changes, [Change::Store(store::Change::Aside("a".into()))]);
    assert_eq!(state.store.aside("a").unwrap().answer, "because");
    said(&mut state, json!({ "t": "aside", "sessionId": "a", "aside": null }));
    assert_eq!(state.store.aside("a"), None);
}

#[test]
fn the_settings_come_with_the_hello_and_with_each_change() {
    let mut state = State::default();
    let effects = said(
        &mut state,
        json!({ "t": "hello", "sessions": [], "preferences": { "language": "en", "windowStyle": "nord" }, "roots": ["/w"], "onboarded": true, "rootsLocked": true, "claude": { "found": true, "version": "2.0.0" } }),
    );
    assert!(changed(&effects, store::Change::Preferences));
    assert_eq!(effects.send, Vec::<Value>::new());
    assert_eq!(crate::words::language(), "en");
    assert_eq!(state.store.preferences().unwrap().window_style.as_ref().unwrap().as_str(), "nord");
    assert_eq!((state.store.home(None).roots.clone(), state.store.onboarded(), state.store.roots_locked()), (vec!["/w".to_owned()], true, true));
    assert_eq!(state.store.home(None).claude.as_ref().unwrap().version.as_deref(), Some("2.0.0"));
    let effects = said(&mut state, json!({ "t": "preferences", "preferences": { "language": "fr" }, "roots": [], "onboarded": true }));
    assert_eq!(effects.changes, [Change::Store(store::Change::Preferences)]);
    assert_eq!(crate::words::language(), "fr");
    // a part that cannot be read leaves what was known
    said(&mut state, json!({ "t": "hello", "sessions": [], "preferences": 4 }));
    assert_eq!(state.store.preferences().unwrap().language.as_ref().unwrap().as_str(), "fr");
}

#[test]
fn the_language_of_the_system_becomes_the_setting_until_one_is_chosen() {
    let mut state = State::default();
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [], "preferences": {} }));
    assert_eq!(effects.send, [json!({ "t": "preferences", "preferences": { "language": crate::words::language() } })]);
    // a linked device may not set it
    let device = json!({ "id": "d", "name": "Phone", "scope": { "messages": ["send"], "preferences": [] } });
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [], "preferences": {}, "device": device }));
    assert_eq!(effects.send, Vec::<Value>::new());
    assert_eq!(state.store.device().unwrap().name, "Phone");
    assert_eq!(state.store.scope().unwrap().messages, ["send"]);
    let effects = said(&mut state, json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": true } }));
    assert_eq!(effects.changes, [Change::Store(store::Change::Device)]);
    assert!(state.store.scope().unwrap().full);
}

#[test]
fn commands_models_and_folders_are_kept_as_told() {
    let mut state = State::default();
    let command = |name: &str| json!([{ "name": name }]);
    said(&mut state, json!({ "t": "hello", "sessions": [], "commands": command("all"), "folderCommands": { "/w": command("here") }, "models": [{ "value": "m", "label": "M" }] }));
    let names = |state: &State, cwd| state.store.commands_in(cwd, None).iter().map(|command| command.name.clone()).collect::<Vec<_>>();
    assert_eq!((names(&state, Some("/w")), names(&state, Some("/other")), names(&state, None)), (vec!["here".to_owned()], vec!["all".to_owned()], vec!["all".to_owned()]));
    assert_eq!(state.store.home(None).models[0].label, "M");
    assert!(changed(&said(&mut state, json!({ "t": "commands", "commands": command("new") })), store::Change::Commands));
    said(&mut state, json!({ "t": "folderCommands", "cwd": "/w", "commands": [] }));
    assert_eq!((names(&state, Some("/w")), names(&state, None)), (vec![], vec!["new".to_owned()]));
    assert!(changed(&said(&mut state, json!({ "t": "models", "models": [] })), store::Change::Models));
    assert!(state.store.home(None).models.is_empty());
    assert!(changed(&said(&mut state, json!({ "t": "directories", "directories": ["/w/one"] })), store::Change::Folders));
    assert_eq!(state.store.home(None).directories, ["/w/one"]);
    said(&mut state, json!({ "t": "folderInfo", "cwd": "/w", "repo": null }));
    assert_eq!(state.store.folder_repo("/w"), Some(None));
    assert_eq!(state.store.folder_repo("/other"), None);
    said(&mut state, json!({ "t": "conversations", "cwd": "/w", "query": "fix", "conversations": [{ "id": "c" }] }));
    let found = state.store.conversations().unwrap();
    assert_eq!((found.cwd.as_str(), found.query.as_str(), found.list.len()), ("/w", "fix", 1));
    said(&mut state, json!({ "t": "branches", "cwd": "/w", "root": "/w", "branches": [], "failed": ["x"] }));
    assert_eq!(state.store.branches("/w").unwrap().failed, ["x"]);
    said(&mut state, json!({ "t": "rootSuggestions", "suggestions": [{ "path": "/p", "projects": 2 }] }));
    assert_eq!(state.store.root_suggestions().unwrap()[0].path, "/p");
}

#[test]
fn the_sessions_on_an_older_claude_code_are_counted() {
    let mut state = State::default();
    let on = |id: &str, version: Option<&str>| json!({ "id": id, "claudeVersion": version });
    said(&mut state, json!({ "t": "hello", "sessions": [on("a", Some("1")), on("b", Some("2")), on("c", None)], "claude": { "version": "2" } }));
    assert_eq!(state.store.outdated().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["a"]);
}

// ---- the machines this computer drives

const BOX: &str = "abcd1234";

fn theirs(id: &str) -> Value {
    json!({ "id": format!("{BOX}_{id}"), "machine": BOX, "name": id, "state": "wait" })
}

fn listed(state_of: &str, sessions: Vec<Value>) -> Value {
    json!({ "id": BOX, "name": "Box", "state": state_of, "sessions": sessions })
}

/// This computer has "a" and the machine "x", its log shown and received.
fn driving() -> State {
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": [session("a")], "machines": [listed("online", vec![theirs("x")])] }));
    state.show(&x());
    log_of(&mut state, &x(), [1]);
    state
}

fn x() -> String {
    format!("{BOX}_x")
}

#[test]
fn what_a_machine_says_of_itself_is_never_read_as_this_computers() {
    let mut state = driving();
    said(&mut state, json!({ "t": "preferences", "machine": BOX, "preferences": { "language": "en" }, "roots": ["/theirs"], "onboarded": false }));
    said(&mut state, json!({ "t": "commands", "machine": BOX, "commands": [{ "name": "theirs" }] }));
    said(&mut state, json!({ "t": "folderCommands", "machine": BOX, "cwd": "/w", "commands": [{ "name": "there" }] }));
    let effects = said(&mut state, json!({ "t": "directories", "machine": BOX, "directories": ["/theirs/one"] }));
    assert_eq!(effects.changes, [Change::Store(store::Change::Machines)]);
    said(&mut state, json!({ "t": "folderInfo", "machine": BOX, "cwd": "/w", "repo": null }));
    assert!(state.store.preferences().is_none());
    assert!(state.store.home(None).commands.is_empty() && state.store.home(None).roots.is_empty() && state.store.home(None).directories.is_empty());
    assert_eq!(state.store.folder_repo("/w"), None);
    assert_eq!(state.store.folder_repo(&format!("{BOX}:/w")), Some(None));
    assert_eq!(state.store.home(Some(BOX)).roots, ["/theirs"]);
    assert_eq!(state.store.commands_in(Some("/w"), Some(BOX))[0].name, "there");
    // one not listed says nothing at all
    assert_eq!(said(&mut state, json!({ "t": "commands", "machine": "ffffffff", "commands": [] })), Effects::default());
    assert!(state.store.home(Some("ffffffff")).commands.is_empty());
}

#[test]
fn a_machine_keeps_its_sessions_until_it_speaks_and_is_then_asked_for_what_was_missed() {
    let mut state = driving();
    state.lost();
    // the computer is back, the machine has not spoken yet: nothing of its own is let go of or asked
    let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("a")], "machines": [listed("connecting", vec![])] }));
    assert_eq!(effects.send, [ask("a", 0)], "this computer's only");
    assert!(state.sessions().iter().any(|session| session.id == x()));
    assert_eq!((state.opened(), state.rows(&x()).len()), (Some(x().as_str()), 1));
    writes(&mut state, &x(), "chef", "half");
    let hello = json!({ "commands": [{ "name": "theirs" }], "folderCommands": { "/w": [{ "name": "there" }] }, "roots": ["/theirs"], "device": { "scope": { "messages": ["send"], "preferences": [] } } });
    let effects = said(&mut state, json!({ "t": "machine", "id": BOX, "sessions": [theirs("x"), theirs("y")], "hello": hello }));
    assert_eq!(effects.send, [ask(&x(), 1)]);
    assert_eq!(state.writing(&x()), None);
    assert_eq!(state.sessions().len(), 3);
    assert_eq!(state.store.commands_in(Some("/w"), Some(BOX))[0].name, "there");
    assert_eq!(state.store.machine(BOX).unwrap().scope.as_ref().unwrap().messages, ["send"]);
    // and what it no longer has is let go of, with its window
    let effects = said(&mut state, json!({ "t": "machine", "id": BOX, "sessions": [theirs("y")], "hello": {} }));
    assert!(effects.changes.contains(&shown()));
    assert!(state.store.log(&x()).is_none());
    assert_eq!(state.opened(), None);
}

#[test]
fn a_machine_removed_or_shut_takes_its_sessions_with_it() {
    for (machines, forgotten) in [(vec![], true), (vec![listed("revoked", vec![])], false)] {
        let mut state = driving();
        state.write_draft(&x(), "typed");
        let effects = said(&mut state, json!({ "t": "machines", "machines": machines, "linking": null }));
        assert!(changed(&effects, store::Change::Machines) && changed(&effects, store::Change::Sessions));
        assert_eq!(state.sessions().len(), 1);
        assert_eq!(state.opened(), None);
        assert!(state.store.log(&x()).is_none());
        // shut to this computer for now: what was typed waits for it
        assert_eq!(state.store.drafts().read(&x()), if forgotten { "" } else { "typed" });
    }
}

// ---- several messages heard together (src/state/batch.ts)

fn together(state: &mut State, messages: &[Value]) -> Effects {
    let messages: Vec<Message> = messages.iter().map(|message| parse(&message.to_string()).expect("a message")).collect();
    state.hear_all(&messages)
}

/// a change outside a batch is told at once, as before
#[test]
fn a_change_outside_a_batch_is_told_at_once_as_before() {
    let mut state = open(vec![]);
    assert_eq!(partial(&mut state, "H").changes, [writing("a")]);
}

/// changes inside a batch are told once, at its end, with the state before the batch
#[test]
fn changes_inside_a_batch_are_told_once_at_its_end() {
    let mut state = open(vec![]);
    let messages = ["H", "He", "Hel"].map(|text| json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }));
    let effects = together(&mut state, &messages);
    assert_eq!((effects.changes, state.writing("a")), (vec![writing("a")], Some("Hel")));
}

/// nothing changed in the batch: nobody is told
#[test]
fn nothing_changed_in_the_batch_nobody_is_told() {
    let mut state = open(vec![]);
    assert_eq!(together(&mut state, &[json!({ "t": "quota", "quota": null })]), Effects::default());
}

/// The budget of the plan: many sessions, some of them at work, and one frame's worth of news.
#[test]
fn two_thousand_three_hundred_sessions_with_eight_writing_cost_under_two_milliseconds_a_frame() {
    let mut state = State::default();
    let sessions: Vec<Value> = (0..2300).map(|i| session(&format!("s{i}"))).collect();
    said(&mut state, json!({ "t": "hello", "sessions": sessions }));
    // the last ones: the longest to find
    let writers: Vec<String> = (2292..2300).map(|i| format!("s{i}")).collect();
    for id in &writers {
        state.show_beside(id);
        log_of(&mut state, id, 1..=3000);
    }
    let frame = |seq: u64| -> Vec<Message> {
        writers
            .iter()
            .flat_map(|id| {
                [
                    json!({ "t": "partial", "sessionId": id, "who": "chef", "text": "a long enough sentence ".repeat(200) }),
                    json!({ "t": "session", "session": session(id) }),
                    json!({ "t": "ev", "sessionId": id, "seq": seq, "ev": { "k": "act", "who": "chef", "id": format!("t{seq}"), "tool": "Bash", "detail": "npm test" } }),
                ]
            })
            .map(|message| parse(&message.to_string()).expect("a message"))
            .collect()
    };
    // the best of several: another program may take the processor during one
    let best = (3001..3021)
        .map(|seq| {
            let messages = frame(seq);
            let start = Instant::now();
            state.hear_all(&messages);
            let taken = start.elapsed();
            assert_eq!(state.store.log("s2299").unwrap().last_seq(), seq);
            taken
        })
        .min()
        .unwrap();
    assert!(best < Duration::from_millis(2), "{best:?}");
}

/// A backlog: many sessions told at once must cost about what they cost one by one, not their square.
#[test]
fn a_burst_of_distinct_sessions_costs_no_more_together_than_one_by_one() {
    let sessions: Vec<Value> = (0..2300).map(|i| session(&format!("s{i}"))).collect();
    let mut state = State::default();
    said(&mut state, json!({ "t": "hello", "sessions": sessions }));
    let messages: Vec<Message> = sessions.iter().map(|session| parse(&json!({ "t": "session", "session": session }).to_string()).expect("a message")).collect();
    // the best of several here too: one measure fails on a loaded machine
    let (mut apart, mut together) = (Duration::MAX, Duration::MAX);
    for _ in 0..5 {
        let start = Instant::now();
        for message in &messages {
            state.hear(message);
        }
        apart = apart.min(start.elapsed());
        let start = Instant::now();
        let effects = state.hear_all(&messages);
        together = together.min(start.elapsed());
        assert_eq!(effects.changes.len(), 2300);
    }
    assert!(together < apart * 3 + Duration::from_millis(100), "together {together:?}, one by one {apart:?}");
}

// not carried: a batch inside a batch tells only at the end of the outer one
// because: there are no nested batches: the window hears what waits in one loop, then applies it once
// not carried: a subscriber gone during the batch is not told
// because: nothing subscribes: the places are fixed when the program is built
// not carried: a batch that throws still tells the changes made before
// because: hearing a message cannot fail; one that does not parse never reaches the state

// The cases of sessions.test.ts about windows, pages and clicks are of the next part (state/desk), which carries them:
// not carried: ask the server for the conversation of each of them, not only of the one with the keyboard
// because: a window case (the layout a reload brings back), of the desk
// not carried: keeps the toasts the page raised, not those the server sent and keeps itself
// because: a page case (toasts), of the desk
// not carried: empties them when the server says the logs were cleared, not on an empty list alone
// because: a page case (the toasts of Settings > Logs), of the desk and the logs
// not carried: leaves out a closed pipeline run and an agent's finished turn, as the list does
// because: the count of who waits, of the part of the list (state/list)
// not carried: goes from an agent back to the group conversation in the same window, which stays open
// because: a window case, of the desk
// not carried: shows the pipeline chosen in the list over an enlarged conversation, which goes back to its size
// because: a window case, of the desk
// not carried: opens one session alone, closing the others and the enlargement
// because: a window case, of the desk
// not carried: opens a pipeline alone on its group conversation, and brings back a session in its own window
// because: a window case, of the desk
// not carried: keeps its place beside another window, and its zoom
// because: a window case, of the desk
// not carried: asks a session on Claude, never one on an agent: no refusal toast answers what the user did not do
// because: what a click asks of the server, of the desk
// not carried: is not awaited when the request could not be sent
// because: what a click asks of the server, of the desk
// not carried: is no longer awaited after an error from the server, or a reconnection
// because: what a click asks of the server, of the desk
// not carried: is the selected session’s only while nothing lies over it
// because: a page case (Escape), of the desk
// not carried: ends with no result when it could not be sent, rather than searching for ever
// because: a page case (the search palette), of the desk
