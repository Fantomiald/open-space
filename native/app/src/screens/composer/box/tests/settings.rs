//! The box under the settings that change it: what sends, the width and size of the thread.

use super::*;

const CTRL: Mods = Mods { ctrl: true, ..Mods::NONE };

impl Desk {
    fn prefers(&mut self, preferences: &Value) {
        self.hears(&json!({ "t": "preferences", "preferences": preferences }));
        self.sent();
    }

    fn enter(&mut self, mods: Mods) {
        self.window.rt.key(KeyEvent { key: Key::Enter, mods });
        self.window.frame();
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.window.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
    }
}

#[test]
fn enter_sends_or_breaks_the_line_as_the_settings_say() {
    let mut desk = Desk::two();
    for mods in [Mods::default(), Mods::CMD, CTRL] {
        desk.types("one");
        desk.window.key(Key::Enter, true);
        desk.types("two");
        assert_eq!(desk.sent(), Vec::<Value>::new());
        desk.enter(mods);
        assert_eq!(desk.sent(), message("a", "one\ntwo"), "{mods:?}");
        // what was sent has arrived
        desk.hears(&json!({ "t": "session", "session": session("a", &json!({})) }));
    }
    desk.prefers(&json!({ "sendKey": "mod" }));
    for mods in [Mods::CMD, CTRL] {
        desk.types("one");
        desk.key(Key::Enter);
        desk.types("two");
        desk.window.key(Key::Enter, true);
        desk.types("three");
        assert_eq!(desk.sent(), Vec::<Value>::new());
        assert_eq!(desk.text("a"), "one\ntwo\nthree");
        desk.enter(mods);
        assert_eq!((desk.sent(), desk.text("a")), (message("a", "one\ntwo\nthree"), ""), "{mods:?}");
    }
}

#[test]
fn no_enter_sends_in_the_middle_of_a_composition() {
    for key in ["enter", "mod"] {
        let mut desk = Desk::two();
        desk.prefers(&json!({ "sendKey": key }));
        desk.ime(Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
        for mods in [Mods::default(), Mods::CMD, CTRL] {
            desk.enter(mods);
        }
        assert_eq!(desk.sent(), Vec::<Value>::new(), "{key}");
        desk.ime(Ime::Commit("日本".into()));
        assert_eq!(desk.text("a"), "日本", "{key}");
        desk.enter(Mods::CMD);
        assert_eq!(desk.sent(), message("a", "日本"), "{key}");
    }
}

#[test]
fn with_the_modifier_enter_sends_over_a_list_and_alone_it_completes() {
    for key in ["enter", "mod"] {
        for mods in [Mods::CMD, CTRL] {
            let mut desk = Desk::two();
            desk.prefers(&json!({ "sendKey": key }));
            desk.types("/stat");
            assert!(!desk.offered().is_empty());
            desk.key(Key::Enter);
            assert_eq!((desk.sent(), desk.text("a")), (vec![], "/stats "), "{key}");
            desk.key(Key::Backspace);
            desk.key(Key::Backspace);
            assert!(!desk.offered().is_empty());
            desk.enter(mods);
            assert_eq!((desk.sent(), desk.text("a")), (message("a", "/stat"), ""), "{key} {mods:?}");
        }
    }
}

#[test]
fn the_box_and_what_is_asked_are_as_wide_as_the_thread() {
    let asks = json!({ "state": "perm", "permissions": [{ "requestId": "r", "toolName": "Bash", "input": { "command": "ls" }, "summary": "ls" }] });
    let mut desk = Desk::new(&[session("a", &asks)]);
    let whole = desk.rect("s-a");
    let boxes = |desk: &Desk| [desk.rect("composer"), desk.rect("request-r")];
    let full = boxes(&desk);
    assert!(full[0][2] > whole[2] - 4.0, "{full:?} in {whole:?}");
    // 16 at each side of the box, around the 44 rem of the page
    desk.prefers(&json!({ "threadWidth": "narrow" }));
    let [composer, asked] = boxes(&desk);
    assert_eq!((composer[2], asked[2]), (704.0 + 32.0, 704.0));
    let middle = |rect: [f32; 4]| rect[0] + rect[2] / 2.0;
    for rect in [composer, asked] {
        assert!((middle(rect) - middle(whole)).abs() < 1.0, "{rect:?} in {whole:?}");
    }
    desk.prefers(&json!({ "threadWidth": "full" }));
    assert_eq!(boxes(&desk), full);
}

#[test]
fn the_field_is_written_in_the_size_of_the_thread() {
    let mut desk = Desk::new(&[session("a", &json!({}))]);
    desk.prefers(&json!({ "threadWidth": "narrow" }));
    // a line at the usual size, two once larger
    desk.types(&"word ".repeat(18));
    let tall = |desk: &mut Desk, size: &str| {
        desk.prefers(&json!({ "threadWidth": "narrow", "threadSize": size }));
        desk.rect("composer")[3]
    };
    let one = tall(&mut desk, "medium");
    assert_eq!(tall(&mut desk, "small"), one);
    assert!(tall(&mut desk, "larger") > one + 10.0);
}

#[test]
fn a_message_sent_with_the_modifier_while_the_server_is_away_stays() {
    let mut desk = Desk::two();
    desk.prefers(&json!({ "sendKey": "mod" }));
    desk.types("one");
    desk.key(Key::Enter);
    desk.types("two");
    desk.gone();
    desk.enter(Mods::CMD);
    assert_eq!((desk.sent(), desk.text("a")), (vec![], "one\ntwo"));
    // the setting is still known, and nothing leaves by itself
    desk.key(Key::Enter);
    assert_eq!((desk.sent(), desk.text("a")), (vec![], "one\ntwo\n"));
}
