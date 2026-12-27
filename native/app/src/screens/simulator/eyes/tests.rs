use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::t;

use crate::{Snowkite, app as app_of};

/// The whole window with the simulator of the session `a` open, on news the test gives. Its clock goes by the frames.
pub(in crate::screens::simulator) struct Desk {
    pub rt: Runtime<Snowkite>,
    pub up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

pub(in crate::screens::simulator) fn device(more: Value) -> Value {
    let mut device = json!({
        "udid": "U1", "name": "iPhone 18", "version": "iOS 27.3", "family": "iphone", "phase": "live", "step": "picture", "since": 1000, "owned": true,
        "orientation": "portrait", "size": { "width": 1000, "height": 2000 }, "pointer": null, "act": null, "film": null, "video": null
    });
    device.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    device
}

impl Desk {
    pub fn new(link: Option<Link>, device: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = app_of(Snowkite::new(outbox, news, link, None)).headless_runtime((1600., 1000.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, up, sent };
        desk.hello(&device);
        desk.rt.update(|app, tx| {
            app.show("a", tx);
            app.act(tx, |desk| desk.set_panel("a", PanelView::Simulator));
        });
        desk.settled();
        desk.said();
        desk
    }

    pub fn hello(&mut self, device: &Value) {
        self.up.store(true, Ordering::Relaxed);
        self.says(json!({
            "t": "hello", "browserAvailable": true, "simulatorSupport": "ready", "androidSupport": "noSdk", "iosFolders": ["/w"], "simulators": { "a": device },
            "simulatorApps": { "a": { "apps": [{ "id": "x", "name": "Notes", "kind": "xcode" }], "chosen": "x", "phase": "idle", "configuration": "Debug", "bundleId": "com.example.notes" } },
            "sessions": [{ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }]
        }));
    }

    pub fn device(&mut self, more: Value) {
        self.says(json!({ "t": "simulator", "sessionId": "a", "simulator": device(more) }));
    }

    pub fn says(&mut self, message: Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.settled();
    }

    /// The server is gone.
    pub fn lost(&mut self) {
        self.up.store(false, Ordering::Relaxed);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.settled();
    }

    pub fn settled(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    pub fn wait(&mut self, seconds: f64) {
        self.rt.frame(seconds as _);
        self.settled();
    }

    /// The messages about the simulator sent since the last time, less what is the same in all.
    pub fn said(&mut self) -> Vec<Value> {
        let sent: Vec<Value> = self.sent.try_iter().map(|one| serde_json::from_str(&one).unwrap()).collect();
        sent.into_iter().filter(|one| one["t"] == "simulator" || one["t"] == "simulatorSettings").map(|one| one["action"].clone()).collect()
    }

    pub fn there(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    pub fn tap(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn: {}", self.rt.accessibility_json())).0;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.settled();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::NONE });
        self.settled();
    }

    pub fn write(&mut self, words: &str) {
        self.key(Key::Text(words.into()));
    }

    pub fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).unwrap()
    }

    pub fn reads(&self, words: &str) -> bool {
        self.tree().to_string().contains(json!(words).to_string().trim_matches('"'))
    }

    /// The element of the accessibility tree with this key.
    pub fn node(&self, key: &str) -> Option<Value> {
        fn find(node: &Value, key: &str) -> Option<Value> {
            if node["key"] == key { Some(node.clone()) } else { node["children"].as_array()?.iter().find_map(|child| find(child, key)) }
        }
        find(&self.tree(), key)
    }

    /// Every control that a screen reader would find with no name.
    pub fn unnamed(&self) -> Vec<String> {
        fn walk(node: &Value, unnamed: &mut Vec<String>) {
            let role = node["role"].as_str().unwrap_or_default();
            let control = ["button", "radio", "switch", "slider", "textbox", "text-field", "text-input", "menu-item", "menu-item-radio", "dialog"].contains(&role);
            // the box round a field names nothing: the field inside does
            let holds = node["children"].as_array().is_some_and(|children| !children.is_empty());
            if control && !holds && node["name"].as_str().unwrap_or_default().is_empty() {
                unnamed.push(node.to_string());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, unnamed));
        }
        let mut unnamed = vec![];
        walk(&self.tree(), &mut unnamed);
        unnamed
    }
}

fn asks() -> Value {
    json!({ "kind": "elements" })
}

fn element(kind: &str, label: &str, value: &str, named: bool, y: f64) -> Value {
    json!({ "type": kind, "role": kind, "label": label, "value": value, "named": named, "enabled": true, "x": 0.1, "y": y, "width": 0.5, "height": 0.1 })
}

fn found(elements: Value) -> Value {
    json!({ "t": "simulatorElements", "sessionId": "a", "udid": "U1", "elements": elements })
}

fn some() -> Value {
    found(json!([element("Button", "Log in", "", true, 0.1), element("TextField", "Name", "Ada", true, 0.3), element("Image", "", "", false, 0.5)]))
}

#[test]
fn the_elements_are_read_again_only_while_they_are_shown() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.wait(3.0);
    assert_eq!(desk.said(), [json!(null); 0], "nobody looks at them");
    desk.tap("simulator-elements-a");
    assert_eq!(desk.said(), [asks()]);
    assert!(desk.reads(words.reading) && desk.reads(words.title));
    desk.wait(3.0);
    assert!(desk.said().is_empty(), "not asked twice before an answer");
    desk.says(some());
    assert!(desk.reads("Log in") && desk.reads("Name, Ada") && desk.reads(words.unnamed) && !desk.reads(words.reading));
    assert!(desk.reads(words.roles.text_field), "its kind in the user's language");
    desk.wait(1.3);
    assert!(desk.said().is_empty());
    desk.wait(0.2);
    assert_eq!(desk.said(), [asks()], "a second and a half after the answer");
    // the settings are in the place of the screen
    desk.tap("simulator-settings-a");
    desk.says(some());
    desk.said();
    desk.wait(5.0);
    assert!(desk.said().is_empty());
    desk.tap("simulator-settings-a");
    assert_eq!(desk.said(), [asks()], "from nothing");
    assert!(desk.reads(words.reading));
    desk.says(some());
    desk.tap("simulator-elements-a");
    desk.wait(5.0);
    assert!(desk.said().is_empty() && !desk.there("simulator-elements-list-a") && !desk.there("simulator-marks"));
}

#[test]
fn ios_does_not_tell_is_said_only_after_six_seconds() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    for _ in 0..3 {
        desk.wait(1.5);
        desk.says(found(json!(null)));
        assert!(desk.reads(words.reading) && !desk.reads(words.none), "it wakes");
    }
    desk.wait(1.6);
    desk.says(found(json!(null)));
    assert!(desk.reads(words.none) && desk.reads(words.none_text) && !desk.reads(words.reading));
    desk.says(some());
    assert!(desk.reads("Log in"));
}

#[test]
fn another_device_or_a_turn_starts_from_nothing() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    let mut other = some();
    other["udid"] = json!("U2");
    desk.says(other);
    assert!(desk.reads(words.reading), "those of the device before");
    desk.says(some());
    assert!(desk.reads("Log in"));
    desk.said();
    desk.device(json!({ "orientation": "landscape_left" }));
    assert!(desk.reads(words.reading) && desk.said() == [asks()]);
    desk.says(some());
    desk.device(json!({ "udid": "U2", "orientation": "landscape_left" }));
    assert!(desk.reads(words.reading) && desk.said() == [asks()]);
}

#[test]
fn a_server_that_leaves_takes_the_elements_and_they_are_asked_once_it_is_back() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    desk.says(some());
    desk.said();
    desk.lost();
    desk.wait(5.0);
    assert!(!desk.reads("Log in"), "what was read may be gone");
    assert!(desk.said().is_empty() && !desk.reads(t().common.notices.not_connected), "nobody asked for anything");
    desk.hello(&device(json!({})));
    assert_eq!(desk.said(), [asks()]);
    assert!(desk.reads(words.reading));
}

#[test]
fn each_is_numbered_on_the_picture_and_lit_from_its_line_by_the_pointer_and_the_keyboard() {
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    desk.says(some());
    let [left, top, width, height] = desk.rt.presented("simulator-panel-a-stage").unwrap().0;
    let [x, y, w, h] = desk.rt.presented("simulator-mark-1").unwrap().0;
    for (is, wanted) in [(x, left + 0.1 * width), (y, top + 0.3 * height), (w, 0.5 * width), (h, 0.1 * height)] {
        assert!((is - wanted).abs() < 1.0, "{is} for {wanted}");
    }
    let marked = |desk: &Desk| desk.rt.state.simulator_eyes.marked("a");
    assert_eq!(marked(&desk), None);
    let [x, y, w, h] = desk.rt.presented("simulator-element-2").unwrap().0;
    desk.rt.pointer_move(x + w / 2.0, y + h / 2.0);
    desk.settled();
    assert_eq!(marked(&desk), Some(2));
    desk.tap("simulator-element-0");
    assert_eq!(marked(&desk), Some(0));
    desk.key(Key::Tab);
    assert_eq!(marked(&desk), Some(1), "the next one, by the keyboard");
    // the way out gives the keyboard back to its button
    desk.tap("simulator-elements-close");
    assert!(!desk.there("simulator-element-0"));
    desk.key(Key::Enter);
    assert!(desk.there("simulator-elements-list-a"), "Enter opens them again");
    assert_eq!(marked(&desk), None);
}

#[test]
fn those_without_a_name_are_told_by_the_reader_of_the_device() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    desk.says(some());
    assert!(desk.reads(&(words.warning)(1.0, "VoiceOver")));
    desk.device(json!({ "platform": "android" }));
    assert!(desk.reads(&(words.warning)(1.0, "TalkBack")));
    desk.says(found(json!([element("Button", "Log in", "", true, 0.1)])));
    assert!(!desk.reads(&(words.warning)(1.0, "TalkBack")));
    assert_eq!(desk.unnamed(), [""; 0]);
}
