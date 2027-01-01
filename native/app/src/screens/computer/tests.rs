//! The bar, the view, the card and the guide on news the test gives; what they ask of the server is read as it leaves.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, Tx, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, News, Outbox, news};
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::t;

use super::Computer;
use crate::kit::Dialog;
use crate::{Panel, Snowkite};

/// As the window will draw them: the bar, then the session's view or its card, and a dialog over all of it.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let ui = app.state.desk.ui();
    let session = if ui.panel("a") == PanelView::Computer { Computer::of(app, "a", cx) } else { super::card(app, "a", cx) };
    let dialog = ui.settings_open.then(|| {
        let close = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(false, None, None));
        Dialog::new("over", "Over").on_close(close).build(&app.look.theme, cx.window_size())
    });
    col().w_full().h_full().child(super::bar(app, cx)).child(col().w_full().grow(1.0).min_h(0.0).child(session)).children(dialog)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn on(more: Value) -> Value {
    let mut state =
        json!({ "on": true, "phase": "ready", "app": { "bundleId": "com.apple.TextEdit", "name": "TextEdit" }, "card": null, "holder": "a", "missing": [], "host": "Snowkite" });
    for (key, value) in more.as_object().expect("an object") {
        state[key] = value.clone();
    }
    state
}

fn asks(id: &str, more: Value) -> Value {
    let mut card =
        json!({ "id": id, "app": { "bundleId": "com.apple.TextEdit", "name": "TextEdit" }, "once": false, "reason": "new", "always": false, "asked": { "kind": "look" } });
    for (key, value) in more.as_object().expect("an object") {
        card[key] = value.clone();
    }
    on(json!({ "phase": "waiting", "card": card }))
}

impl Bench {
    fn new() -> Self {
        Self::with(None)
    }

    fn with(link: Option<Link>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, waiting, link, None), view, (1000., 700.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        bench.hello(json!({}));
        // the press that comes right after the window took the keyboard is not known to be one meant for it
        bench.press_at(500.0, 690.0);
        bench.sent();
        bench
    }

    fn hello(&mut self, computers: Value) {
        let session = |id: &str, name: &str| json!({ "id": id, "name": name, "title": null, "state": "wait", "cwd": "/w", "turns": 1 });
        self.up.store(true, Ordering::SeqCst);
        self.says(
            json!({ "t": "hello", "sessions": [session("a", "Ada"), session("b", "Bo")], "computerSupport": "yes", "computers": computers, "preferences": { "language": "en" } }),
        );
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn computer(&mut self, session: &str, state: Value) {
        self.says(json!({ "t": "computer", "sessionId": session, "computer": state }));
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn panel(&mut self) {
        self.rt.update(|app, tx| {
            app.show("a", tx);
            app.act(tx, |desk| desk.show_panel(PanelView::Computer));
        });
        self.draw();
        self.sent();
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).map(|one| one.rect)
    }

    fn there(&self, key: &str) -> bool {
        self.rect(key).is_some()
    }

    fn press_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key).unwrap_or_else(|| panic!("{key} is not drawn: {}", self.tree()));
        self.press_at(x + w / 2.0, y + h / 2.0);
    }

    fn wait(&mut self, millis: u64) {
        std::thread::sleep(Duration::from_millis(millis));
        self.draw();
    }

    /// What was sent about the Mac apps since the last time.
    fn sent(&self) -> Vec<Value> {
        let sent = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        sent.filter(|one| one["t"].as_str().is_some_and(|kind| kind.starts_with("computer"))).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn says_so(&self, words: &str) -> bool {
        self.tree().contains(words)
    }
}

fn stop(session: &str) -> Value {
    json!({ "t": "computerStop", "sessionId": session })
}

fn command(action: &str) -> Value {
    json!({ "t": "computer", "sessionId": "a", "action": action })
}

fn answer(card: &str, answer: &str) -> Value {
    json!({ "t": "computerAnswer", "sessionId": "a", "cardId": card, "answer": answer })
}

/// past the moment the buttons of a new card do nothing
const READ: u64 = 450;

#[test]
fn no_bar_while_no_session_has_the_mouse() {
    let mut bench = Bench::new();
    assert!(!bench.there("computer-bar"));
    bench.computer("b", on(json!({ "holder": null })));
    assert!(!bench.there("computer-bar"));
    bench.computer("b", on(json!({ "holder": "b", "phase": "acting" })));
    assert!(bench.there("computer-bar"));
    bench.computer("b", Value::Null);
    assert!(!bench.there("computer-bar"));
}

#[test]
fn the_bar_stops_the_session_that_has_the_mouse_whatever_session_is_shown() {
    let mut bench = Bench::new();
    bench.panel();
    bench.computer("b", on(json!({ "holder": "b", "phase": "acting" })));
    let read = format!("TextEdit, {}, Bo", t().computer.phases.acting);
    assert!(bench.says_so(&read), "{read}: {}", bench.tree());
    bench.click("computer-bar-stop");
    assert_eq!(bench.sent(), [stop("b")]);
}

#[test]
fn the_bar_stops_over_an_open_dialog_which_stays_open() {
    let mut bench = Bench::new();
    bench.computer("b", on(json!({ "holder": "b", "phase": "acting" })));
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    bench.draw();
    assert!(bench.there("over-dialog"));
    bench.click("computer-bar-stop");
    assert_eq!(bench.sent(), [stop("b")]);
    assert!(bench.there("over-dialog"));
    assert!(bench.says_so("computer-bar-stop") || bench.says_so(t().computer.stop), "read out over a dialog too");
}

#[test]
fn a_click_that_brings_the_window_forward_stops_at_once() {
    let mut bench = Bench::new();
    bench.computer("b", on(json!({ "holder": "b", "phase": "acting" })));
    bench.rt.window_focus(false);
    bench.click("computer-bar-stop");
    assert_eq!(bench.sent(), [stop("b")]);
}

#[test]
fn stop_stays_and_says_why_when_the_server_is_gone() {
    let mut bench = Bench::new();
    bench.computer("a", on(json!({ "phase": "acting" })));
    bench.cut();
    for (button, panel) in [("computer-bar-stop", PanelView::Thread), ("computer-stop", PanelView::Computer)] {
        bench.rt.update(|app, tx| {
            app.show("a", tx);
            app.act(tx, |desk| desk.show_panel(panel));
        });
        bench.draw();
        bench.rt.update(|app, tx| {
            let toasts: Vec<u64> = app.state.desk.ui().toasts.iter().map(|toast| toast.id).collect();
            toasts.into_iter().for_each(|id| app.act(tx, |desk| desk.dismiss_toast(id)));
        });
        bench.click(button);
        let toasts: Vec<&str> = bench.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.as_str()).collect();
        assert_eq!(toasts, [t().common.notices.not_connected], "{button}");
    }
    assert_eq!(bench.sent(), Vec::<Value>::new());
    // and it does not go by itself once the server is back
    bench.hello(json!({ "a": on(json!({ "phase": "acting" })) }));
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.click("computer-stop");
    assert_eq!(bench.sent(), [stop("a")]);
}

#[test]
fn stop_is_there_once_whether_the_view_is_open_or_not() {
    let mut bench = Bench::new();
    bench.computer("a", on(json!({ "phase": "acting" })));
    assert!(bench.there("computer-bar-stop") && !bench.there("computer-stop"));
    bench.panel();
    assert!(!bench.there("computer-bar-stop") && bench.there("computer-stop"));
    // a page over the sessions hides that one
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, false)));
    bench.draw();
    assert!(bench.there("computer-bar-stop"));
}

#[test]
fn a_click_on_the_bar_shows_the_mac_apps_of_its_session() {
    let mut bench = Bench::new();
    bench.computer("a", on(json!({ "phase": "acting" })));
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, false)));
    bench.click("computer-bar-session");
    let desk = &bench.rt.state.state.desk;
    assert_eq!(desk.focused(), Some("a"));
    assert_eq!(desk.ui().panel("a"), PanelView::Computer);
    assert!(!desk.ui().sessions_covered());
}

#[test]
fn a_paused_session_says_it_waits_and_asks_nothing_of_the_user() {
    let mut bench = Bench::new();
    bench.panel();
    bench.computer("a", on(json!({ "phase": "paused" })));
    assert!(bench.says_so(&(t().computer.paused)("TextEdit")) && bench.says_so(t().computer.paused_hint));
    // its card takes the place of that
    let mut card = asks("c1", json!({}));
    card["phase"] = json!("paused");
    bench.computer("a", card);
    assert!(!bench.says_so(t().computer.paused_hint) && bench.there("computer-allow"));
}

#[test]
fn a_card_is_allowed() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    assert!(bench.says_so(&(t().computer.card.ask.r#use)("TextEdit")) && bench.says_so(t().computer.card.reasons.new));
    bench.wait(READ);
    bench.click("computer-allow");
    assert_eq!(bench.sent(), [answer("c1", "allow")]);
    // until the server answers, a second click does nothing
    bench.click("computer-allow");
    assert_eq!(bench.sent(), Vec::<Value>::new());
}

#[test]
fn a_card_is_refused_in_the_view_of_the_session() {
    let mut bench = Bench::new();
    bench.panel();
    bench.computer("a", asks("c1", json!({ "once": true, "reason": "passwords" })));
    let words = &t().computer.card;
    assert!(bench.says_so(words.allow_once) && bench.says_so(&(words.ask.look)("TextEdit")) && bench.says_so(words.reasons.passwords));
    bench.wait(READ);
    bench.click("computer-refuse");
    assert_eq!(bench.sent(), [answer("c1", "refuse")]);
}

#[test]
fn an_app_is_agreed_to_for_good_only_where_the_server_says_it_may_be() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({ "app": { "bundleId": "com.apple.Terminal", "name": "Terminal" }, "once": true, "reason": "terminal" })));
    assert!(bench.there("computer-allow") && bench.there("computer-refuse") && !bench.there("computer-always"));
    bench.computer("a", asks("c2", json!({ "always": true })));
    bench.wait(READ);
    bench.click("computer-always");
    assert_eq!(bench.sent(), [answer("c2", "always")]);
}

#[test]
fn a_card_put_aside_is_one_line() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    bench.wait(READ);
    bench.click("fold-c1");
    assert!(!bench.there("computer-allow"));
    bench.click("unfold-c1");
    assert!(bench.there("computer-allow"));
}

#[test]
fn an_app_that_asks_each_time_is_agreed_to_for_the_session() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({ "once": true, "reason": "code", "session": true })));
    assert!(bench.there("computer-allow") && bench.there("computer-session") && !bench.there("computer-always"));
    bench.wait(READ);
    bench.click("computer-session");
    assert_eq!(bench.sent(), [answer("c1", "session")]);
}

#[test]
fn a_card_says_in_full_what_it_asks() {
    let mut bench = Bench::new();
    let ask = &t().computer.card.ask;
    let at = json!({ "x": 10, "y": 5, "width": 200, "height": 100 });
    let asked = [
        (json!({ "kind": "open" }), (ask.open)("TextEdit")),
        (json!({ "kind": "look" }), (ask.look)("TextEdit")),
        (json!({ "kind": "type", "text": "ls" }), (ask.r#type)("TextEdit", 1.0)),
        (json!({ "kind": "type", "text": "cd /w\nls -a\n" }), (ask.r#type)("TextEdit", 2.0)),
        (json!({ "kind": "press", "keys": "cmd+shift+s" }), (ask.press)("TextEdit")),
        (json!({ "kind": "click", "button": "left", "double": false, "at": at }), (ask.click.left)("TextEdit")),
        (json!({ "kind": "click", "button": "right", "double": false }), (ask.click.right)("TextEdit")),
        (json!({ "kind": "click", "button": "middle", "double": false }), (ask.click.middle)("TextEdit")),
        (json!({ "kind": "click", "button": "left", "double": true }), (ask.double_click)("TextEdit")),
        (json!({ "kind": "scroll", "direction": "down" }), (ask.scroll)("TextEdit")),
    ];
    for docked in [false, true] {
        if docked {
            bench.panel();
        }
        for (at, (asked, title)) in asked.iter().enumerate() {
            bench.computer("a", asks(&format!("{docked}-{at}"), json!({ "once": true, "reason": "terminal", "asked": asked })));
            assert!(bench.says_so(title), "{asked}: {}", bench.tree());
            let lines: &[&str] = match asked["text"].as_str() {
                Some("ls") => &["ls"],
                Some(_) => &["cd /w", "ls -a", t().computer.card.entered],
                None if asked["kind"] == "press" => &["⌘", "⇧", "S"],
                None => &[],
            };
            for line in lines {
                assert!(bench.says_so(line), "{line}: {}", bench.tree());
            }
            assert_eq!(bench.there("computer-card-lines"), asked["kind"] == "type", "{asked}");
        }
    }
    // agreed to for the session: the app, not the action it starts with
    bench.computer("a", asks("c", json!({ "asked": { "kind": "type", "text": "ls" } })));
    assert!(bench.says_so(&(ask.r#use)("TextEdit")) && !bench.there("computer-card-lines"));
}

#[test]
fn a_card_says_why_it_asks() {
    let mut bench = Bench::new();
    let words = &t().computer.card.reasons;
    let reasons = [
        ("new", words.new),
        ("files", words.files),
        ("passwords", words.passwords),
        ("system", words.system),
        ("terminal", words.terminal),
        ("code", words.code),
        ("automation", words.automation),
        ("atrium", words.atrium),
    ];
    for (reason, said) in reasons {
        bench.computer("a", asks(reason, json!({ "reason": reason })));
        assert!(bench.says_so(said), "{reason}");
    }
}

#[test]
fn a_long_text_to_type_scrolls_in_its_card_and_leaves_the_buttons_in_sight() {
    let mut bench = Bench::new();
    bench.panel();
    let text = (0..200).map(|line| format!("echo {line}\n")).collect::<String>();
    bench.computer("a", asks("c1", json!({ "once": true, "reason": "terminal", "asked": { "kind": "type", "text": text } })));
    let [_, _, _, height] = bench.rect("computer-card-lines").unwrap();
    assert!(height <= 192.0, "{height}");
    let [_, y, _, h] = bench.rect("computer-allow").unwrap();
    assert!(y + h <= 700.0, "{y}");
    let lines = bench.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("computer-card-lines")).unwrap();
    assert!(lines.focusable, "read with the keyboard");
}

#[test]
fn a_card_left_alone_is_not_answered_and_a_key_does_not_answer_it() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    bench.wait(READ);
    for key in [Key::Enter, Key::Text(" ".into()), Key::Text("y".into()), Key::Escape] {
        bench.rt.key(KeyEvent { key, mods: Mods::NONE });
        bench.draw();
    }
    assert_eq!(bench.sent(), Vec::<Value>::new());
    assert!(bench.there("computer-allow"));
}

#[test]
fn a_card_that_just_came_ignores_a_click_and_so_does_the_one_that_follows_it() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    bench.click("computer-allow");
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.wait(READ);
    bench.click("computer-allow");
    assert_eq!(bench.sent().len(), 1);
    bench.computer("a", asks("c2", json!({ "app": { "bundleId": "x", "name": "Terminal" } })));
    bench.click("computer-allow");
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.wait(READ);
    bench.click("computer-allow");
    assert_eq!(bench.sent(), [answer("c2", "allow")]);
}

#[test]
fn nothing_is_allowed_by_the_click_that_brings_the_window_forward_nor_by_its_double() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    bench.wait(READ);
    bench.rt.window_focus(false);
    bench.click("computer-allow");
    bench.rt.window_focus(true);
    bench.click("computer-allow");
    bench.click("computer-allow");
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.wait(READ);
    bench.click("computer-allow");
    assert_eq!(bench.sent(), [answer("c1", "allow")]);
}

#[test]
fn an_answer_that_could_not_leave_is_said_and_can_be_given_again() {
    let mut bench = Bench::new();
    bench.computer("a", asks("c1", json!({})));
    bench.wait(READ);
    bench.cut();
    bench.click("computer-allow");
    assert_eq!(bench.sent(), Vec::<Value>::new());
    assert!(bench.says_so(t().common.notices.not_connected));
    bench.hello(json!({ "a": asks("c1", json!({})) }));
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.wait(READ);
    bench.click("computer-allow");
    assert_eq!(bench.sent(), [answer("c1", "allow")]);
}

#[test]
fn the_view_turns_the_apps_on_and_off() {
    let mut bench = Bench::new();
    bench.panel();
    assert!(bench.says_so(t().computer.off_text));
    let promises = &t().computer.promises;
    assert!([promises.agree, promises.watch, promises.stop].into_iter().all(|promise| bench.says_so(promise)));
    assert!(!bench.there("computer-stop"));
    bench.click("computer-on");
    bench.computer("a", on(json!({ "app": null, "holder": null })));
    assert!(bench.says_so(t().computer.ready_text) && bench.says_so(t().computer.phases.ready));
    bench.click("computer-off");
    bench.computer("a", on(json!({ "on": false, "phase": "off", "failure": "the driver ended" })));
    assert!(bench.says_so("the driver ended"));
    bench.click("computer-on");
    assert_eq!(bench.sent(), [command("on"), command("off"), command("on")]);
}

#[test]
fn the_view_says_why_there_is_no_picture() {
    let mut bench = Bench::new();
    bench.panel();
    let words = &t().computer;
    bench.computer("a", on(json!({ "phase": "waiting", "holder": "b" })));
    assert!(bench.says_so(&(words.waiting)("Bo")));
    bench.computer("a", on(json!({ "phase": "waiting", "holder": "gone" })));
    assert!(bench.says_so(words.waiting_unknown));
    bench.computer("a", on(json!({ "hidden": "password" })));
    assert!(bench.says_so(words.hidden_password));
    bench.computer("a", on(json!({ "phase": "paused" })));
    assert!(bench.says_so(words.paused_hint));
    bench.says(json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Ada", "state": "wait" }], "computerSupport": "oldMac" }));
    assert!(bench.says_so(words.old_mac_text) && !bench.there("computer-on"));
}

#[test]
fn the_guide_asks_macos_only_by_a_click() {
    let mut bench = Bench::new();
    bench.panel();
    let words = &t().computer.guide;
    bench.computer("a", on(json!({ "phase": "missing", "missing": ["install"], "app": null, "holder": null })));
    assert!(bench.says_so(words.title) && bench.says_so(words.driver.trim()) && !bench.there("computer-askScreen"));
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.click("computer-install");
    bench.computer("a", on(json!({ "phase": "installing", "missing": ["install"], "app": null, "holder": null })));
    assert!(bench.says_so(words.installing) && !bench.there("computer-install"));
    bench.computer("a", on(json!({ "phase": "missing", "missing": ["screen", "accessibility"], "app": null, "holder": null, "host": "iTerm" })));
    assert!(bench.says_so(&(words.tick)("iTerm")) && bench.says_so(words.why.screen) && bench.says_so(words.all_programs) && bench.says_so(words.restart_terminal));
    assert!(!bench.there("computer-askAccessibility"), "one permission at a time");
    for button in ["computer-askScreen", "computer-openScreen"] {
        bench.click(button);
    }
    bench.computer("a", on(json!({ "phase": "missing", "missing": ["accessibility"], "app": null, "holder": null })));
    assert!(bench.says_so(words.all_sessions) && bench.says_so(words.restart_app));
    for button in ["computer-askAccessibility", "computer-openAccessibility"] {
        bench.click(button);
    }
    assert_eq!(bench.sent(), ["install", "askScreen", "openScreen", "askAccessibility", "openAccessibility"].map(command));
    bench.computer("a", on(json!({ "phase": "missing", "missing": ["accessibility"], "app": null, "holder": null, "failure": "macOS said no" })));
    assert!(bench.says_so("macOS said no") && !bench.says_so(words.all_programs));
    bench.click("computer-check");
    assert_eq!(bench.sent(), [command("check")]);
    // the guide has the bar's title, and its power button turns it all off
    assert!(!bench.there("computer-stop"));
    bench.click("computer-off");
    assert_eq!(bench.sent(), [command("off")]);
}

#[test]
fn a_permission_given_in_the_settings_of_macos_is_looked_for_every_two_seconds_while_the_guide_shows() {
    let mut bench = Bench::new();
    bench.panel();
    let missing = on(json!({ "phase": "missing", "missing": ["screen"], "app": null, "holder": null }));
    bench.computer("a", missing.clone());
    assert_eq!(bench.sent(), Vec::<Value>::new());
    bench.wait(2050);
    assert_eq!(bench.sent(), [command("check")]);
    // gone: nothing is asked, nor said each time
    bench.cut();
    bench.wait(2050);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    assert!(bench.rt.state.state.desk.ui().toasts.is_empty());
    bench.hello(json!({ "a": missing }));
    bench.wait(2050);
    assert_eq!(bench.sent(), [command("check")]);
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.show_panel(PanelView::Thread)));
    bench.draw();
    bench.wait(2050);
    assert_eq!(bench.sent(), Vec::<Value>::new());
}

#[test]
fn a_linked_device_watches_and_stops_only() {
    let mut bench = Bench::new();
    bench.says(json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Ada", "state": "wait" }], "computerSupport": "yes", "computers": { "a": asks("c1", json!({})) },
        "device": { "id": "d", "name": "Phone", "scope": { "messages": ["computerStop"], "preferences": [] } } }));
    assert!(bench.rt.state.state.store.device().is_some());
    bench.panel();
    assert!(bench.says_so(t().computer.card.at_computer));
    for button in ["computer-allow", "computer-refuse", "computer-off"] {
        assert!(!bench.there(button), "{button}");
    }
    bench.click("computer-stop");
    assert_eq!(bench.sent(), [stop("a")]);
}

/// 2 × 1: a red pixel, a blue one.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 207, 0,
    4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// A server that pairs and streams the pictures: the first line of each one asked for, and what ends it when dropped.
fn streams() -> (Link, Receiver<(String, Sender<()>)>) {
    fn serve(mut stream: TcpStream, asked: &Sender<(String, Sender<()>)>) {
        let mut head = [0; 2048];
        let read = stream.read(&mut head).unwrap_or(0);
        let head = String::from_utf8_lossy(&head[..read]).into_owned();
        if head.starts_with("GET /pair") {
            let _ = write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        if let Some(app) = head.strip_prefix("GET /computer/a/icon?app=") {
            // macOS has none for the others
            let (status, body) = if app.starts_with("com.apple.TextEdit ") { ("200 OK", PNG) } else { ("404 Not Found", &[][..]) };
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(body);
            return;
        }
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n--frame\r\nContent-Type: image/png\r\n\r\n");
        let _ = stream.write_all(&[PNG, b"\r\n--frame\r\nContent-Type: image/png\r\n\r\n"].concat());
        let (end, ended) = channel::<()>();
        let _ = asked.send((head.lines().next().unwrap_or_default().to_owned(), end));
        let _ = ended.recv();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
    let (ask, asked) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let ask = ask.clone();
            std::thread::spawn(move || serve(stream, &ask));
        }
    });
    (link, asked)
}

impl Bench {
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < end, "{what}: {}", self.tree());
            self.wait(5);
        }
    }

    fn picture(&self) -> Option<(u32, u32)> {
        self.rt.state.computer.pictures.values().next().map(super::view::Live::size).filter(|size| *size != (0, 0))
    }
}

#[test]
fn the_picture_is_followed_while_it_shows_and_never_drawn_while_it_is_withheld() {
    let (link, asked) = streams();
    let mut bench = Bench::with(Some(link));
    bench.panel();
    bench.computer("a", on(json!({ "phase": "acting" })));
    let (first, end) = asked.recv_timeout(Duration::from_secs(10)).expect("the picture is asked for");
    assert!(first.starts_with("GET /computer/a/view "), "{first}");
    bench.until("the picture", |bench| bench.picture() == Some((2, 1)));
    assert!(bench.says_so(&(t().computer.picture)("TextEdit")));

    // a password field: what was seen before is let go of
    bench.computer("a", on(json!({ "phase": "acting", "hidden": "password" })));
    assert_eq!(bench.picture(), None);
    bench.computer("a", on(json!({ "phase": "acting" })));
    let (_, second) = asked.recv_timeout(Duration::from_secs(10)).expect("asked for again");
    drop(end);

    // it ends: said, and asked for again with the next app only
    drop(second);
    bench.until("the end is said", |bench| bench.says_so(t().computer.no_picture));
    assert!(asked.try_recv().is_err());
    bench.computer("a", on(json!({ "phase": "acting", "app": { "bundleId": "n", "name": "Notes" } })));
    let (_, _third) = asked.recv_timeout(Duration::from_secs(10)).expect("asked for with the next app");
    bench.until("the picture of the next app", |bench| bench.says_so(&(t().computer.picture)("Notes")));

    // the server gone: what it showed is old, and it is asked for again once it is back
    bench.cut();
    assert_eq!(bench.picture(), None);
    assert!(bench.says_so(t().computer.no_picture));
    bench.hello(json!({ "a": on(json!({ "phase": "acting" })) }));
    asked.recv_timeout(Duration::from_secs(10)).expect("asked for once the server is back");
}

#[test]
fn an_app_has_its_own_icon_or_its_initial() {
    let (link, _asked) = streams();
    let mut bench = Bench::with(Some(link));
    bench.computer("a", on(json!({ "phase": "acting" })));
    bench.until("the icon", |bench| bench.there("app-icon-com.apple.TextEdit"));
    bench.computer("a", on(json!({ "phase": "acting", "app": { "bundleId": "made.up", "name": "made up" } })));
    bench.until("its initial", |bench| bench.there("app-letter-M"));
    // the server back: one that could not come is asked for again
    let asked = |bench: &Bench| bench.rt.state.computer.icons.borrow().len();
    assert_eq!(asked(&bench), 2);
    bench.cut();
    // drawn again while it is away, its icon is asked for again: wait for that answer before the server is back
    bench.until("refused again", |bench| bench.there("app-letter-M"));
    bench.hello(json!({}));
    assert_eq!(asked(&bench), 1);
}

#[test]
fn the_place_of_a_click_is_lit_on_the_picture_which_takes_no_click() {
    let (link, asked) = streams();
    let mut bench = Bench::with(Some(link));
    bench.panel();
    let click = |at: Value| asks("c1", json!({ "once": true, "reason": "terminal", "asked": { "kind": "click", "button": "left", "double": false, "at": at } }));
    bench.computer("a", click(json!({ "x": 150, "y": 25, "width": 200, "height": 100 })));
    let _stream = asked.recv_timeout(Duration::from_secs(10)).expect("the picture is asked for");
    bench.until("the picture", |bench| bench.picture() == Some((2, 1)));
    bench.draw();
    let [x, y, w, h] = bench.rect("computer-picture").unwrap();
    assert!((w / h - 2.0).abs() < 0.02, "as large as the picture is: {w} x {h}");
    let [mx, my, mw, mh] = bench.rect("computer-click").unwrap();
    assert!((mx + mw / 2.0 - (x + w * 0.75)).abs() < 1.0 && (my + mh / 2.0 - (y + h * 0.25)).abs() < 1.0, "three quarters across, a quarter down");
    bench.wait(READ);
    bench.press_at(x + w * 0.75, y + h * 0.25);
    assert_eq!(bench.sent(), Vec::<Value>::new());
    // a card that does not say where shows nothing there
    bench.computer("a", click(Value::Null));
    assert!(!bench.there("computer-click") && bench.there("computer-picture"));
}
