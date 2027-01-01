//! The box in the whole window, on news the test gives and an outbox that keeps what it is sent.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rune::{ClipboardContent, ClipboardImage, Ime, Key, KeyEvent, Mods};
use serde_json::{Value, json};
use snowkite_core::net::link::{self, News, Outbox};
use snowkite_core::state::thread::composer::MAX_TEXT;
use snowkite_core::words::t;

use crate::testing::{Window, takes_uploads};

mod around;
mod back;
mod named;
mod settings;
mod working;

struct Desk {
    window: Window,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(id: &str, more: &Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": format!("/work/{id}") });
    session.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    session
}

impl Desk {
    fn new(sessions: &[Value]) -> Self {
        Self::with(&json!({ "t": "hello", "sessions": sessions }))
    }

    fn with(hello: &Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let mut desk = Self { window: Window::new(outbox), up, sent };
        desk.window.rt.window_focus(true);
        desk.hears(hello);
        desk.at("a");
        desk
    }

    /// Two sessions, "a" opened, and the keyboard in its box.
    fn two() -> Self {
        Self::new(&[session("a", &json!({})), session("b", &json!({}))])
    }

    /// The server speaks, and stays there.
    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.window.rt.update(|app, tx| link::news(&text).for_each(|one| app.hear(one, tx)));
        self.window.frame();
    }

    fn gone(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.window.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.window.frame();
    }

    fn at(&mut self, id: &str) {
        let id = id.to_owned();
        self.window.rt.update(|app, tx| {
            app.show(&id, tx);
            tx.focus_in(format!("s-{id}"), "message", false);
        });
        self.window.frame();
        while self.sent.try_recv().is_ok() {}
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.window.key(Key::Text(letter.to_string()), false);
        }
    }

    fn key(&mut self, key: Key) {
        self.window.key(key, false);
    }

    fn command(&mut self, letter: char) {
        self.window.rt.key(KeyEvent { key: Key::Command(letter), mods: Mods::CMD });
        self.window.frame();
    }

    fn ime(&mut self, ime: Ime) {
        self.window.rt.ime(ime);
        self.window.frame();
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.window.rt.find(key).unwrap_or_else(|| panic!("{key} is not drawn"));
        self.window.rt.pointer_down(x, y);
        self.window.rt.pointer_up(x, y);
        self.window.frame();
    }

    fn text(&self, id: &str) -> &str {
        self.window.rt.state.message_box.text(id)
    }

    /// What the server was asked by the user since the last call.
    fn sent(&self) -> Vec<Value> {
        let own = ["log", "seen", "preferences", "presence", "findPaths", "changes", "gitState", "watch"];
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).filter(|value| !own.iter().any(|own| value["t"] == *own)).collect()
    }

    fn said(&self) -> String {
        self.window.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect::<Vec<_>>().join("\n")
    }

    /// The lines of the list over the field.
    fn offered(&self) -> Vec<String> {
        fn walk(node: &Value, list: bool, lines: &mut Vec<String>) {
            let list = list || node["role"] == "list-box" && node["name"] == t().common.command_field.commands;
            if list && node["role"] == "list-box-option" {
                lines.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, list, lines));
        }
        let mut lines = vec![];
        walk(&serde_json::from_str(&self.tree()).expect("a tree"), false, &mut lines);
        lines
    }

    fn tree(&self) -> String {
        self.window.rt.accessibility_json().to_string()
    }

    /// Frames until `done`, for what comes from another thread.
    fn until(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        // far more than it takes: a debug build shrinks eight pictures for long on a loaded runner
        let end = Instant::now() + Duration::from_secs(300);
        while !done(self) {
            assert!(Instant::now() < end, "{what}: nothing came");
            std::thread::sleep(Duration::from_millis(5));
            self.window.frame();
        }
    }
}

fn message(id: &str, text: &str) -> Vec<Value> {
    vec![json!({ "t": "send", "sessionId": id, "text": text })]
}

fn said_by_the_user(id: &str, seq: u64, text: &str) -> Value {
    json!({ "t": "ev", "sessionId": id, "seq": seq, "at": 1.0, "ev": { "k": "start", "text": text } })
}

/// The words the box says are misspelled.
fn marked(desk: &Desk) -> Vec<String> {
    fn walk(node: &Value, marked: &mut Vec<String>) {
        marked.extend(node["spellingErrors"].as_array().into_iter().flatten().filter_map(|word| word.as_str().map(str::to_owned)));
        node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, marked));
    }
    let mut marked = vec![];
    walk(&serde_json::from_str(&desk.tree()).expect("a tree"), &mut marked);
    marked
}

mod typing {
    use super::*;

    #[test]
    fn a_misspelled_word_is_marked_until_it_is_replaced() {
        let _checker = rune::spell::with_test_misspelled(|text| text.match_indices("helo").map(|(at, word)| (at, at + word.len())).collect());
        let mut desk = Desk::two();
        desk.types("helo ");
        assert_eq!(marked(&desk), ["helo"]);
        desk.key(Key::Backspace);
        desk.key(Key::Backspace);
        desk.types("lo ");
        assert_eq!(desk.text("a"), "hello ");
        assert!(marked(&desk).is_empty());
    }

    #[test]
    fn without_a_system_checker_nothing_is_marked_and_the_message_goes() {
        let _checker = rune::spell::with_test_misspelled(|_| vec![]);
        let mut desk = Desk::two();
        desk.types("helo ");
        assert!(marked(&desk).is_empty());
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "helo"));
    }

    #[test]
    fn the_box_is_named_after_its_session_and_says_what_it_takes() {
        let desk = Desk::new(&[session("a", &json!({ "title": "Export" }))]);
        assert_eq!(desk.window.names("multiline-text-input"), [(t().composer.composer.field_label)("Export")]);
        assert!(desk.tree().contains(t().composer.composer.placeholder));
        let desk = Desk::new(&[session("a", &json!({ "state": "work", "steers": true }))]);
        assert!(desk.tree().contains(t().composer.composer.placeholder_busy));
        let desk = Desk::new(&[session("a", &json!({ "state": "work", "provider": "codex" }))]);
        assert!(desk.tree().contains(&(t().composer.composer.placeholder_queue)("Codex")));
    }

    #[test]
    fn an_accent_typed_straight_or_with_a_dead_key_is_sent() {
        let mut desk = Desk::two();
        desk.types("é à ");
        desk.ime(Ime::Preedit("^".into(), Some((1, 1)), vec![]));
        desk.ime(Ime::Preedit(String::new(), None, vec![]));
        desk.ime(Ime::Commit("ê".into()));
        assert_eq!(desk.text("a"), "é à ê");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "é à ê"));
        assert_eq!(desk.text("a"), "");
    }

    #[test]
    fn enter_during_a_composition_neither_sends_nor_cuts_it() {
        let mut desk = Desk::two();
        desk.ime(Ime::Preedit("にほん".into(), Some((9, 9)), vec![]));
        desk.ime(Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), Vec::<Value>::new());
        desk.ime(Ime::Commit("日本".into()));
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "日本"));
    }

    #[test]
    fn shift_enter_makes_a_line_and_pasted_lines_are_sent_as_they_are() {
        let mut desk = Desk::two();
        desk.types("one");
        desk.window.key(Key::Enter, true);
        assert_eq!(desk.text("a"), "one\n");
        desk.window.rt.paste("two\n  three\nfour");
        desk.window.frame();
        assert_eq!(desk.sent(), Vec::<Value>::new());
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "one\ntwo\n  three\nfour"));
    }

    #[test]
    fn enter_on_an_empty_box_sends_nothing() {
        let mut desk = Desk::two();
        desk.key(Key::Enter);
        desk.types("  ");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), Vec::<Value>::new());
    }

    #[test]
    fn what_claude_expects_next_shows_in_grey_and_tab_writes_it() {
        let suggesting = json!({ "suggestion": "run the tests" });
        let mut desk = Desk::with(&json!({ "t": "hello", "preferences": { "promptSuggestions": true }, "sessions": [session("a", &suggesting)] }));
        assert!(desk.tree().contains("run the tests"));
        assert_eq!(desk.text("a"), "");
        desk.key(Key::Tab);
        assert_eq!(desk.text("a"), "run the tests");
    }
}

mod drafts {
    use super::*;

    /// As the page's: the icon alone is for elsewhere.
    #[test]
    fn a_window_beside_another_still_says_its_model_and_permissions_in_words() {
        let mut desk = Desk::two();
        desk.window.rt.update(|app, tx| app.show_beside("b", tx));
        desk.window.frame();
        let width = desk.window.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("tune-a-trigger")).expect("the button").rect[2];
        assert!(width > 40.0, "{width}");
    }

    #[test]
    fn two_boxes_side_by_side_keep_their_own_draft() {
        let mut desk = Desk::two();
        desk.types("for a");
        desk.at("b");
        desk.types("for b");
        assert_eq!((desk.text("a"), desk.text("b")), ("for a", "for b"));
        desk.at("a");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "for a"));
        assert_eq!((desk.text("a"), desk.text("b")), ("", "for b"));
    }

    #[test]
    fn a_draft_is_found_again_at_the_next_start() {
        let folder = std::env::temp_dir().join(format!("snowkite-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let start = || {
            let (outbox, up, sent) = Outbox::kept();
            let mut desk = Desk { window: Window::new(outbox), up, sent };
            desk.window.rt.update(|app, _| app.remember(&folder));
            desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))] }));
            desk.at("a");
            desk
        };
        let mut desk = start();
        desk.types("half a message");
        drop(desk);
        let mut desk = start();
        assert_eq!(desk.text("a"), "half a message");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "half a message"));
        desk.hears(&said_by_the_user("a", 1, "half a message"));
        drop(desk);
        assert_eq!(start().text("a"), "", "sent: it is no draft any more");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn what_was_typed_before_the_first_session_is_added_to_its_draft() {
        let folder = std::env::temp_dir().join(format!("snowkite-early-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let start = || {
            let (outbox, up, sent) = Outbox::kept();
            let mut desk = Desk { window: Window::new(outbox), up, sent };
            desk.window.rt.update(|app, _| app.remember(&folder));
            desk
        };
        let hello = json!({ "t": "hello", "sessions": [session("a", &json!({}))] });
        let mut desk = start();
        desk.hears(&hello);
        desk.at("a");
        desk.types("saved");
        drop(desk);
        let mut desk = start();
        desk.window.rt.state.message_box.replace("", "early");
        desk.hears(&hello);
        assert_eq!(desk.text("a"), "saved\nearly");
        drop(desk);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_character_being_made_is_still_there_when_its_session_comes_back() {
        let mut desk = Desk::two();
        desk.types("cafe ");
        desk.ime(Ime::Preedit("é".into(), Some((2, 2)), vec![]));
        desk.window.rt.click("b");
        desk.window.frame();
        assert_eq!(desk.text("b"), "");
        desk.window.rt.click("a");
        desk.window.frame();
        assert_eq!(desk.text("a"), "cafe é");
    }

    #[test]
    fn a_session_removed_while_its_box_has_text_is_said() {
        let mut desk = Desk::two();
        desk.at("b");
        desk.at("a");
        desk.types("half a message");
        desk.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
        assert!(desk.window.names("status").iter().any(|said| said == super::super::REMOVED), "above the box of the other session");
        desk.at("b");
        desk.types("the other half");
        desk.hears(&json!({ "t": "forgotten", "sessionId": "b" }));
        assert!(desk.said().contains(super::super::REMOVED), "no box is left to say it");
    }
}

mod sending {
    use super::*;

    #[test]
    fn a_message_that_cannot_go_is_kept_and_said() {
        let mut desk = Desk::two();
        desk.gone();
        desk.types("kept");
        desk.key(Key::Enter);
        assert_eq!(desk.text("a"), "kept");
        assert!(desk.said().contains(t().common.notices.not_connected), "{}", desk.said());
    }

    #[test]
    fn a_message_too_long_for_the_server_is_kept_and_said() {
        let mut desk = Desk::two();
        // counted as the server does, in UTF-16 units: an emoji is two
        let long = "😀".repeat(MAX_TEXT / 2 + 1);
        desk.window.rt.paste(long.clone());
        desk.window.frame();
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), Vec::<Value>::new());
        assert_eq!(desk.text("a"), long);
        assert!(desk.said().contains(&(t().common.notices.too_long)(MAX_TEXT as f64)));
    }

    #[test]
    fn a_message_the_server_refuses_comes_back_before_what_is_typed_since() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "precious"));
        desk.types("next");
        desk.hears(&json!({ "t": "toast", "kind": "error", "text": "No such session" }));
        assert_eq!(desk.text("a"), "precious\nnext");
    }

    #[test]
    fn a_character_being_made_survives_what_comes_back() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.types("next ");
        desk.ime(Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
        desk.hears(&json!({ "t": "toast", "kind": "error", "text": "No such session" }));
        desk.ime(Ime::Commit("日本".into()));
        assert_eq!(desk.text("a"), "precious\nnext 日本");
    }

    #[test]
    fn a_message_lost_with_the_connection_comes_back() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.gone();
        assert_eq!(desk.text("a"), "precious");
    }

    /// The link leaves a server that says nothing after 45 s: what was sent to it meanwhile never arrived.
    #[test]
    fn a_message_sent_to_a_frozen_server_comes_back_when_it_is_left() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.window.rt.state.message_box.age(Duration::from_secs(45));
        desk.window.frame();
        desk.hears(&json!({ "t": "toast", "kind": "error", "text": "Something else failed" }));
        assert_eq!(desk.text("a"), "", "an error long after is not about it");
        desk.gone();
        assert_eq!(desk.text("a"), "precious");
    }

    #[test]
    fn a_message_that_never_shows_comes_back_by_itself() {
        let mut desk = Desk::two();
        desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
        desk.types("precious");
        desk.key(Key::Enter);
        desk.window.rt.state.message_box.age(Duration::from_secs(61));
        desk.window.frame();
        assert_eq!(desk.text("a"), "precious");
    }

    #[test]
    fn one_given_back_that_had_arrived_leaves_the_box_again() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.gone();
        desk.types("!");
        desk.up.store(true, Ordering::SeqCst);
        desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({ "queued": [{ "id": "q", "text": "precious" }] }))] }));
        assert_eq!(desk.text("a"), "precious!", "changed since: it is the user's");

        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.gone();
        desk.up.store(true, Ordering::SeqCst);
        desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({ "queued": [{ "id": "q", "text": "precious" }] }))] }));
        assert_eq!(desk.text("a"), "");
    }

    #[test]
    fn the_same_words_sent_twice_are_counted_twice() {
        let mut desk = Desk::two();
        desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
        for _ in 0..2 {
            desk.types("again");
            desk.key(Key::Enter);
        }
        desk.hears(&said_by_the_user("a", 1, "again"));
        desk.gone();
        assert_eq!(desk.text("a"), "again", "the second never showed");
    }

    #[test]
    fn one_that_came_back_and_is_sent_again_does_not_come_back_once_it_arrived() {
        let refused = json!({ "t": "toast", "kind": "error", "text": "No such session" });
        for lost in [None, Some(refused)] {
            let mut desk = Desk::two();
            desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
            desk.types("precious");
            desk.key(Key::Enter);
            if let Some(refused) = lost {
                desk.hears(&refused);
            } else {
                desk.gone();
                desk.up.store(true, Ordering::SeqCst);
                desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))] }));
                desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
            }
            assert_eq!(desk.text("a"), "precious");
            desk.key(Key::Enter);
            assert_eq!(desk.text("a"), "");
            desk.hears(&said_by_the_user("a", 1, "precious"));
            desk.window.rt.state.message_box.age(Duration::from_secs(61));
            desk.window.frame();
            assert_eq!(desk.text("a"), "", "it arrived");
        }
    }

    #[test]
    fn a_session_removed_before_it_shows_what_was_sent_is_said() {
        let mut desk = Desk::two();
        desk.types("precious");
        desk.key(Key::Enter);
        desk.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
        assert!(desk.said().contains(super::super::REMOVED), "{}", desk.said());
    }

    #[test]
    fn a_command_of_the_shell_and_a_question_aside_come_back_too() {
        for (typed, shows) in [
            ("!ls -la", json!({ "t": "ev", "sessionId": "a", "seq": 1, "at": 1.0, "ev": { "k": "shell", "id": "1", "command": "ls -la" } })),
            ("/btw what is it", json!({ "t": "aside", "sessionId": "a", "aside": { "question": "what is it", "answer": "", "state": "asking" } })),
        ] {
            let sends = || {
                let mut desk = Desk::two();
                desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
                desk.types(typed);
                desk.key(Key::Enter);
                assert_eq!(desk.text("a"), "");
                desk
            };
            let mut desk = sends();
            desk.gone();
            assert_eq!(desk.text("a"), typed);
            let mut desk = sends();
            desk.hears(&shows);
            desk.gone();
            assert_eq!(desk.text("a"), "", "{typed} arrived");
        }
    }

    #[test]
    fn a_message_the_session_shows_is_not_given_back() {
        let mut desk = Desk::two();
        desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [] }));
        desk.types("arrived");
        desk.key(Key::Enter);
        desk.hears(&said_by_the_user("a", 1, "arrived"));
        desk.gone();
        assert_eq!(desk.text("a"), "");
    }

    #[test]
    fn what_is_queued_is_put_aside_and_brought_back() {
        let mut desk = Desk::new(&[session("a", &json!({ "state": "work", "queued": [{ "id": "q1", "text": "first" }] }))]);
        for there in [false, true] {
            desk.click("fold-queue-a");
            desk.window.frame();
            assert_eq!(desk.window.rt.find("queue-remove-q1").is_some(), there);
        }
        desk.click("queue-now-a");
        assert_eq!(desk.sent(), [json!({ "t": "sendNow", "sessionId": "a" })]);
    }

    #[test]
    fn a_queued_message_is_sent_now_changed_or_taken_out() {
        let queued =
            json!({ "state": "work", "queued": [{ "id": "q1", "text": "first" }, { "id": "q2", "text": "second", "images": 2 }, { "id": "q3", "text": "unseen", "quiet": true }] });
        let mut desk = Desk::new(&[session("a", &queued)]);
        let words = &t().composer.composer;
        assert!(desk.tree().contains("first") && desk.tree().contains("second") && !desk.tree().contains("unseen"));
        assert!(desk.tree().contains(&(words.images)(2.0)));
        desk.types("typed");
        desk.click("queue-now-a");
        desk.click("queue-edit-q1");
        desk.click("queue-remove-q2");
        assert_eq!(
            desk.sent(),
            [
                json!({ "t": "sendNow", "sessionId": "a" }),
                json!({ "t": "unqueue", "sessionId": "a", "queueId": "q1" }),
                json!({ "t": "unqueue", "sessionId": "a", "queueId": "q2" })
            ]
        );
        assert_eq!(desk.text("a"), "first\ntyped");
    }

    #[test]
    fn a_queue_kept_after_a_failed_turn_says_so() {
        let mut desk = Desk::new(&[session("a", &json!({ "state": "wait", "turns": 1, "queued": [{ "id": "q1", "text": "first", "held": true }] }))]);
        let words = &t().composer.composer;
        assert!(desk.tree().contains(words.on_hold));
        desk.click("queue-now-a");
        assert_eq!(desk.sent(), [json!({ "t": "sendNow", "sessionId": "a" })]);
    }

    #[test]
    fn the_button_stops_the_turn_until_something_is_written() {
        let mut desk = Desk::new(&[session("a", &json!({ "state": "work" }))]);
        desk.click("send-a");
        assert_eq!(desk.sent(), [json!({ "t": "interrupt", "sessionId": "a" })]);
        desk.at("a");
        desk.types("next");
        assert!(desk.window.names("button").iter().any(|name| name == t().composer.composer.queue));
        desk.click("send-a");
        assert_eq!(desk.sent(), [json!({ "t": "send", "sessionId": "a", "text": "next", "when": "steer" })]);
    }
}

mod commands {
    use super::*;

    fn with_commands() -> Desk {
        let commands = json!([{ "name": "compact", "description": "Shorten the conversation" }, { "name": "init", "description": "Write a CLAUDE.md" }]);
        Desk::with(&json!({ "t": "hello", "commands": commands, "sessions": [session("a", &json!({})), session("b", &json!({ "name": "Ana Lou", "tags": ["front"] }))] }))
    }

    #[test]
    fn the_commands_are_chosen_by_keys() {
        let mut desk = with_commands();
        assert!(desk.offered().is_empty());
        desk.types("/");
        assert_eq!(desk.offered().len(), 8);
        desk.types("comp");
        assert!(desk.offered()[0].starts_with("/compact"), "{:?}", desk.offered());
        desk.key(Key::Tab);
        assert_eq!(desk.text("a"), "/compact ");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "/compact"));
    }

    #[test]
    fn a_command_typed_in_full_is_sent_and_escape_closes_the_list() {
        let mut desk = with_commands();
        desk.types("/compact");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("a", "/compact"));
        desk.types("/in");
        assert!(!desk.offered().is_empty());
        desk.key(Key::Escape);
        assert!(desk.offered().is_empty());
        assert_eq!(desk.text("a"), "/in");
        assert_eq!(desk.window.opened(), Some("a"), "Escape was for the list");
        desk.types("i");
        assert!(!desk.offered().is_empty());
    }

    #[test]
    fn a_command_in_the_middle_is_completed_where_it_is_and_down_goes_on() {
        let mut desk = with_commands();
        desk.types("do it with /i");
        let offered = desk.offered();
        desk.key(Key::Down);
        desk.key(Key::Enter);
        let second = offered[1].split_whitespace().next().unwrap();
        assert_eq!(desk.text("a"), format!("do it with {second} "));
        assert_eq!(desk.sent(), Vec::<Value>::new());
    }

    #[test]
    fn a_session_is_named_with_the_mouse() {
        let mut desk = with_commands();
        desk.types("ask @fro");
        assert!(desk.offered()[0].contains("Ana Lou"), "{:?}", desk.offered());
        desk.click("offer-a-0");
        assert_eq!(desk.text("a"), "ask @front ");
        desk.types("first");
        assert_eq!(desk.text("a"), "ask @front first", "the caret is after it, and the field keeps the keyboard");
    }

    #[test]
    fn a_path_with_spaces_goes_in_quotes_and_a_folder_goes_on() {
        let mut desk = with_commands();
        desk.types("read @my");
        let mut asked = Value::Null;
        for _ in 0..30 {
            desk.window.frame();
            asked = desk.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).find(|value| value["t"] == "findPaths").unwrap_or(asked);
        }
        assert_eq!((&asked["query"], &asked["sessionId"]), (&json!("my"), &json!("a")));
        let answer = json!([{ "path": "my docs", "folder": true }, { "path": "docs/my notes.txt", "folder": false }]);
        desk.hears(&json!({ "t": "paths", "id": asked["id"], "query": "my", "paths": answer }));
        assert_eq!(desk.offered().len(), 2, "{:?}", desk.offered());
        desk.key(Key::Enter);
        assert_eq!(desk.text("a"), "read @\"my docs/\"");
        desk.types("x");
        assert_eq!(desk.text("a"), "read @\"my docs/x\"", "typed on into it");
        desk.key(Key::Backspace);
        desk.window.rt.update(|app, _| app.message_box.replace("a", "read @my"));
        desk.window.frame();
        desk.key(Key::Down);
        desk.key(Key::Tab);
        assert_eq!(desk.text("a"), "read @\"docs/my notes.txt\" ");
    }

    #[test]
    fn what_snowkite_does_itself_is_not_sent_as_a_message() {
        let mut desk = with_commands();
        for (typed, asked) in [
            ("/rename Export", json!({ "t": "rename", "sessionId": "a", "name": "Export" })),
            ("/tag front, back", json!({ "t": "tags", "sessionId": "a", "tags": ["front", "back"] })),
            ("/btw what is it", json!({ "t": "aside", "sessionId": "a", "question": "what is it" })),
            ("/model opus", json!({ "t": "tune", "sessionId": "a", "model": "opus" })),
            ("/stop", json!({ "t": "interrupt", "sessionId": "a" })),
            ("!ls -la", json!({ "t": "shell", "sessionId": "a", "command": "ls -la" })),
        ] {
            desk.types(typed);
            if !desk.offered().is_empty() {
                desk.key(Key::Escape);
            }
            desk.key(Key::Enter);
            assert_eq!(desk.sent(), [asked], "{typed}");
            assert_eq!(desk.text("a"), "", "{typed}");
        }
        desk.types("/rename");
        desk.key(Key::Enter);
        assert_eq!((desk.sent(), desk.text("a")), (vec![], "/rename"), "alone, it stays typed");
    }

    #[test]
    fn copy_says_what_it_did_in_the_field() {
        let mut desk = with_commands();
        desk.types("/copy");
        desk.key(Key::Enter);
        assert!(desk.tree().contains(t().composer.composer.nothing_to_copy));
        desk.hears(&json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 1.0, "ev": { "k": "say", "who": "chef", "text": "the answer" } }] }));
        desk.types("/copy");
        desk.key(Key::Enter);
        assert!(desk.tree().contains(t().composer.composer.copied));
    }

    #[test]
    fn select_all_and_undo_are_the_fields_own() {
        let mut desk = with_commands();
        desk.types("one two");
        desk.command('a');
        desk.types("x");
        assert_eq!(desk.text("a"), "x");
        desk.command('z');
        assert_eq!(desk.text("a"), "one two");
    }
}

mod files {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        // no two pixels alike, so that it stays heavy
        let mut seed = 1u32;
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [r, g, b, _] = seed.to_be_bytes();
                [r, g, b, 255]
            })
            .collect();
        ClipboardImage::from_rgba(width, height, &rgba).expect("a picture").png().to_vec()
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("snowkite-box-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn waiting(desk: &Desk) -> usize {
        desk.window.names("button").iter().filter(|name| name.starts_with(&(t().composer.attachments.remove_label)(""))).count()
    }

    #[test]
    fn a_pasted_picture_goes_with_the_message() {
        let mut desk = Desk::two();
        let bytes = png(40, 30);
        desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_png(bytes.clone()).unwrap()));
        desk.window.frame();
        desk.until("the picture", |desk| waiting(desk) == 1);
        desk.types("look");
        desk.key(Key::Enter);
        let sent = desk.sent();
        use base64::Engine;
        assert_eq!(sent[0]["images"], json!([{ "mediaType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(&bytes) }]));
        assert_eq!((waiting(&desk), sent[0]["text"].as_str()), (0, Some("look")));
        // it comes back with its words
        desk.gone();
        assert_eq!((waiting(&desk), desk.text("a")), (1, "look"));
    }

    #[test]
    fn a_large_picture_is_shrunk_under_what_the_server_takes() {
        use base64::Engine;
        let folder = folder("large");
        let file = folder.join("large photo é.png");
        std::fs::write(&file, png(2000, 1600)).unwrap();
        let mut desk = Desk::two();
        let at = desk.window.rt.find("s-a/composer/scroll/message");
        desk.window.rt.drag_files(vec![file.clone()], at);
        desk.window.frame();
        assert!(desk.tree().contains(t().composer.attachments.drop), "it says where to drop");
        desk.window.rt.drag_files_leave();
        desk.window.frame();
        assert!(!desk.tree().contains(t().composer.attachments.drop));
        desk.window.rt.drop_files(vec![file], at);
        desk.window.frame();
        desk.until("the picture", |desk| waiting(desk) == 1);
        desk.key(Key::Enter);
        let sent = desk.sent();
        let data = base64::engine::general_purpose::STANDARD.decode(sent[0]["images"][0]["data"].as_str().unwrap()).unwrap();
        let picture = ClipboardImage::from_png(data.clone()).expect("a png");
        assert!(picture.size().0 <= 1568 && data.len() <= 5 << 20, "{:?} {}", picture.size(), data.len());
        assert_eq!(sent[0]["text"], "", "a picture alone is a message");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_of_50_mb_chosen_is_waited_for() {
        let folder = folder("heavy");
        let file = folder.join("my notes é.bin");
        std::fs::File::create(&file).unwrap().set_len(50 << 20).unwrap();
        let (link, uploads, answers) = takes_uploads("200 OK");
        let mut desk = Desk::two();
        desk.window.rt.state.link = Some(link);
        desk.types("read this");
        desk.click("add-a-trigger");
        desk.click("add-a-files");
        assert!(desk.window.rt.file_dialog_multiple());
        desk.window.rt.resolve_file_dialog(Some(file)).unwrap();
        desk.window.frame();
        desk.window.rt.update(|_, tx| tx.focus_in("s-a", "message", false));
        desk.window.frame();
        let (asked, size) = uploads.recv().unwrap();
        assert!(asked.starts_with("POST /upload?name=my%20notes%20%C3%A9.bin ") && size == 50 << 20, "{asked} {size}");
        desk.key(Key::Enter);
        assert_eq!((desk.sent(), desk.text("a")), (vec![], "read this"), "the message waits for its file");
        answers.store(true, Ordering::SeqCst);
        desk.until("the file", |desk| waiting(desk) == 1);
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), [json!({ "t": "send", "sessionId": "a", "text": "read this", "files": ["up-1"] })]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_the_server_does_not_take_is_said_and_the_words_stay() {
        let folder = folder("refused");
        let file = folder.join("notes.txt");
        std::fs::write(&file, "made up").unwrap();
        let (link, _uploads, answers) = takes_uploads("500 Internal Server Error");
        answers.store(true, Ordering::SeqCst);
        let mut desk = Desk::two();
        desk.window.rt.state.link = Some(link);
        desk.types("read this");
        desk.window.rt.paste_content(ClipboardContent::new("notes.txt").with_files([file]));
        desk.window.frame();
        let why = (t().composer.attachments.unreadable)("notes.txt");
        desk.until("why", |desk| desk.said().contains(&why));
        assert_eq!((waiting(&desk), desk.text("a")), (0, "read this"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_taken_off_does_not_go_and_a_ninth_picture_is_refused() {
        let mut desk = Desk::two();
        let picture = || ClipboardContent::default().with_image(ClipboardImage::from_png(png(4, 4)).unwrap());
        for _ in 0..9 {
            desk.window.rt.paste_content(picture());
            desk.window.frame();
        }
        assert!(desk.said().contains(&(t().composer.attachments.too_many)(8.0)));
        desk.until("the pictures", |desk| waiting(desk) == 8);
        let first = desk.window.rt.state.message_box.files("a")[0];
        desk.click(&format!("file-off-{first}"));
        assert_eq!(waiting(&desk), 7);
        desk.at("a");
        desk.types("x");
        desk.key(Key::Enter);
        assert_eq!(desk.sent()[0]["images"].as_array().unwrap().len(), 7);
    }

    #[test]
    fn more_files_than_a_message_takes_are_said_and_stay() {
        let mut desk = Desk::two();
        let fill = |desk: &mut Desk, most: usize| {
            while desk.window.rt.state.message_box.files("a").len() < most {
                let before = desk.window.rt.state.message_box.files("a").len();
                desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_png(png(4, 4)).unwrap()));
                desk.window.frame();
                desk.until("a picture", |desk| desk.window.rt.state.message_box.files("a").len() > before);
            }
        };
        fill(&mut desk, 8);
        desk.types("first");
        desk.key(Key::Enter);
        desk.sent();
        fill(&mut desk, 1);
        desk.gone();
        assert_eq!(waiting(&desk), 9);
        desk.up.store(true, Ordering::SeqCst);
        desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))] }));
        desk.at("a");
        desk.key(Key::Enter);
        assert_eq!((desk.sent(), waiting(&desk), desk.text("a")), (vec![], 9, "first"), "the server would drop it without a word");
        assert!(desk.said().contains(&(t().composer.attachments.too_many)(8.0)));
    }

    /// The server closes the line on a message over 32 MB (`PAGE_MESSAGE`, server/src/web/http/upgrade.rs).
    #[test]
    fn eight_heavy_pictures_fit_in_one_message() {
        let folder = folder("eight");
        let mut desk = Desk::two();
        let heavy = png(1200, 1200);
        assert!(heavy.len() > 4_000_000);
        let files: Vec<PathBuf> = (0..8).map(|n| folder.join(format!("{n}.png"))).collect();
        files.iter().for_each(|file| std::fs::write(file, &heavy).unwrap());
        let at = desk.window.rt.find("s-a/composer/scroll/message");
        desk.window.rt.drop_files(files, at);
        desk.window.frame();
        desk.until("the pictures", |desk| waiting(desk) == 8);
        desk.types("look");
        desk.key(Key::Enter);
        let sent = desk.sent();
        assert_eq!(sent[0]["images"].as_array().unwrap().len(), 8);
        // the longest text beside them, in the heaviest characters
        assert!(sent[0].to_string().len() + MAX_TEXT * 6 < 32_000_000, "{}", sent[0].to_string().len());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_held_as_the_window_quits_is_in_the_box_at_the_next_start() {
        let folder = folder("quit");
        let file = folder.join("notes.txt");
        std::fs::write(&file, "made up").unwrap();
        let start = |log: &[Value]| {
            let (link, _uploads, answers) = takes_uploads("200 OK");
            answers.store(true, Ordering::SeqCst);
            let (outbox, up, sent) = Outbox::kept();
            let mut desk = Desk { window: Window::new(outbox), up, sent };
            desk.window.rt.state.link = Some(link);
            desk.window.rt.update(|app, _| app.remember(&folder));
            desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))] }));
            desk.at("a");
            desk.hears(&json!({ "t": "log", "sessionId": "a", "events": log }));
            desk
        };
        let mut desk = start(&[]);
        desk.window.rt.paste_content(ClipboardContent::default().with_files([file]));
        desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_png(png(4, 4)).unwrap()));
        desk.window.frame();
        desk.until("the files", |desk| waiting(desk) == 2);
        desk.types("precious");
        desk.key(Key::Enter);
        desk.types("next");
        assert_eq!((desk.sent().len(), desk.text("a")), (1, "next"));
        drop(desk);

        let mut desk = start(&[]);
        assert_eq!(desk.text("a"), "precious\nnext");
        desk.until("the files", |desk| waiting(desk) == 2);
        drop(desk);

        let desk = start(&[json!({ "seq": 1, "at": 1.0, "ev": { "k": "start", "text": "precious" } })]);
        assert_eq!((desk.text("a"), waiting(&desk)), ("next", 0), "it had arrived");
        drop(desk);
        assert_eq!(start(&[]).text("a"), "next", "told once");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_held_outlives_a_start_without_a_server_and_a_session_removed_meanwhile_is_said() {
        let folder = folder("no-server");
        let start = || {
            let (outbox, up, sent) = Outbox::kept();
            let mut desk = Desk { window: Window::new(outbox), up, sent };
            desk.window.rt.update(|app, _| app.remember(&folder));
            desk
        };
        let hello = |id: &str| json!({ "t": "hello", "sessions": [session(id, &json!({}))] });
        let mut desk = start();
        desk.hears(&hello("a"));
        desk.at("a");
        desk.types("precious");
        desk.key(Key::Enter);
        drop(desk);

        let mut desk = start();
        desk.gone();
        drop(desk);

        let mut desk = start();
        desk.gone();
        desk.up.store(true, Ordering::SeqCst);
        desk.hears(&hello("a"));
        assert_eq!(desk.text("a"), "precious");
        drop(desk);

        let mut desk = start();
        desk.hears(&hello("b"));
        assert!(desk.said().contains(super::super::REMOVED), "{}", desk.said());
        drop(desk);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_machine_closed_for_a_while_loses_nothing_and_doubles_nothing() {
        let there = "ab12cd34_s";
        for refused in [false, true] {
            let mut desk = Desk::two();
            let listed = |state: &str| json!({ "t": "machines", "machines": [{ "id": "ab12cd34", "name": "Studio", "state": state }] });
            let theirs = json!({ "t": "machine", "id": "ab12cd34", "sessions": [session(there, &json!({ "machine": "ab12cd34" }))], "hello": {} });
            desk.hears(&listed("online"));
            desk.hears(&theirs);
            desk.at(there);
            desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_png(png(4, 4)).unwrap()));
            desk.window.frame();
            desk.until("the picture", |desk| waiting(desk) == 1);
            desk.types("precious");
            desk.key(Key::Enter);
            assert_eq!((desk.sent().len(), desk.text(there)), (1, ""));
            if refused {
                desk.hears(&json!({ "t": "toast", "kind": "error", "text": "Not now" }));
                assert_eq!(desk.text(there), "precious");
            }
            desk.at("a");
            desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.close(there)));
            desk.window.frame();
            desk.hears(&listed("revoked"));
            desk.hears(&listed("online"));
            desk.hears(&theirs);
            assert_eq!(desk.text(there), "precious");
            desk.until("the picture", |desk| !desk.window.rt.state.message_box.drafts[there].files.preparing());
            assert_eq!(desk.window.rt.state.message_box.files(there).len(), 1, "refused: {refused}");
        }
    }

    #[test]
    fn a_file_put_back_on_a_machine_stays_there_when_another_is_added() {
        let folder = folder("stays");
        let added = folder.join("new.txt");
        std::fs::write(&added, "made up").unwrap();
        let id = "ab12cd34_s";
        let (link, uploads, answers) = takes_uploads("200 OK");
        answers.store(true, Ordering::SeqCst);
        let mut desk = Desk::new(&[session("a", &json!({}))]);
        let studio = json!({ "id": "ab12cd34", "name": "studio", "address": "studio.example.ts.net", "state": "online", "sessions": [] });
        desk.hears(&json!({ "t": "hello", "sessions": [session("a", &json!({}))], "machines": [studio] }));
        desk.hears(&json!({ "t": "machine", "id": "ab12cd34", "sessions": [session(id, &json!({ "machine": "ab12cd34" }))], "hello": {} }));
        desk.window.rt.state.link = Some(link);
        let kept = json!({ "name": "old.txt", "upload": "up-0", "path": folder.join("gone.txt") });
        desk.window.rt.state.message_box.draft(id).files.restore(vec![kept], None);
        desk.at(id);
        desk.window.rt.drop_files(vec![added], desk.window.rt.find(&format!("s-{id}/composer/scroll/message")));
        let (end, mut sent) = (Instant::now() + Duration::from_secs(10), 0);
        while sent == 0 || desk.window.rt.state.message_box.draft(id).files.preparing() {
            assert!(Instant::now() < end, "the file added never arrived");
            desk.window.frame();
            sent += uploads.try_iter().count();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(desk.window.rt.state.message_box.draft(id).files.sent().1, ["up-0", "up-1"]);
        assert_eq!(sent + uploads.try_iter().count(), 1, "the file put back is not sent again");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn each_session_keeps_its_own_files() {
        let mut desk = Desk::two();
        desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_png(png(4, 4)).unwrap()));
        desk.window.frame();
        desk.until("the picture", |desk| waiting(desk) == 1);
        desk.at("b");
        desk.types("no picture");
        desk.key(Key::Enter);
        assert_eq!(desk.sent(), message("b", "no picture"));
        assert_eq!(waiting(&desk), 1);
    }
}

mod speed {
    use super::*;

    /// Run by hand, in a release build: `cargo test --release -p snowkite-rune typing_stays_quick -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, for a release build"]
    fn typing_stays_quick_while_eight_sessions_write() {
        let ids: Vec<String> = (0..8).map(|n| if n == 0 { "a".to_owned() } else { format!("s{n}") }).collect();
        let mut desk = Desk::new(&ids.iter().map(|id| session(id, &json!({ "state": "work" }))).collect::<Vec<_>>());
        for id in &ids {
            let events: Vec<Value> =
                (1..200).map(|seq| json!({ "seq": seq, "at": 1.0, "ev": { "k": "say", "who": "chef", "text": "a sentence of **some** length ".repeat(8) } })).collect();
            desk.hears(&json!({ "t": "log", "sessionId": id, "events": events }));
        }
        let phrase: Vec<char> = "a phrase typed for @s3 while the others write, é and all, ".chars().collect();
        // the best of five for each key: what else this computer does is not the window's
        let mut took = vec![Duration::MAX; phrase.len()];
        for (turn, letter) in phrase.iter().cycle().take(phrase.len() * 5).enumerate() {
            let from = Instant::now();
            for id in &ids {
                let text = json!({ "t": "partial", "sessionId": id, "who": "chef", "text": "words ".repeat(turn + 1) }).to_string();
                desk.window.rt.update(|app, tx| link::news(&text).for_each(|one| app.hear(one, tx)));
            }
            desk.window.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
            desk.window.rt.frame(1.0 / 60.0);
            let best = &mut took[turn % phrase.len()];
            *best = (*best).min(from.elapsed());
        }
        took.sort();
        let p95 = took[took.len() * 95 / 100];
        println!("p50 {:?} p95 {p95:?} max {:?}", took[took.len() / 2], took[took.len() - 1]);
        assert!(p95 < Duration::from_millis(25), "{p95:?}");
    }
}

#[test]
fn text_selected_in_the_box_with_the_pointer_is_copied_when_the_setting_says_so() {
    let mut desk = Desk::two();
    desk.types("copy these words");
    let clipboard = rune::clipboard::memory();
    desk.window.rt.use_clipboard(&clipboard);
    let drag = |desk: &mut Desk| {
        let [x, y, w, h] = desk.window.rt.presented("s-a/composer/scroll/message").expect("the field").0;
        let (from, to, at) = (x + 1.0, x + w - 2.0, y + h / 2.0);
        desk.window.rt.pointer_down(from, at);
        desk.window.frame();
        desk.window.rt.pointer_move(to, at);
        desk.window.frame();
        desk.window.rt.pointer_up(to, at);
        desk.window.frame();
    };
    drag(&mut desk);
    assert!(clipboard.text().is_none(), "the setting is off");
    desk.hears(&json!({ "t": "preferences", "preferences": { "copyOnSelect": true } }));
    // a press on what is selected would carry it: elsewhere in the field first
    desk.click("s-a/composer/scroll/message");
    drag(&mut desk);
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("copy these words"));
}

mod room {
    use futures::channel::mpsc::unbounded;
    use rune::Env;

    use super::*;
    use crate::screens::questions::tests::pass;
    use crate::{Snowkite, app};

    impl Desk {
        /// `Desk::new` in a window of this size.
        fn sized(size: (f32, f32), sessions: &[Value]) -> Self {
            let (outbox, up, sent) = Outbox::kept();
            let (_, news) = unbounded();
            let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
            rt.frame(0.0);
            let mut desk = Self { window: Window { rt }, up, sent };
            desk.window.rt.window_focus(true);
            desk.hears(&json!({ "t": "hello", "sessions": sessions }));
            desk.at("a");
            desk
        }

        fn shown(&self, key: &str) -> [f32; 4] {
            self.window.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
        }

        fn height_of(mut self, words: &str) -> f32 {
            self.window.rt.paste(words);
            self.window.frame();
            self.window.frame();
            self.shown("composer")[3]
        }
    }

    fn inside([x, y, w, h]: [f32; 4], [left, top, width, height]: [f32; 4]) -> bool {
        x >= left - 0.5 && y >= top - 0.5 && x + w <= left + width + 0.5 && y + h <= top + height + 0.5
    }

    #[test]
    fn a_word_longer_than_the_line_wraps_and_the_field_grows_to_its_most() {
        let lines = |words: &str| Desk::two().height_of(words);
        let one = lines("x");
        let most = lines(&"x\n".repeat(12));
        assert!(most > one + 60.0, "{one} {most}");
        assert_eq!(lines(&"x".repeat(600)), most);
        let mut desk = Desk::two();
        desk.window.rt.paste("x".repeat(600));
        desk.window.frame();
        desk.window.frame();
        // the field has scrolled to its end, where the caret is: the last line is in what shows
        let [words, shown] = ["message", "scroll"].map(|key| desk.shown(key));
        assert!(words[3] > shown[3], "{words:?} in {shown:?}");
        assert!((words[1] + words[3] - shown[1] - shown[3]).abs() < 1.0, "{words:?} in {shown:?}");
    }

    #[test]
    fn ordinary_words_still_break_at_spaces() {
        // each word takes more than half a line, so that no two share one: broken anywhere they would take fewer
        let word = "m".repeat(50);
        let lines = |words: &str| Desk::two().height_of(words);
        assert_eq!(lines(&[word.as_str(); 4].join(" ")), lines(&[word.as_str(); 4].join("\n")));
    }

    /// A plan to approve, with why it is asked and what "always" would allow: the tallest of the cards.
    fn long_card() -> Value {
        let plan = (1..15).map(|step| format!("- step {step} of the plan, with a few words")).collect::<Vec<_>>().join("\n");
        let ask = json!({ "requestId": "r1", "who": "chef", "tool": "ExitPlanMode", "detail": format!("# Plan\n\n{plan}"), "canAlways": true,
            "reason": "It needs your yes before it starts.", "cause": "A rule of the folder asks before a plan starts, and this line is long enough to wrap once.",
            "always": ["Bash(npm test:*)", "Bash(npm run build:*)"] });
        session("a", &json!({ "state": "perm", "permissions": [ask] }))
    }

    #[test]
    fn a_tall_card_over_a_short_pane_leaves_the_field_and_the_button_and_scrolls() {
        let mut desk = Desk::sized((900.0, 321.0), &[long_card()]);
        pass(0.5);
        desk.window.frame();
        let pane = desk.shown("s-a");
        assert!(pane[3] <= 285.0, "{pane:?}");
        for key in ["composer", "send-a"] {
            let rect = desk.shown(key);
            assert!(inside(rect, pane), "{key} {rect:?} in {pane:?}");
        }
        // the wheel stays at one place on the card, as a hand does
        let [x, y, ..] = desk.shown("dock-asked");
        for _ in 0..3 {
            desk.window.rt.wheel_xy(x + 6.0, y + 20.0, 0.0, -2000.0);
            desk.window.frame();
            desk.window.frame();
        }
        let [allow, field] = ["ask-a-allow", "composer"].map(|key| desk.shown(key));
        assert!(inside(allow, pane) && allow[1] + allow[3] <= field[1], "{allow:?} over {field:?}");
        desk.click("ask-a-allow");
        assert_eq!(desk.sent().iter().map(|sent| sent["decision"].clone()).collect::<Vec<_>>(), ["allow"]);
    }

    #[test]
    fn a_tall_pane_shows_the_whole_card_without_scrolling() {
        let desk = Desk::sized((900.0, 1400.0), &[long_card()]);
        assert!(inside(desk.shown("ask-a-allow"), desk.shown("request-r1")));
    }
}

#[test]
fn a_press_that_gives_the_keyboard_selects_nothing_though_the_hand_shakes() {
    let mut desk = Desk::two();
    desk.hears(&json!({ "t": "preferences", "preferences": { "copyOnSelect": true } }));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("kept");
    desk.window.rt.use_clipboard(&clipboard);
    let long = (0..30).map(|line| format!("line {line} of the message")).collect::<Vec<_>>().join("\n");
    desk.window.rt.update(|app, _| app.message_box.draft("a").edit = rune::TextEdit::new(&long));
    desk.window.frame();
    let [x, y, _, h] = desk.window.rt.presented("s-a/composer/scroll").expect("the field").0;
    let at = (x + 60.0, y + h / 2.0);
    let edit = |desk: &Desk| desk.window.rt.state.message_box.drafts["a"].edit.selected().to_owned();
    let press = |desk: &mut Desk, to: (f32, f32)| {
        desk.window.rt.update(|_, tx| tx.blur());
        desk.window.frame();
        desk.window.rt.pointer_move(at.0, at.1);
        desk.window.rt.pointer_down(at.0, at.1);
        desk.window.frame();
        desk.window.rt.pointer_move(to.0, to.1);
        desk.window.frame();
        desk.window.rt.pointer_up(to.0, to.1);
        desk.window.frame();
    };
    for (x, y) in [(6.0, 0.0), (0.0, 7.0), (-5.0, -5.0)] {
        press(&mut desk, (at.0 + x, at.1 + y));
        assert_eq!(edit(&desk), "", "a hand that shakes is not a drag");
        assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("kept"));
    }
    press(&mut desk, (at.0 + 400.0, at.1 - 300.0));
    assert!(!edit(&desk).is_empty(), "one drag, straight out of the field");
    assert_ne!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("kept"));
}

#[test]
fn a_click_on_what_is_selected_copies_nothing_and_a_double_click_copies_its_word() {
    let mut desk = Desk::two();
    desk.hears(&json!({ "t": "preferences", "preferences": { "copyOnSelect": true } }));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("kept");
    desk.window.rt.use_clipboard(&clipboard);
    desk.types("copy these words");
    desk.command('a');
    desk.click("s-a/composer/scroll/message");
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("kept"));
    let [x, y, _, h] = desk.window.rt.presented("s-a/composer/scroll/message").expect("the field").0;
    for _ in 0..60 {
        desk.window.rt.frame(1.0 / 60.0);
    }
    for _ in 0..2 {
        desk.window.rt.pointer_down(x + 10.0, y + h / 2.0);
        desk.window.rt.pointer_up(x + 10.0, y + h / 2.0);
        desk.window.frame();
    }
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("copy"));
}
