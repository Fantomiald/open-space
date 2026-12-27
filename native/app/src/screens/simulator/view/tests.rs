use super::screen::PINCH_KEY;
use super::*;
use crate::app as app_of;
use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{self, Link, News};
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// 2 × 1: a red pixel, a blue one.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 207, 0,
    4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const HEAD: &[u8] = b"--frame\r\nContent-Type: image/png\r\n\r\n";
/// The screen of the session's own device, in its panel.
const SCREEN: &str = "simulator-panel-a";

/// A server with two sessions: it pairs, talks on the WebSocket and streams the screens.
struct Fake {
    /// the address of each screen asked for, and its end: dropped, the picture ends
    views: Receiver<(String, TcpStream)>,
    /// what the window sent of the simulators
    sent: Receiver<Value>,
}

fn serve(mut stream: TcpStream, hello: &Value, view: &Sender<(String, TcpStream)>, message: &Sender<Value>) {
    let mut head = [0; 2048];
    let read = stream.peek(&mut head).unwrap_or(0);
    let text = String::from_utf8_lossy(&head[..read]).into_owned();
    if text.starts_with("GET /ws ") {
        let mut socket = tungstenite::accept(stream).unwrap();
        socket.send(tungstenite::Message::text(hello.to_string())).unwrap();
        while let Ok(one) = socket.read() {
            if let tungstenite::Message::Text(text) = one {
                let value: Value = serde_json::from_str(&text).unwrap();
                // asked by the panel each time it opens (`simulator::app`)
                let looks = value["t"] == "simulatorApp" && (value["action"]["kind"] == "look" || value["action"]["kind"] == "readLog");
                if !looks && value["t"].as_str().is_some_and(|kind| kind.starts_with("simulator")) {
                    let _ = message.send(value);
                }
            }
        }
        return;
    }
    let address = text.split_whitespace().nth(1).unwrap_or_default().to_owned();
    if address.ends_with("/live") {
        // answered by the test, as a WebSocket or not
        let _ = view.send((address, stream));
        return;
    }
    assert!(stream.read(&mut head).unwrap() > 0);
    if text.starts_with("GET /pair") {
        let _ = write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n");
        return;
    }
    if address.ends_with("/shot") {
        // answered by the test
        let _ = view.send((address, stream));
        return;
    }
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(HEAD);
    let _ = view.send((address, stream));
}

pub(super) fn device(name: &str, more: Value) -> Value {
    let mut device = json!({
        "udid": name, "name": name, "version": "iOS 27.3", "family": "iphone", "phase": "live", "step": "picture", "since": 1000, "owned": true,
        "orientation": "portrait", "size": { "width": 1000, "height": 2000 }, "pointer": null, "act": null, "film": null, "video": null
    });
    device.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    device
}

pub(super) fn simulator(id: &str, device: Value) -> Value {
    json!({ "t": "simulator", "sessionId": id, "simulator": device })
}

pub(super) struct Desk {
    pub(super) rt: Runtime<Snowkite>,
    fake: Fake,
}

impl Desk {
    /// The whole window with the panel of session `a` open, and what the server says of the simulators. Its screens are
    /// shown as pictures, on every system.
    fn new(more: Value) -> Self {
        Self::opened(more, true)
    }

    pub(super) fn opened(more: Value, pictures: bool) -> Self {
        let mut hello = json!({
            "t": "hello", "browserAvailable": true, "simulatorSupport": "ready", "androidSupport": "noSdk", "iosFolders": ["/w"],
            "sessions": [{ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }, { "id": "b", "name": "Bea", "title": null, "state": "wait", "cwd": "/w" }]
        });
        hello.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let ((view, views), (message, sent)) = (channel(), channel());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (hello, view, message) = (hello.clone(), view.clone(), message.clone());
                std::thread::spawn(move || serve(stream, &hello, &view, &message));
            }
        });
        let (outbox, news) = link::start(link.clone());
        let mut rt = app_of(Snowkite::new(outbox, news, Some(link), None)).headless_runtime((1600., 900.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, fake: Fake { views, sent } };
        desk.until("connected", |rt| rt.state.state.opened().is_some());
        desk.rt.update(|app, tx| {
            app.simulator.pictures_only = pictures;
            app.show("a", tx);
            app.act(tx, |desk| desk.set_panel("a", PanelView::Simulator));
        });
        desk.settled();
        desk
    }

    /// The same with one device whose screen is shown, and the server's end of its picture.
    fn live(more: Value) -> (Self, TcpStream) {
        let mut desk = Self::new(json!({ "simulators": { "a": device("iPhone 18", more) } }));
        let (address, stream) = desk.asked();
        assert_eq!(address, "/simulator/a/view");
        desk.paint(&stream);
        desk.until("the picture", |rt| rt.state.simulator.views.get(&Spot::new(Seat::Panel, "a")).is_some_and(|view| view.shows() && view.size() == (2, 1)));
        desk.settled();
        (desk, stream)
    }

    pub(super) fn paint(&self, mut stream: &TcpStream) {
        stream.write_all(&[PNG, b"\r\n", HEAD].concat()).unwrap();
    }

    pub(super) fn settled(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    pub(super) fn until(&mut self, what: &str, done: impl Fn(&Runtime<Snowkite>) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(&self.rt) {
            assert!(Instant::now() < end, "{what}: {}", self.rt.accessibility_json());
            self.rt.frame(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.settled();
    }

    pub(super) fn says(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.settled();
    }

    /// The next screen asked for.
    pub(super) fn asked(&mut self) -> (String, TcpStream) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.rt.frame(1.0 / 60.0);
            if let Ok(asked) = self.fake.views.recv_timeout(Duration::from_millis(5)) {
                return asked;
            }
            assert!(Instant::now() < end, "no screen asked for: {}", self.rt.accessibility_json());
        }
    }

    /// No screen is asked for in the time one takes to be.
    pub(super) fn asks_nothing(&mut self) {
        for _ in 0..40 {
            self.rt.frame(1.0 / 60.0);
            if let Ok((address, _)) = self.fake.views.recv_timeout(Duration::from_millis(5)) {
                panic!("{address} asked for");
            }
        }
    }

    /// What the window sent since the last time.
    fn sent(&mut self) -> Vec<Value> {
        let mut sent = vec![];
        self.rt.frame(1.0 / 60.0);
        while let Ok(one) = self.fake.sent.recv_timeout(Duration::from_millis(150)) {
            sent.push(one);
            self.rt.frame(1.0 / 60.0);
        }
        sent
    }

    /// The same in short: `a touch begin 0.25 0.5`, `all` after what goes to every device.
    fn said(&mut self) -> Vec<String> {
        self.sent().iter().map(brief).collect()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn: {}", self.rt.accessibility_json())).0
    }

    fn tap(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.settled();
    }

    /// The point of the window at these fractions of the screen `key`.
    fn at(&self, key: &str, x: f32, y: f32) -> (f32, f32) {
        let [left, top, width, height] = self.rect(&format!("{key}-stage"));
        (left + x * width, top + y * height)
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.settled();
    }

    pub(super) fn reads(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(&json!(words).to_string().trim_matches('"').to_owned())
    }
}

fn brief(one: &Value) -> String {
    let what = if one["t"] == "simulatorInput" { &one["input"] } else { &one["action"] };
    let mut words = vec![one["sessionId"].as_str().unwrap().to_owned()];
    let number = |value: &Value| format!("{}", (value.as_f64().unwrap() * 100.0).round() / 100.0);
    for key in ["kind", "type", "x", "y", "dx", "dy", "key", "letter", "text", "to", "udid"] {
        match &what[key] {
            Value::Null => {}
            Value::String(word) => words.push(word.clone()),
            value => words.push(number(value)),
        }
    }
    words.extend((what["beside"] == true).then(|| "beside".to_owned()));
    words.extend((one["all"] == true).then(|| "all".to_owned()));
    words.join(" ")
}

const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };

#[test]
fn a_touch_lands_on_the_same_point_whatever_the_way_the_device_is_held_or_folded() {
    let (mut desk, _stream) = Desk::live(json!({}));
    let size = |width: u64, height: u64| json!({ "width": width, "height": height });
    // upright and turned for both systems, then the three postures of the foldable
    let ways = [
        (json!({ "size": size(1206, 2622) }), 1206.0 / 2622.0),
        (json!({ "size": size(1206, 2622), "orientation": "landscape_left" }), 2622.0 / 1206.0),
        (json!({ "size": size(1080, 2400), "platform": "android" }), 1080.0 / 2400.0),
        (json!({ "size": size(1080, 2400), "platform": "android", "orientation": "landscape_left" }), 2400.0 / 1080.0),
        (json!({ "size": size(1100, 2500), "fold": "closed" }), 1100.0 / 2500.0),
        (json!({ "size": size(2100, 2300), "fold": "book" }), 2100.0 / 2300.0),
        (json!({ "size": size(2100, 2300), "fold": "open" }), 2100.0 / 2300.0),
    ];
    for (way, ratio) in ways {
        desk.says(&simulator("a", device("iPhone 18", way.clone())));
        let [_, _, width, height] = desk.rect(&format!("{SCREEN}-stage"));
        assert!((width / height - ratio).abs() < 0.01, "{way}: {width} × {height}");
        let (x, y) = desk.at(SCREEN, 0.25, 0.75);
        desk.rt.pointer_down(x, y);
        desk.rt.frame(1.0 / 60.0);
        desk.rt.pointer_up(x, y);
        assert_eq!(desk.said(), ["a touch begin 0.25 0.75", "a touch end 0.25 0.75"], "{way}");
    }
}

#[test]
fn a_drag_swipes_and_ends_at_the_edge_and_the_wheel_scrolls() {
    let (mut desk, _stream) = Desk::live(json!({}));
    let (from, to, out) = (desk.at(SCREEN, 0.5, 0.5), desk.at(SCREEN, 0.5, 0.25), desk.at(SCREEN, 0.5, -0.05));
    desk.rt.pointer_down(from.0, from.1);
    desk.rt.frame(1.0 / 60.0);
    desk.rt.pointer_move(to.0, to.1);
    desk.rt.frame(1.0 / 60.0);
    desk.rt.pointer_up(out.0, out.1);
    let said = desk.said();
    assert_eq!((said[0].as_str(), said.last().map(String::as_str)), ("a touch begin 0.5 0.5", Some("a touch end 0.5 0")), "{said:?}");
    assert!(said.contains(&"a touch move 0.5 0.25".to_owned()), "{said:?}");
    let [_, _, _, height] = desk.rect(&format!("{SCREEN}-stage"));
    desk.rt.wheel_xy(from.0, from.1, 0.0, -height / 4.0);
    assert_eq!(desk.said(), ["a wheel 0.5 0.5 0 0.25"], "in fractions of the screen, down is more");
}

#[test]
fn two_fingers_pinch_and_are_seen() {
    let (mut desk, _stream) = Desk::live(json!({}));
    let mods = if cfg!(target_os = "macos") { Mods { alt: true, ..Mods::NONE } } else { Mods { ctrl: true, cmd: true, ..Mods::NONE } };
    assert_eq!(PINCH_KEY, if cfg!(target_os = "macos") { "⌥" } else { "Ctrl" });
    let (x, y) = desk.at(SCREEN, 0.25, 0.25);
    let held = if cfg!(target_os = "macos") { PhysicalKeyCode::AltLeft } else { PhysicalKeyCode::ControlLeft };
    desk.rt.physical_input(PhysicalInput::Key { key: held, mods, pressed: true, repeat: false, text: None, consumed_mods: Mods::NONE });
    desk.rt.pointer_down(x, y);
    desk.settled();
    let ([own, ..], [other, ..]) = (desk.rect("finger-own"), desk.rect("finger-other"));
    assert!(other > own, "the second one is mirrored about the middle");
    desk.rt.pointer_up(x, y);
    desk.settled();
    assert_eq!(desk.said(), ["a pinch begin 0.25 0.25", "a pinch end 0.25 0.25"]);
    assert!(desk.rt.presented("finger-own").is_none());
}

#[test]
fn the_keys_and_the_clipboard_go_to_the_screen_that_was_touched() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.tap(&format!("{SCREEN}-stage"));
    desk.sent();
    desk.key(Key::Text("é".into()), Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Tab, Mods::NONE);
    desk.rt.paste("made up");
    assert_eq!(desk.said(), ["a text é", "a key Enter", "a key Tab", "a text made up"]);
    let shortcut = if cfg!(target_os = "macos") { Mods { cmd: true, logo: true, ..Mods::NONE } } else { Mods { cmd: true, ctrl: true, ..Mods::NONE } };
    desk.key(Key::Command('a'), shortcut);
    assert_eq!(desk.said(), ["a shortcut a"]);
    // the one way out by the keyboard
    desk.key(Key::Tab, SHIFT);
    desk.key(Key::Text("x".into()), Mods::NONE);
    assert!(desk.said().is_empty());
}

#[test]
fn a_finger_is_lifted_when_the_view_is_left() {
    let (mut desk, _stream) = Desk::live(json!({}));
    let (x, y) = desk.at(SCREEN, 0.5, 0.5);
    desk.rt.pointer_down(x, y);
    desk.rt.frame(1.0 / 60.0);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Thread)));
    desk.settled();
    assert_eq!(desk.said(), ["a touch begin 0.5 0.5", "a touch end 0.5 0.5"]);
    desk.rt.pointer_up(x, y);
    assert!(desk.said().is_empty(), "once");
    assert!(desk.rt.state.simulator.views.is_empty() && desk.rt.state.simulator.panels.is_empty());
}

#[test]
fn no_picture_is_asked_for_a_screen_nobody_sees() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.rt.set_live_visible(false);
    desk.until("the picture is left", |rt| rt.state.simulator.views.values().all(|view| !view.shows()));
    desk.asks_nothing();
    desk.rt.set_live_visible(true);
    assert_eq!(desk.asked().0, "/simulator/a/view");
    // another view of the session takes its place
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Thread)));
    desk.settled();
    desk.asks_nothing();
}

#[test]
fn a_picture_that_ends_is_asked_again_and_says_so_after_three_tries() {
    let words = &t().session.simulator;
    let (mut desk, stream) = Desk::live(json!({}));
    drop(stream);
    for _ in 0..3 {
        assert_eq!(desk.asked().0, "/simulator/a/view");
        assert!(!desk.reads(words.failed_text.picture));
    }
    desk.until("it says so", |rt| rt.presented("simulator-again").is_some());
    assert!(desk.reads(&(words.failed_title.picture)("iPhone 18")));
    desk.asks_nothing();
    desk.tap("simulator-again");
    let (_, stream) = desk.asked();
    desk.paint(&stream);
    desk.until("the picture is back", |rt| rt.state.simulator.views.values().all(screen::View::shows));
    assert!(desk.said().is_empty(), "the device itself is left alone");
}

#[test]
fn the_same_device_started_again_has_another_picture() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.says(&simulator("a", device("iPhone 18", json!({ "phase": "starting", "step": "boot", "since": 2000 }))));
    assert!(desk.reads(&(t().session.simulator.starts_title)("iPhone 18")));
    desk.asks_nothing();
    desk.says(&simulator("a", device("iPhone 18", json!({ "since": 2000 }))));
    assert_eq!(desk.asked().0, "/simulator/a/view");
}

/// Three devices side by side, and the server's ends of their pictures.
fn three() -> (Desk, Vec<TcpStream>) {
    let all = json!({ "a": device("One", json!({})), "a.1": device("Two", json!({})), "a.2": device("Three", json!({})) });
    let mut desk = Desk::new(json!({ "simulators": all }));
    let mut asked: Vec<(String, TcpStream)> = (0..3).map(|_| desk.asked()).collect();
    asked.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(asked.iter().map(|(address, _)| address.as_str()).collect::<Vec<_>>(), ["/simulator/a.1/view", "/simulator/a.2/view", "/simulator/a/view"]);
    desk.settled();
    (desk, asked.into_iter().map(|(_, stream)| stream).collect())
}

#[test]
fn all_together_a_button_and_a_touch_go_to_each_and_one_by_one_to_the_one_named() {
    let (mut desk, _streams) = three();
    desk.tap("simulator-home");
    desk.tap("simulator-panel-a.1-stage");
    assert_eq!(desk.said(), ["a home all", "a.1 touch begin 0.5 0.5 all", "a.1 touch end 0.5 0.5 all"]);
    // the bars are about the one touched last
    desk.tap("simulator-gestures-apart");
    desk.tap("simulator-home");
    desk.tap("simulator-name-a.2");
    desk.tap("simulator-home");
    desk.tap("simulator-panel-a-stage");
    assert_eq!(desk.said(), ["a.1 home", "a.2 home", "a touch begin 0.5 0.5", "a touch end 0.5 0.5"]);
    // kept while the view is elsewhere
    for view in [PanelView::Thread, PanelView::Simulator] {
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", view)));
        desk.settled();
    }
    desk.tap("simulator-home");
    assert_eq!(desk.said(), ["a home"]);
}

#[test]
fn a_device_beside_the_others_is_taken_away_and_no_more_than_three_are_put() {
    let (mut desk, _streams) = three();
    assert!(desk.rt.presented("simulator-add").is_none(), "three is the most");
    assert!(desk.rt.presented("simulator-remove-a").is_none(), "the session's own is turned off, with the others");
    desk.tap("simulator-remove-a.1");
    assert_eq!(desk.said(), ["a.1 stop"]);
    desk.says(&simulator("a.1", Value::Null));
    assert!(desk.rt.presented("simulator-name-a.1").is_none());
    desk.tap("simulator-add");
    assert_eq!(desk.said(), ["a devices"]);
    desk.says(&json!({ "t": "simulatorDevices", "devices": [
        { "udid": "One", "name": "One", "version": "iOS 27.3", "family": "iphone", "booted": true, "sessionId": "a", "last": false },
        { "udid": "Four", "name": "Four", "version": "iOS 27.3", "family": "ipad", "booted": false, "sessionId": null, "last": false },
    ] }));
    desk.tap("simulator-device-One");
    assert!(desk.said().is_empty(), "one of this session is not put beside itself");
    desk.tap("simulator-device-Four");
    assert_eq!(desk.said(), ["a start Four beside"]);
    // the bars are about the one that came
    desk.says(&simulator("a.1", device("Four", json!({ "family": "ipad" }))));
    assert_eq!(current(&desk.rt.state, "a"), "a.1");
}

#[test]
fn the_buttons_of_the_menu_reach_the_device() {
    let (mut desk, _stream) = Desk::live(json!({ "fold": "book" }));
    for (item, said) in [
        ("simulator-rotate", "a rotate"),
        ("simulator-lock", "a lock"),
        ("simulator-apps", "a appSwitcher"),
        ("simulator-fold-closed", "a fold closed"),
        ("simulator-fold-open", "a fold open"),
        ("simulator-stop", "a stop"),
    ] {
        desk.tap("simulator-more-a-trigger");
        desk.tap(item);
        assert_eq!(desk.said(), [said]);
        assert!(desk.rt.presented(item).is_none(), "{item} closes the menu");
    }
    // the volume is pressed several times over
    desk.tap("simulator-more-a-trigger");
    desk.tap("simulator-louder");
    desk.tap("simulator-louder");
    desk.tap("simulator-quieter");
    assert_eq!(desk.said(), ["a volumeUp", "a volumeUp", "a volumeDown"]);
}

#[test]
fn a_device_is_searched_for_picked_and_started() {
    let mut desk = Desk::new(json!({}));
    assert_eq!(desk.said(), ["a devices"]);
    let found = |name: &str, more: Value| {
        let mut found = json!({ "udid": name, "name": name, "version": "iOS 27.3", "family": "iphone", "booted": false, "sessionId": null, "last": false });
        found.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        found
    };
    desk.says(&json!({ "t": "simulatorDevices", "devices": [
        found("iPhone 18", json!({})), found("iPhone 17", json!({ "booted": true, "sessionId": "b" })), found("iPad mini", json!({ "version": "iOS 26.5", "family": "ipad" }))
    ] }));
    assert!(desk.reads(&(t().session.simulator.start)("iPhone 18")), "the newest iPhone is offered");
    desk.tap("simulator-choose");
    assert_eq!(desk.said(), ["a devices"], "asked again each time they are shown");
    assert!(desk.reads(&(t().session.simulator.taken_by)("Bea")));
    // the search has the keyboard at once
    desk.key(Key::Text("mini".into()), Mods::NONE);
    assert!(desk.rt.presented("simulator-device-iPhone 18").is_none());
    desk.tap("simulator-device-iPad mini");
    assert_eq!(desk.said(), ["a start iPad mini", "a devices"]);
    desk.tap("simulator-choose");
    desk.sent();
    desk.tap("simulator-device-iPhone 17");
    assert!(desk.said().is_empty(), "it is left to its session");
    desk.tap("simulator-device-iPhone 17-copy");
    assert_eq!(desk.said(), ["a copy iPhone 17", "a devices"]);
    desk.tap("simulator-choose");
    desk.tap("simulator-back");
    desk.tap("simulator-start");
    assert_eq!(desk.said().last().map(String::as_str), Some("a start iPhone 18"));
}

#[test]
fn what_is_missing_is_said() {
    let words = &t().session.simulator;
    let app = json!({ "a": { "apps": [{ "id": "x", "name": "Notes", "kind": "xcode" }], "chosen": "x", "phase": "idle", "configuration": "Debug", "bundleId": null } });
    for (support, title) in [("notMac", words.not_mac_title), ("intel", words.intel_title), ("noXcode", words.no_xcode_title)] {
        // an app of Apple's: Android cannot run it
        let mut desk = Desk::new(json!({ "simulatorSupport": support, "androidSupport": "ready", "simulatorApps": app }));
        assert!(desk.reads(title), "{support}: {}", desk.rt.accessibility_json());
        if support == "noXcode" {
            desk.tap("simulator-check");
            assert_eq!(desk.said(), ["a check"]);
        } else {
            desk.tap("simulator-browser");
            assert_eq!(desk.rt.state.state.desk.ui().panel("a"), PanelView::Browser);
        }
    }
}

#[test]
fn a_start_is_cancelled_and_a_failure_says_why_and_is_tried_again() {
    let words = &t().session.simulator;
    let mut desk = Desk::new(json!({ "simulators": { "a": device("iPhone 18", json!({ "phase": "starting", "step": "boot", "size": null })) } }));
    assert!(desk.reads(words.steps.boot) && desk.reads(words.starts_text));
    desk.tap("simulator-panel-a-starts-cancel");
    assert_eq!(desk.said(), ["a stop"]);
    for (reason, title) in [("timeout", words.failed_title.timeout), ("boot", words.failed_title.boot), ("picture", words.failed_title.picture), ("off", words.failed_title.off)] {
        desk.says(&simulator("a", device("iPhone 18", json!({ "phase": "failed", "size": null, "failure": { "reason": reason, "detail": "made up detail" } }))));
        assert!(desk.reads(&title("iPhone 18")) && desk.reads(words.failed_text.get(reason).unwrap()) && desk.reads("made up detail"), "{reason}");
    }
    desk.tap("simulator-panel-a-failed-retry");
    assert_eq!(desk.said(), ["a start iPhone 18"]);
    desk.tap("simulator-panel-a-failed-other");
    assert!(desk.rt.presented("simulator-picker").is_some());
}

#[test]
fn a_device_floats_out_of_its_panel_and_comes_back() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.tap("simulator-more-a-trigger");
    desk.tap("simulator-pip");
    assert_eq!(desk.asked().0, "/simulator/a/view", "the floating window has its own picture");
    desk.settled();
    let words = &t().session.simulator;
    assert!(desk.reads(&(words.pip_label)("Ada")));
    let [_, _, width, height] = desk.rect("pip-window");
    assert!(height > width * 1.5, "upright: {width} × {height}");
    assert!(desk.rt.presented("pip-mobile").is_none(), "a phone has no other format");
    desk.tap("simulator-pip-a-stage");
    assert_eq!(desk.said(), ["a touch begin 0.5 0.5", "a touch end 0.5 0.5"]);
    desk.says(&simulator("a", device("iPhone 18", json!({ "orientation": "landscape_left" }))));
    let [_, _, width, height] = desk.rect("pip-window");
    assert!(width > height, "turned: {width} × {height}");
    // its panel says where it is, and puts it back
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Simulator)));
    desk.settled();
    assert!(desk.reads(words.elsewhere_title.floating));
    desk.tap("simulator-away-a-back");
    assert!(desk.rt.presented("pip-window").is_none() && desk.rt.presented("simulator-panel-a-stage").is_some());
}

#[test]
fn its_name_is_among_those_above_the_floating_window() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.says(&simulator("b", device("iPad mini", json!({ "family": "ipad" }))));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_pip("b", SIMULATOR_LANE)));
    desk.settled();
    // four names are wider than a phone: the one shown comes into sight
    let ([left, _, width, _], [x, _, w, _]) = (desk.rect("pip-lanes"), desk.rect(&format!("pip-lane-b-{SIMULATOR_LANE}")));
    assert!(x >= left - 0.5 && x + w <= left + width + 0.5, "{x} + {w} in {left} + {width}");
    assert!(desk.rt.presented("simulator-pip-b").is_some() && desk.rt.presented(&format!("pip-lane-a-{SIMULATOR_LANE}")).is_some());
    desk.says(&simulator("b", Value::Null));
    assert!(desk.rt.presented("pip-window").is_none(), "it goes with its device");
}

#[test]
fn a_press_with_no_server_says_why_and_nothing_goes_later() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.settled();
    desk.tap("simulator-home");
    desk.tap("simulator-panel-a-stage");
    assert!(desk.reads(t().common.notices.not_connected));
    assert!(desk.said().is_empty());
    assert!(desk.rt.state.simulator.views.values().all(|view| !view.shows()), "its last picture does not pass for a live one");
}

#[test]
fn every_control_of_the_panel_has_a_name() {
    let (desk, _streams) = three();
    fn walk(node: &Value, unnamed: &mut Vec<String>) {
        let role = node["role"].as_str().unwrap_or_default();
        if ["button", "radio", "menu-item", "application", "image"].contains(&role) && node["name"].as_str().unwrap_or_default().is_empty() {
            unnamed.push(node.to_string());
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, unnamed));
    }
    let mut unnamed = vec![];
    walk(&serde_json::from_str(&desk.rt.accessibility_json().to_string()).unwrap(), &mut unnamed);
    assert_eq!(unnamed, Vec::<String>::new());
}

#[test]
fn a_device_in_a_window_of_its_own_is_touched_there_and_outlives_its_simulator() {
    let words = &t().session.simulator;
    let (mut desk, _stream) = Desk::live(json!({}));
    let target = OutTarget::Browser { session_id: "a".into(), lane: SIMULATOR_LANE as u8 };
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.pop_out(&target)));
    desk.settled();
    let key = snowkite_core::state::layout::out::out_key(&target);
    let shown = |desk: &mut Desk| {
        desk.rt.with_window(&key, |out| {
            for _ in 0..3 {
                out.frame(1.0 / 60.0);
                out.settle_all();
            }
            (out.presented("simulator-out-a-stage").map(|stage| stage.0), out.accessibility_json().to_string())
        })
    };
    let (stage, tree) = shown(&mut desk).expect("the window");
    let [x, y, w, h] = stage.expect("its screen");
    assert!(tree.contains(&(words.pip_label)("Ada")) && !tree.contains(t().session.browser.address), "{tree}");
    assert_eq!(desk.asked().0, "/simulator/a/view");
    desk.rt.with_window(&key, |out| {
        out.pointer_down(x + w / 4.0, y + h / 2.0);
        out.frame(1.0 / 60.0);
        out.pointer_up(x + w / 4.0, y + h / 2.0);
        out.frame(1.0 / 60.0);
    });
    assert_eq!(desk.said(), ["a touch begin 0.25 0.5", "a touch end 0.25 0.5"]);
    // its panel does not show it twice
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Simulator)));
    desk.settled();
    assert!(desk.reads(words.elsewhere_title.out));
    desk.says(&simulator("a", Value::Null));
    assert!(shown(&mut desk).expect("still there").1.contains(words.none_here));
}

fn answer(mut stream: TcpStream, status: &str, body: &[u8]) {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
    stream.write_all(body).unwrap();
}

#[test]
fn a_picture_of_the_device_goes_to_the_message_even_once_the_panel_is_left() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.tap("simulator-capture");
    let (address, shot) = desk.asked();
    assert_eq!(address, "/simulator/a/shot");
    // one at a time
    desk.tap("simulator-capture");
    desk.asks_nothing();
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Thread)));
    desk.settled();
    answer(shot, "200 OK", PNG);
    desk.until("the picture", |rt| rt.state.message_box.attached("a").0.is_some_and(|images| images.len() == 1));
    assert!(desk.reads(&format!("{}.png", t().session.simulator.capture_name)));
}

#[test]
fn a_picture_that_could_not_be_taken_says_so_and_can_be_asked_again() {
    let (mut desk, _stream) = Desk::live(json!({}));
    desk.tap("simulator-capture");
    let (_, shot) = desk.asked();
    answer(shot, "500 Oops", b"");
    desk.until("it says so", |rt| rt.accessibility_json().to_string().contains(t().session.simulator.capture_failed));
    assert!(!desk.rt.state.message_box.has_files("a"));
    desk.tap("simulator-capture");
    assert_eq!(desk.asked().0, "/simulator/a/shot");
}
