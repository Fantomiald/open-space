//! Dictation beyond the message box: a new session, the answer of a question in its session and in the card of the list,
//! the room of a pipeline, a session in its own window; and the shortcut (`toggleDictation` of useDictation.ts).

use super::*;
use crate::screens::questions;

const CARD: &str = "row-card";

fn asks(request: &str, headers: &[&str]) -> Value {
    let one = |header: &&str| json!({ "question": format!("{header}?"), "header": header, "options": [{ "label": "Red", "description": "" }, { "label": "Blue", "description": "" }], "multiSelect": false });
    json!([{ "requestId": request, "who": "chef", "tool": "AskUserQuestion", "detail": "", "canAlways": false, "questions": headers.iter().map(one).collect::<Vec<_>>() }])
}

fn session(id: &str, permissions: &Value) -> Value {
    let state = if permissions.as_array().is_some_and(Vec::is_empty) { "wait" } else { "perm" };
    json!({ "id": id, "name": id, "title": null, "state": state, "turns": 1, "lastSeq": 1, "permissions": permissions })
}

/// "a" is open, "b" is only in the list; both ask what is given.
fn asked(a: &Value, b: &Value) -> Desk {
    greeted(&json!({ "t": "hello", "sessions": [session("a", a), session("b", b)] }))
}

fn greeted(hello: &Value) -> Desk {
    let mut desk = whole((1400.0, 900.0), READY);
    desk.hears(hello);
    desk.pass(0.3);
    desk.answers();
    desk
}

/// No session at all: the window starts one.
fn launcher() -> Desk {
    greeted(&json!({ "t": "hello", "sessions": [] }))
}

/// The key of the answer of one's own to this question of the request `q1`.
fn own(id: &str, at: usize) -> String {
    format!("ask-{id}-other-q1-{at}")
}

impl Desk {
    /// The buttons of a request answer once it could be read, on the clock of their own.
    fn answers(&mut self) {
        for _ in 0..50 {
            questions::tests::pass(0.01);
            self.frame();
        }
    }

    fn starts(&mut self, field: &str) {
        self.click(&format!("dictate-{field}"));
        self.until(|_| device::any_open());
        self.pass(0.05);
    }

    fn shortcut(&mut self) {
        self.press(Key::Command('d'), Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE });
    }

    fn listens(&mut self) {
        self.until(|_| device::any_open());
        self.pass(0.05);
    }

    /// Said for a second, then written.
    fn says(&mut self, field: &str, words: &str) {
        self.pass(1.0);
        self.key(Key::Enter);
        self.sound().says(words);
        self.ends(field);
    }

    fn ends(&mut self, field: &str) {
        self.until(|desk| !busy(&desk.rt.state, field));
        self.pass(0.1);
        assert!(!device::any_open(), "the microphone is left open");
    }

    fn answer(&self, id: &str, at: usize) -> String {
        questions::tests::own_answer(&self.rt.state, id, at)
    }

    fn launching(&self) -> &str {
        &crate::screens::new_session::field(&self.rt.state).text
    }

    fn asks_nothing(&mut self, id: &str) {
        self.hears(&json!({ "t": "session", "session": session(id, &json!([])) }));
        self.pass(0.2);
    }

    /// The card of "b" beside its row of the list, its buttons answering.
    fn card(&mut self) {
        let (x, y) = self.at("b");
        self.rt.pointer_move(x, y);
        self.pass(1.0);
        self.answers();
        assert!(self.carded(), "no card");
    }

    fn carded(&self) -> bool {
        self.rt.elements().iter().any(|one| !one.exiting && one.key.as_deref() == Some(CARD))
    }
}

fn kinds(left: &Receiver<String>, kind: &str) -> Vec<Value> {
    left.try_iter().map(|message| serde_json::from_str::<Value>(&message).unwrap()).filter(|message| message["t"] == kind).collect()
}

#[test]
fn a_new_session_is_dictated_then_started() {
    let mut desk = launcher();
    desk.click("launcher-field");
    desk.types("Fix");
    desk.starts(LAUNCHER_DRAFT);
    assert!(desk.rt.find("launcher-add-trigger").is_some());
    assert!(desk.rt.find("launcher-send").is_none() && desk.rt.find("launcher-tune-trigger").is_none(), "the others make room for the wave");
    desk.says(LAUNCHER_DRAFT, "the shop");
    assert_eq!(desk.launching(), "Fix the shop");
    assert_eq!(desk.rt.state.state.store.drafts().read(LAUNCHER_DRAFT), "Fix the shop", "found again at the next start");
    assert!(desk.focused().ends_with("launcher-field") && desk.rt.find("launcher-send").is_some());
    // given up: what was typed stays
    desk.starts(LAUNCHER_DRAFT);
    desk.speak(5.0);
    desk.sound().says("tomorrow");
    desk.until(|desk| desk.launching() == "Fix the shop tomorrow");
    desk.key(Key::Escape);
    desk.ends(LAUNCHER_DRAFT);
    assert_eq!(desk.launching(), "Fix the shop");
    assert!(desk.has(t().composer.composer.dictation_cancelled), "said over the field");
}

#[test]
fn a_new_session_is_started_by_mod_enter_with_the_words() {
    let mut desk = greeted(&json!({ "t": "hello", "sessions": [], "roots": ["/work"], "claude": { "found": true } }));
    let left = desk.leaving();
    desk.starts(LAUNCHER_DRAFT);
    desk.pass(1.0);
    desk.press(Key::Enter, mod_enter());
    desk.sound().says("Fix the shop");
    desk.ends(LAUNCHER_DRAFT);
    let created = kinds(&left, "create");
    assert!(created.len() == 1 && created[0].to_string().contains("Fix the shop"), "{created:?}");
}

#[test]
fn a_new_session_left_in_the_middle_keeps_the_words() {
    let mut desk = asked(&json!([]), &json!([]));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(Default::default()))));
    desk.pass(0.3);
    desk.starts(LAUNCHER_DRAFT);
    desk.pass(1.0);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.close_launcher()));
    desk.pass(0.5);
    assert!(!device::any_open());
    desk.sound().says("later");
    desk.ends(LAUNCHER_DRAFT);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(Default::default()))));
    desk.pass(0.3);
    assert_eq!(desk.launching(), "later");
}

#[test]
fn an_answer_is_dictated_then_sent() {
    let mut desk = asked(&asks("q1", &["Colour"]), &json!([]));
    let left = desk.leaving();
    desk.starts(&own("a", 0));
    desk.says(&own("a", 0), "Green");
    assert_eq!(desk.answer("a", 0), "Green");
    assert!(desk.focused().ends_with("ask-a-other"), "{}", desk.focused());
    assert_eq!(desk.text(), "", "the message box has none of it");
    assert!(kinds(&left, "reply").is_empty());
    // Answer, pressed while it listens, waits for the words
    desk.starts(&own("a", 0));
    desk.pass(1.0);
    desk.click("ask-a-send");
    assert!(desk.has(t().composer.composer.transcribing_to_send));
    let waiting = kinds(&left, "reply");
    assert!(waiting.is_empty(), "{waiting:?}");
    desk.sound().says("or teal");
    desk.ends(&own("a", 0));
    let sent = kinds(&left, "reply");
    assert!(sent.len() == 1 && sent[0].to_string().contains("Green or teal"), "{sent:?}");
}

#[test]
fn a_server_gone_during_an_answer_keeps_what_was_said() {
    let mut desk = asked(&asks("q1", &["Colour"]), &json!([]));
    let left = desk.leaving();
    desk.starts(&own("a", 0));
    desk.pass(1.0);
    let link = desk.rt.state.link.take();
    desk.click(&format!("dictate-send-{}", own("a", 0)));
    desk.ends(&own("a", 0));
    assert!(desk.has(t().composer.composer.dictation_failed));
    assert!(kinds(&left, "reply").is_empty(), "nothing goes by itself");
    desk.rt.state.link = link;
    desk.click(&format!("dictate-retry-{}", own("a", 0)));
    desk.sound().says("Green");
    desk.ends(&own("a", 0));
    assert_eq!(desk.answer("a", 0), "Green");
    assert!(kinds(&left, "reply").is_empty(), "nor once it is back");
}

#[test]
fn a_choice_picked_cancels_the_answer_being_said() {
    let mut desk = asked(&asks("q1", &["Colour", "Size"]), &json!([]));
    desk.starts(&own("a", 0));
    desk.speak(5.0);
    desk.sound().says("Green");
    desk.until(|desk| desk.answer("a", 0) == "Green");
    desk.click("ask-a-option-0");
    desk.ends(&own("a", 0));
    assert_eq!(desk.answer("a", 0), "");
    desk.answers();
    assert!(desk.has("Size?"), "the next question comes");
}

#[test]
fn a_question_left_for_another_keeps_its_own_words() {
    let mut desk = asked(&asks("q1", &["Colour", "Size"]), &json!([]));
    desk.starts(&own("a", 0));
    desk.pass(1.0);
    desk.click("ask-a-tab-1");
    assert!(!device::any_open(), "the first one is left");
    desk.sound().says("Green");
    desk.ends(&own("a", 0));
    assert_eq!([desk.answer("a", 0), desk.answer("a", 1)], ["Green", ""]);
}

#[test]
fn a_session_left_in_the_middle_keeps_the_answer_for_its_question() {
    let mut desk = asked(&asks("q1", &["Colour"]), &json!([]));
    desk.starts(&own("a", 0));
    desk.pass(1.0);
    // beside another it is still seen; behind it, it is not
    desk.rt.update(|app, tx| app.show("b", tx));
    desk.pass(0.3);
    assert!(device::any_open());
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.zoom(Some("b"))));
    desk.pass(0.3);
    assert!(!device::any_open());
    desk.sound().says("Green");
    desk.ends(&own("a", 0));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.zoom(None)));
    desk.pass(0.3);
    assert_eq!(desk.answer("a", 0), "Green");
    assert_eq!(desk.text(), "");
}

/// The sessions stay behind a page, as they were: nothing listens there.
#[test]
fn a_page_over_the_sessions_ends_it_and_the_words_are_in_the_field_once_back() {
    let mut desk = asked(&json!([]), &json!([]));
    let settings = |desk: &mut Desk, on: bool| {
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(on, None, None)));
        desk.pass(0.3);
    };
    let dashboards = |desk: &mut Desk, on: bool| {
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_view(if on { View::Dashboards } else { View::Focus })));
        desk.pass(0.3);
    };
    for (page, words) in [(&settings as &dyn Fn(&mut Desk, bool), "un"), (&dashboards, "un deux")] {
        desk.dictate();
        desk.pass(1.0);
        page(&mut desk, true);
        assert!(!device::any_open());
        desk.sound().says(words.split(' ').next_back().unwrap());
        desk.over();
        page(&mut desk, false);
        assert_eq!(desk.text(), words);
        // its keys are its own again
        desk.dictate();
        desk.pass(1.0);
        desk.key(Key::Escape);
        desk.over();
        assert_eq!(desk.text(), words);
    }
}

#[test]
fn a_question_gone_keeps_the_words_in_the_draft() {
    let mut desk = asked(&asks("q1", &["Colour"]), &json!([]));
    desk.starts(&own("a", 0));
    desk.pass(1.0);
    // answered from a phone meanwhile
    desk.asks_nothing("a");
    assert!(!device::any_open());
    desk.sound().says("Green");
    desk.written("Green");
    desk.ends(&own("a", 0));
    assert_eq!(desk.rt.state.state.store.drafts().read("a"), "Green");
}

#[test]
fn in_the_card_a_first_escape_cancels_and_a_second_closes() {
    let mut desk = asked(&json!([]), &asks("q1", &["Colour"]));
    let left = desk.leaving();
    desk.card();
    desk.starts(&own("b", 0));
    desk.pass(1.0);
    desk.key(Key::Escape);
    desk.ends(&own("b", 0));
    assert!(desk.carded(), "the first cancels");
    // the keyboard elsewhere in the card
    desk.starts(&own("b", 0));
    desk.pass(1.0);
    desk.rt.update(|_, tx| tx.focus("ask-b-option-0", true));
    desk.pass(0.1);
    desk.key(Key::Escape);
    desk.ends(&own("b", 0));
    assert!(desk.carded());
    desk.key(Key::Escape);
    desk.pass(0.3);
    assert!(!desk.carded(), "the second closes");
    assert!(kinds(&left, "reply").is_empty() && desk.answer("b", 0).is_empty());
}

/// `flex: 1 1 8rem` beside `1 1 13rem`: what is written there can still be read.
#[test]
fn in_the_card_the_wave_goes_under_the_field() {
    let mut desk = asked(&json!([]), &asks("q1", &["Colour"]));
    desk.card();
    let field = |desk: &Desk| desk.rt.presented("ask-b-other").expect("the field").0;
    let [_, top, before, _] = field(&desk);
    desk.starts(&own("b", 0));
    desk.pass(0.3);
    let [_, still, width, height] = field(&desk);
    assert!(width >= before && (still - top).abs() < 8.0, "{before} wide at {top}, then {width} at {still}");
    let [_, wave, ..] = desk.rt.presented(&format!("dictate-stop-{}", own("b", 0))).expect("its check").0;
    assert!(wave >= still + height, "under it");
}

#[test]
fn in_the_card_it_is_dictated_by_the_shortcut_and_sent() {
    let mut desk = asked(&json!([]), &asks("q1", &["Colour"]));
    let left = desk.leaving();
    desk.card();
    desk.click("ask-b-other");
    desk.shortcut();
    desk.listens();
    assert!(busy(&desk.rt.state, &own("b", 0)) && !desk.busy());
    desk.pass(1.0);
    desk.press(Key::Enter, mod_enter());
    desk.sound().says("Green");
    desk.ends(&own("b", 0));
    let sent = kinds(&left, "reply");
    assert!(sent.len() == 1 && sent[0].to_string().contains("Green"), "{sent:?}");
}

#[test]
fn a_card_closed_in_the_middle_keeps_the_words_for_its_question() {
    let mut desk = asked(&json!([]), &asks("q1", &["Colour"]));
    desk.card();
    desk.starts(&own("b", 0));
    desk.pass(1.0);
    // its session is opened: the card goes, the question is in the window
    desk.click("b");
    desk.pass(0.5);
    assert!(!desk.carded() && !device::any_open());
    desk.sound().says("Green");
    desk.ends(&own("b", 0));
    assert_eq!(desk.answer("b", 0), "Green");
    // and it can be dictated to where it is now
    desk.answers();
    desk.shortcut();
    desk.listens();
    assert!(busy(&desk.rt.state, &own("b", 0)));
}

#[test]
fn the_shortcut_goes_to_the_field_typed_in_then_the_question_then_the_box() {
    let mut desk = asked(&asks("q1", &["Colour"]), &json!([]));
    let colour = own("a", 0);
    desk.click("message");
    desk.shortcut();
    desk.listens();
    assert!(desk.busy() && !busy(&desk.rt.state, &colour), "the field that has the keyboard");
    desk.pass(1.0);
    desk.shortcut();
    assert!(desk.has(t().composer.composer.transcribing), "it stops the one that runs");
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
    desk.rt.update(|_, tx| tx.blur());
    desk.pass(0.1);
    desk.shortcut();
    desk.listens();
    assert!(busy(&desk.rt.state, &colour), "then the question");
    desk.key(Key::Escape);
    desk.ends(&colour);
    desk.asks_nothing("a");
    desk.rt.update(|_, tx| tx.blur());
    desk.pass(0.1);
    desk.shortcut();
    desk.listens();
    assert!(desk.busy(), "then the box");
}

#[test]
fn the_shortcut_starts_in_the_new_session_that_shows() {
    let mut desk = launcher();
    desk.shortcut();
    desk.listens();
    assert!(busy(&desk.rt.state, LAUNCHER_DRAFT));
}

#[test]
fn the_shortcut_does_nothing_under_a_dialog_nor_with_no_field() {
    let mut desk = asked(&json!([]), &json!([]));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    desk.pass(0.3);
    desk.shortcut();
    desk.pass(0.3);
    assert!(!desk.busy());
    desk.rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.open_settings(false, None, None);
            desk.set_view(View::Dashboards);
        });
    });
    desk.pass(0.5);
    desk.shortcut();
    desk.pass(0.3);
    assert!(!desk.busy() && !device::any_open());
}

#[test]
fn the_keys_of_a_terminal_are_its_own() {
    let mut desk = asked(&json!([]), &json!([]));
    let tabs = json!({ "t": "terminalTabs", "available": true, "tabs": [{ "id": "t1", "sessionId": "a", "title": "zsh" }] });
    for told in [tabs, json!({ "t": "terminalOutput", "terminalId": "t1", "data": "$ ", "replay": true })] {
        desk.rt.update(|app, tx| snowkite_core::net::link::news(&told.to_string()).for_each(|one| app.hear(one, tx)));
        desk.pass(0.1);
    }
    desk.rt.update(|app, tx| {
        let (_, effects) = app.state.edit(|state, effects| state.workspace.tabs.show("a", true, &state.store, effects));
        app.apply(effects, tx);
    });
    desk.rt.window_focus(true);
    desk.pass(0.5);
    desk.rt.update(|_, tx| tx.focus("shell-t1", false));
    desk.pass(0.1);
    assert!(desk.focused().ends_with("shell-t1"), "{}", desk.focused());
    desk.shortcut();
    desk.pass(0.3);
    assert!(!desk.busy() && !device::any_open());
}

/// `src/state` has the default give way (shared/shortcuts.ts): the window follows it, and its button says the keys.
#[test]
fn a_combination_already_given_stays_its_own() {
    let hello = |shortcuts: Value| json!({ "t": "hello", "sessions": [session("a", &json!([]))], "preferences": { "shortcuts": shortcuts } });
    let mut desk = greeted(&hello(json!({ "search": "Mod+d" })));
    desk.shortcut();
    desk.pass(0.3);
    assert!(!desk.busy() && desk.rt.state.state.desk.ui().palette.is_some());
    let mut desk = greeted(&hello(json!({ "dictate": "Mod+e" })));
    desk.shortcut();
    desk.pass(0.3);
    assert!(!desk.busy());
    desk.press(Key::Command('e'), Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE });
    desk.listens();
    assert!(desk.busy());
}

#[test]
fn the_button_says_the_keys_of_the_shortcut() {
    let mut desk = asked(&json!([]), &json!([]));
    let (x, y) = desk.at("dictate-a");
    desk.rt.pointer_move(x, y);
    desk.pass(2.0);
    let keys = if cfg!(target_os = "macos") { "⌘D" } else { "Ctrl+D" };
    let says = (t().composer.composer.dictate_hint)(keys);
    assert_eq!(desk.rt.help_tooltip().map(|(words, _)| words), Some(says.as_str()));
}

#[test]
fn a_note_hides_the_band_of_the_cache_and_the_hint_to_compact() {
    let mut full = session("a", &json!([]));
    full["context"] = json!({ "used": 190_000, "max": 200_000 });
    let mut desk = greeted(&json!({ "t": "hello", "sessions": [full] }));
    assert!(desk.rt.find("compact-a").is_some());
    device::fails(Some(Trouble::Refused));
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.dictation_denied));
    device::fails(None);
    desk.pass(0.1);
    assert!(desk.rt.find("compact-a").is_none());
    desk.click("dictate-hide-a");
    desk.pass(0.1);
    assert!(desk.rt.find("compact-a").is_some());
}

/// In a room, the shortcut is for the field typed in, a pipeline's own as well.
#[test]
fn the_room_of_a_pipeline_is_dictated_to_and_the_group_hears_it() {
    let run = json!({ "id": "r1", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "a", "feed": [], "members": [] });
    let mut lead = session("a", &json!([]));
    lead["team"] = json!({ "runId": "r1", "role": "lead", "name": "Lead" });
    let mut desk = greeted(&json!({ "t": "hello", "sessions": [lead] }));
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    desk.pass(0.5);
    let left = desk.leaving();
    let there = desk.rt.find("dictate-run:r1").is_some();
    assert!(there, "{}", desk.rt.accessibility_json());
    desk.click("message");
    desk.shortcut();
    desk.listens();
    assert!(busy(&desk.rt.state, "run:r1"));
    desk.pass(1.0);
    desk.press(Key::Enter, mod_enter());
    desk.sound().says("Ship it now");
    desk.ends("run:r1");
    let said = kinds(&left, "teamSay");
    assert!(said.len() == 1 && said[0]["text"] == "Ship it now", "{said:?}");
}

#[test]
fn a_session_in_its_own_window_has_the_shortcut() {
    let mut desk = asked(&json!([]), &json!([]));
    let target = OutTarget::Session { session_id: "a".into() };
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.pop_out(&target)));
    desk.pass(0.2);
    // the settings opened in the main window are no matter there
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    let turn = |desk: &mut Desk| {
        desk.rt.with_window("session:a", |out| {
            out.frame(1.0 / 60.0);
            out.settle_all();
        });
        desk.pass(0.02);
    };
    let press = |desk: &mut Desk, key: Key, mods: Mods| {
        desk.rt.with_window("session:a", |out| out.key(KeyEvent { key, mods }));
        turn(desk);
    };
    let until = |desk: &mut Desk, done: &dyn Fn(&Desk) -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(desk) {
            assert!(Instant::now() < end, "nothing came");
            std::thread::sleep(Duration::from_millis(5));
            turn(desk);
        }
    };
    (0..4).for_each(|_| turn(&mut desk));
    press(&mut desk, Key::Command('d'), Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE });
    until(&mut desk, &|_| device::any_open());
    (0..30).for_each(|_| turn(&mut desk));
    press(&mut desk, Key::Enter, Mods::NONE);
    (0..30).for_each(|_| turn(&mut desk));
    desk.sound().says("bonjour");
    until(&mut desk, &|desk| !desk.busy());
    assert_eq!(desk.text(), "bonjour", "Enter wrote it");
}
