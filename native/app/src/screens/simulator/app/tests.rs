//! The app of a folder in the panel of the simulator, in the whole window, on news the test gives and an outbox that keeps
//! what it is sent.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rune::Key;
use serde_json::{Value, json};
use snowkite_core::net::link::{self, Link, News, Outbox};
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::t;

use crate::testing::Window;

struct Desk {
    window: Window,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
    /// the screen said an app can be dropped there, at the last drop
    dragged: bool,
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as f64
}

fn more(mut value: Value, more: &Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    value
}

/// The app of the folder of `a`.
fn launched(changed: Value) -> Value {
    let app = json!({
        "apps": [{ "id": ".:Hikes", "name": "Hikes", "kind": "expo" }, { "id": "ios:Tides", "name": "Tides", "kind": "xcode" }], "chosen": ".:Hikes",
        "configuration": "Debug", "bundleId": null, "relaunch": false, "outdated": false, "phase": "idle", "step": null, "file": "", "since": 1000, "took": 0,
        "failure": null, "errors": [], "output": "", "metro": null, "beside": {}, "warned": 0, "failed": 0
    });
    json!({ "t": "simulatorApp", "sessionId": "a", "app": more(app, &changed) })
}

fn device(changed: Value) -> Value {
    let device = json!({
        "udid": "U1", "name": "iPhone 18", "version": "iOS 27.3", "family": "iphone", "phase": "live", "step": "picture", "since": 1000, "owned": true,
        "orientation": "portrait", "size": { "width": 1000, "height": 2000 }, "pointer": null, "act": null, "film": null, "video": null
    });
    json!({ "t": "simulator", "sessionId": "a", "simulator": more(device, &changed) })
}

fn log_lines(lines: impl IntoIterator<Item = (u64, &'static str, String)>) -> Value {
    let entries: Vec<Value> = lines.into_iter().map(|(n, level, text)| json!({ "n": n, "at": 1_797_984_000_000_u64 + n, "level": level, "text": text })).collect();
    json!({ "t": "simulatorLog", "sessionId": "a", "entries": entries, "cleared": false })
}

/// 2 × 1: a red pixel, a blue one.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 207, 0,
    4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const RUN: &str = "simulator-app-run-a";
const STATUS: &str = "simulator-app-status-a";
const LOG: &str = "simulator-app-log-a";
const LINES: &str = "simulator-app-lines-a";

impl Desk {
    /// The panel of session `a` open on a device that runs, and `app` said of its folder.
    fn new(app: Value) -> Self {
        let mut desk = Self::of(json!({}));
        desk.hears(&device(json!({})));
        desk.hears(&app);
        desk.said();
        desk
    }

    fn of(session: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let mut desk = Self { window: Window::new(outbox), up, sent, dragged: false };
        desk.window.rt.window_focus(true);
        let a = more(json!({ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }), &session);
        desk.hears(&json!({ "t": "hello", "simulatorSupport": "ready", "androidSupport": "ready", "iosFolders": ["/w"], "sessions": [a] }));
        desk.window.rt.update(|app, tx| {
            app.show("a", tx);
            app.act(tx, |desk| desk.set_panel("a", PanelView::Simulator));
        });
        desk.window.frame();
        desk
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.window.rt.update(|app, tx| link::news(&text).for_each(|one| app.hear(one, tx)));
        self.window.frame();
    }

    /// Time goes by: a list settled at once is not let go by the wheel.
    fn wait(&mut self) {
        for _ in 0..90 {
            self.window.rt.frame(1.0 / 60.0);
        }
    }

    /// What was asked of the app, in short: its session, what, and the rest.
    fn said(&mut self) -> Vec<Value> {
        self.window.frame();
        let sent = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).unwrap());
        sent.filter(|one| one["t"] == "simulatorApp").map(|mut one| if one["sessionId"] == "a" { one["action"].take() } else { one }).collect()
    }

    fn there(&self, key: &str) -> bool {
        self.window.rt.presented(key).is_some()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.window.rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn: {}", self.window.rt.accessibility_json())).0
    }

    fn tap(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        self.window.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.window.rt.frame(1.0 / 60.0);
        self.window.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.window.frame();
    }

    /// The keyboard goes to `key`, and presses it.
    fn enter(&mut self, key: &str) {
        let to = key.to_owned();
        self.window.rt.update(move |_, tx| tx.focus(to, true));
        self.window.frame();
        assert!(self.held().is_some_and(|held| held.ends_with(key)), "{key} takes the keyboard, not {:?}", self.held());
        self.window.key(Key::Enter, false);
    }

    /// What has the keyboard.
    fn held(&self) -> Option<String> {
        self.window.rt.core().focused_key().map(|key| key.to_string())
    }

    fn reads(&self, words: &str) -> bool {
        let words = json!(words).to_string();
        self.window.rt.accessibility_json().to_string().contains(words.trim_matches('"'))
    }

    /// How far the bar says the launch is.
    fn share(&self) -> Option<f64> {
        fn find(node: &Value) -> Option<f64> {
            if node["key"].as_str().is_some_and(|key| key.starts_with("simulator-app-progress")) {
                return node["range"][0].as_f64();
            }
            node["children"].as_array().into_iter().flatten().find_map(find)
        }
        find(&serde_json::from_str(&self.window.rt.accessibility_json().to_string()).unwrap())
    }

    fn draft(&self) -> String {
        self.window.rt.state.message_box.text("a").to_owned()
    }
}

#[test]
fn the_app_of_the_folder_is_looked_for_as_the_panel_opens_and_once_the_server_is_back() {
    let mut desk = Desk::of(json!({}));
    let asked = [json!({ "kind": "look" }), json!({ "kind": "readLog" })];
    assert_eq!(desk.said(), asked);
    desk.hears(&device(json!({})));
    assert!(desk.said().is_empty(), "once");
    desk.up.store(false, Ordering::SeqCst);
    desk.window.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.window.frame();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&json!({ "t": "hello", "simulatorSupport": "ready", "sessions": [{ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }] }));
    assert_eq!(desk.said(), asked);
    for held in [json!({ "untrusted": true }), json!({ "resting": true }), json!({ "state": "closed" })] {
        assert!(Desk::of(held.clone()).said().is_empty(), "{held}");
    }
}

#[test]
fn a_folder_without_an_app_has_no_bar() {
    let desk = Desk::new(launched(json!({ "apps": [], "chosen": null })));
    assert!(desk.there("simulator-picked") && !desk.there(RUN));
}

#[test]
fn an_app_is_run_stopped_reloaded_and_run_again_from_one_button() {
    let mut desk = Desk::new(launched(json!({})));
    let words = &t().session.simulator.app;
    assert!(desk.reads(words.may_run) && desk.reads(words.launch_short));
    desk.enter(RUN);
    assert_eq!(desk.said(), [json!({ "kind": "launch" })]);
    desk.hears(&launched(json!({ "phase": "launching", "step": "device", "since": now() })));
    assert!(desk.held().is_some_and(|held| held.ends_with(RUN)), "the keyboard stays on it: {:?}", desk.held());
    desk.enter(RUN);
    assert_eq!(desk.said(), [json!({ "kind": "stop" })]);
    desk.hears(&launched(json!({ "phase": "running" })));
    assert!(desk.reads(words.reload));
    desk.tap(RUN);
    assert_eq!(desk.said(), [json!({ "kind": "reload" })]);
    // the app open is not the one chosen: only a build shows it
    desk.hears(&launched(json!({ "phase": "running", "outdated": true })));
    assert!(desk.reads(words.again) && !desk.reads(words.hints.reload));
    desk.enter("simulator-app-stop-a");
    assert_eq!(desk.said(), [json!({ "kind": "stop" })]);
    // it stopped, and its button with it
    desk.hears(&launched(json!({ "phase": "stopped" })));
    desk.window.frame();
    assert!(!desk.there("simulator-app-stop-a") && desk.held().is_some_and(|held| held.ends_with(RUN)), "{:?}", desk.held());
}

#[test]
fn a_launch_says_its_step_and_the_time_left_from_a_past_one() {
    let mut desk = Desk::new(launched(json!({})));
    let words = &t().session.simulator.app;
    let at =
        |spent: f64, usual: Value, step: &str| launched(json!({ "phase": "launching", "step": step, "since": now() - spent, "built": 12, "file": "App.swift", "usual": usual }));
    let usual = json!({ "ms": 100_000, "built": 40, "whole": false });
    desk.hears(&at(20_000.0, usual.clone(), "compile"));
    assert!(desk.reads(&(words.about)(90.0)), "{}", desk.window.rt.accessibility_json());
    assert!(desk.reads(&(words.step_of)(words.steps.compile, 5.0, 7.0)) && desk.reads(&(words.compiling)("App.swift")));
    assert!(desk.share().is_some_and(|share| (20.0..=22.0).contains(&share)), "{:?}", desk.share());
    // the last ten seconds are counted
    desk.hears(&at(95_500.0, usual.clone(), "install"));
    assert!([4.0, 5.0].iter().any(|left| desk.reads(&(words.about)(*left))));
    // longer than the last time: how long, and never as over
    desk.hears(&at(130_000.0, usual, "open"));
    assert!(desk.reads(&(words.since)(&(words.elapsed)(130.0))) || desk.reads(&(words.since)(&(words.elapsed)(131.0))));
    assert_eq!(desk.share(), Some(97.0));
}

#[test]
fn a_launch_no_past_one_tells_of_makes_nothing_up() {
    let mut desk = Desk::new(launched(json!({})));
    let words = &t().session.simulator.app;
    desk.hears(&launched(json!({ "phase": "launching", "step": "compile", "since": now() - 20_000.0, "built": 12, "usual": null })));
    assert_eq!(desk.share(), None);
    assert!([20.0, 21.0].iter().any(|spent| desk.reads(&(words.no_estimate)(&(words.elapsed)(*spent)))));
    assert!(desk.reads(&(words.built)(12.0, false)));
}

#[test]
fn the_bar_never_goes_back() {
    let mut desk = Desk::new(launched(json!({})));
    let since = now() - 30_000.0;
    let at = |ms: u64| launched(json!({ "phase": "launching", "step": "compile", "since": since, "usual": { "ms": ms, "built": 1, "whole": false } }));
    desk.hears(&at(50_000));
    let before = desk.share().unwrap_or_else(|| panic!("{}", desk.window.rt.accessibility_json()));
    // more is compiled than the last time
    desk.hears(&at(200_000));
    assert!(desk.share().unwrap() >= before && before >= 60.0);
}

fn wrong(changed: Value) -> Value {
    let errors = json!([
        { "file": "src/App.swift", "line": 15, "message": "Cannot find x", "code": "let y = x" },
        { "file": "/outside/Lib.swift", "line": 3, "message": "No such module", "code": "" },
        { "file": "", "line": 0, "message": "No profile", "code": "" },
    ]);
    launched(more(json!({ "phase": "failed", "failure": "build", "since": 5000, "took": 61_000, "errors": errors, "output": "the whole output" }), &changed))
}

#[test]
fn a_launch_that_failed_shows_its_errors_opens_their_file_and_asks_the_session() {
    let mut desk = Desk::new(wrong(json!({})));
    let words = &t().session.simulator.app;
    assert!(desk.reads(&format!("{} {}", (words.errors)(3.0), (words.after)(&(words.elapsed)(61.0)))));
    for said in [words.failed_title.build, "src/App.swift:15", "Cannot find x", "let y = x", "/outside/Lib.swift:3", "No profile"] {
        assert!(desk.reads(said), "{said}");
    }
    assert!(desk.there("simulator-app-error-a-0") && !desk.there("simulator-app-error-a-1"), "one outside the folder does not open");
    // the output in the place of the errors
    desk.enter("simulator-app-output-a");
    assert!(desk.reads("the whole output") && !desk.there("simulator-app-error-a-0"));
    desk.tap("simulator-app-output-a");
    // closed, and opened from the bar
    desk.enter("simulator-app-trouble-close-a");
    assert!(!desk.reads("No profile") && desk.held().is_some_and(|held| held.ends_with(STATUS)));
    desk.window.key(Key::Enter, false);
    assert!(desk.reads("No profile"));
    // what is typed stays
    desk.window.rt.update(|app, tx| {
        let effects = app.state.write_draft("a", "Hello");
        app.apply(effects, tx);
    });
    desk.tap("simulator-app-fix-a");
    let trouble = "src/App.swift:15 Cannot find x\n/outside/Lib.swift:3 No such module\nNo profile";
    assert_eq!(desk.draft(), format!("Hello\n\n{}", (words.ask_failed)("Hikes", words.failed_title.build, trouble)));
    desk.tap("simulator-app-error-a-0");
    let asked: Vec<Value> = desk.sent.try_iter().map(|one| serde_json::from_str(&one).unwrap()).filter(|one: &Value| one["t"] == "readFile").collect();
    assert!(!asked.is_empty() && asked.iter().all(|one| *one == json!({ "t": "readFile", "sessionId": "a", "path": "src/App.swift" })), "{asked:?}");
    assert_eq!(desk.window.rt.state.state.desk.ui().panel("a"), PanelView::Files);
}

#[test]
fn errors_closed_stay_so_until_another_launch_fails() {
    let mut desk = Desk::new(wrong(json!({})));
    desk.tap("simulator-app-trouble-close-a");
    desk.hears(&wrong(json!({ "warned": 1 })));
    assert!(!desk.there("simulator-app-trouble-a"));
    desk.hears(&wrong(json!({ "since": 9000 })));
    assert!(desk.there("simulator-app-trouble-a"));
}

#[test]
fn an_app_that_stops_by_itself_says_so_and_its_log_tells_the_session() {
    let mut desk = Desk::new(launched(json!({ "phase": "running" })));
    let words = &t().session.simulator.app;
    desk.hears(&log_lines([(1, "info", "started".into()), (2, "error", "Fatal error".into())]));
    desk.hears(&launched(json!({ "phase": "crashed", "since": 7000, "output": "printed", "failed": 1 })));
    assert!(desk.reads(words.crashed_text) && desk.reads(words.phases.crashed));
    desk.tap("simulator-app-fix-a");
    assert_eq!(desk.draft(), (words.ask_crashed)("Hikes", "Fatal error"));
    // the modules that are missing are said in words, not with the output of a tool
    desk.hears(&wrong(json!({ "failure": "modules", "errors": [] })));
    assert!(desk.reads(words.modules_text) && !desk.reads("the whole output"));
}

#[test]
fn the_log_is_narrowed_searched_frozen_and_cleared() {
    let mut desk = Desk::new(launched(json!({ "phase": "running", "warned": 1, "failed": 1 })));
    let words = &t().session.simulator.app;
    desk.enter(LOG);
    assert!(desk.reads(words.empty_log));
    desk.hears(&log_lines([(1, "info", "GET /hikes".into()), (2, "error", "Hike not found".into()), (3, "warn", "no picture".into())]));
    let shown = |desk: &Desk| ["GET /hikes", "Hike not found", "no picture", "one more"].map(|line| desk.reads(line));
    assert_eq!(shown(&desk), [true, true, true, false]);
    desk.tap("simulator-app-levels-a-error");
    assert_eq!(shown(&desk), [false, true, false, false]);
    desk.tap("simulator-app-levels-a-all");
    desk.enter("simulator-app-search-a");
    for letter in "HIKE".chars() {
        desk.window.key(Key::Text(letter.to_string()), false);
    }
    assert_eq!(shown(&desk), [true, true, false, false]);
    desk.window.key(Key::Text("?".into()), false);
    assert!(desk.reads(words.no_log_match));
    desk.window.key(Key::Escape, false);
    assert_eq!(shown(&desk), [true, true, true, false]);
    assert!(desk.held().is_some_and(|held| held.ends_with("simulator-app-search-a")), "{:?}", desk.held());
    desk.tap("simulator-app-freeze-a");
    desk.hears(&log_lines([(4, "info", "one more".into())]));
    assert_eq!(shown(&desk), [true, true, true, false]);
    desk.tap("simulator-app-freeze-a");
    assert_eq!(shown(&desk), [true, true, true, true]);
    desk.said();
    desk.tap("simulator-app-ask-a");
    assert_eq!(desk.draft(), (words.ask_log)("Hikes", "Hike not found"));
    desk.tap("simulator-app-clear-a");
    assert_eq!(desk.said(), [json!({ "kind": "clearLog" })]);
    desk.hears(&json!({ "t": "simulatorLog", "sessionId": "a", "entries": [], "cleared": true }));
    assert!(desk.reads(words.empty_log));
    desk.enter("simulator-app-log-close-a");
    assert!(!desk.there("simulator-app-journal-a") && desk.held().is_some_and(|held| held.ends_with(LOG)));
}

#[test]
fn the_errors_go_over_the_log_and_the_button_of_the_log_shows_it_again() {
    let mut desk = Desk::new(launched(json!({ "phase": "running" })));
    desk.tap(LOG);
    desk.hears(&wrong(json!({})));
    assert!(desk.there("simulator-app-trouble-a") && !desk.there("simulator-app-journal-a"));
    desk.tap(LOG);
    assert!(!desk.there("simulator-app-trouble-a") && desk.there("simulator-app-journal-a"));
}

#[test]
fn one_sheet_shows_at_a_time_the_elements_of_the_screen_too() {
    let mut desk = Desk::new(launched(json!({ "phase": "running" })));
    let shown = |desk: &Desk| {
        let elements = desk.window.rt.state.simulator_eyes.sheets.contains_key("a");
        (elements, desk.there("simulator-app-journal-a"), desk.there("simulator-app-trouble-a"))
    };
    desk.tap(LOG);
    desk.tap("simulator-elements-a");
    assert_eq!(shown(&desk), (true, false, false));
    desk.tap(LOG);
    assert_eq!(shown(&desk), (false, true, false));
    desk.tap("simulator-elements-a");
    // a launch that fails is seen
    desk.hears(&wrong(json!({})));
    assert_eq!(shown(&desk), (false, false, true));
    desk.tap("simulator-elements-a");
    assert_eq!(shown(&desk), (true, false, false));
    desk.tap(STATUS);
    assert_eq!(shown(&desk), (false, false, true));
    desk.tap(STATUS);
    assert_eq!(shown(&desk), (false, false, false));
    // from the apps installed, back to the screen
    desk.tap("simulator-app-installed-a");
    desk.tap("simulator-elements-a");
    assert!(shown(&desk).0 && !desk.there("simulator-app-list-a"));
}

#[test]
fn ten_thousand_lines_come_and_scroll_without_a_pause() {
    let mut desk = Desk::new(launched(json!({ "phase": "running" })));
    desk.tap(LOG);
    let mut longest = Duration::ZERO;
    let mut timed = |desk: &mut Desk, act: &mut dyn FnMut(&mut Desk)| {
        let start = Instant::now();
        act(desk);
        longest = longest.max(start.elapsed());
    };
    for part in 0..100_u64 {
        let lines = log_lines((0..100).map(|at| (part * 100 + at + 1, "info", format!("line {}: {}", part * 100 + at + 1, "words ".repeat(20)))));
        timed(&mut desk, &mut |desk| desk.hears(&lines));
    }
    let end = |desk: &Desk| desk.window.rt.scroll_at_bottom(LINES);
    assert!(end(&desk) == Some(true) && desk.reads("line 10000:"), "it follows");
    let [x, y, w, h] = desk.rect(LINES);
    desk.window.rt.set_wheel_glide(false);
    desk.wait();
    for _ in 0..60 {
        timed(&mut desk, &mut |desk| {
            desk.window.rt.wheel(x + w / 2.0, y + h / 2.0, 400.0);
            desk.window.rt.frame(1.0 / 60.0);
        });
    }
    desk.wait();
    assert_eq!(end(&desk), Some(false));
    // held where it is while the user reads higher up
    let text = log_lines([(10_001, "info", "the last one".into())]).to_string();
    desk.window.rt.update(|app, tx| link::news(&text).for_each(|one| app.hear(one, tx)));
    desk.wait();
    assert!(end(&desk) == Some(false) && !desk.reads("the last one"));
    // a build with checks on a busy machine: what a release does is measured by hand
    assert!(longest < Duration::from_millis(500), "{longest:?}");
    eprintln!("longest pause: {longest:?}");
}

fn installed(running: bool) -> Value {
    json!({ "t": "installedApps", "sessionId": "a", "apps": [
        { "bundleId": "com.example.hikes", "name": "Hikes", "version": "1.2", "own": true, "running": running },
        { "bundleId": "com.apple.Maps", "name": "Maps", "version": "", "own": false, "running": false },
    ] })
}

#[test]
fn the_apps_installed_are_opened_closed_removed_and_one_is_picked() {
    let mut desk = Desk::new(launched(json!({ "phase": "running" })));
    let words = &t().session.simulator.app;
    desk.enter("simulator-app-installed-a");
    assert_eq!(desk.said(), [json!({ "kind": "installed" })]);
    assert!(desk.held().is_some_and(|held| held.ends_with("simulator-app-back-a")), "{:?}", desk.held());
    desk.hears(&installed(false));
    assert!(desk.reads(words.yours) && desk.reads("com.example.hikes · 1.2") && !desk.there("simulator-app-remove-com.apple.Maps"));
    desk.enter("simulator-app-first-com.example.hikes");
    assert_eq!(desk.said(), [json!({ "kind": "open", "bundleId": "com.example.hikes" })]);
    desk.hears(&installed(true));
    desk.enter("simulator-app-first-com.example.hikes");
    assert_eq!(desk.said(), [json!({ "kind": "close", "bundleId": "com.example.hikes" })]);
    // removed once confirmed only
    desk.enter("simulator-app-remove-com.example.hikes");
    assert!(desk.reads(words.keep) && desk.said().is_empty());
    assert!(desk.held().is_some_and(|held| held.ends_with("simulator-app-first-com.example.hikes")), "on what keeps it");
    desk.window.key(Key::Enter, false);
    assert!(!desk.reads(words.keep) && desk.said().is_empty());
    desk.tap("simulator-app-remove-com.example.hikes");
    desk.tap("simulator-app-remove-com.example.hikes");
    assert_eq!(desk.said(), [json!({ "kind": "uninstall", "bundleId": "com.example.hikes" })]);
    desk.tap("simulator-app-install-a");
    assert_eq!(desk.said(), [json!({ "kind": "pick" })]);
    // a launch puts another one there: asked again once it is over
    desk.hears(&launched(json!({ "phase": "launching", "since": now() })));
    assert!(desk.said().is_empty());
    desk.hears(&launched(json!({ "phase": "running" })));
    assert_eq!(desk.said(), [json!({ "kind": "installed" })]);
    desk.enter("simulator-app-back-a");
    assert!(desk.there(RUN) && desk.held().is_some_and(|held| held.ends_with("simulator-app-installed-a")));
    // the settings take their place
    desk.tap("simulator-app-installed-a");
    desk.tap("simulator-settings-a");
    assert!(!desk.there("simulator-app-list-a") && desk.there("simulator-set"));
    desk.tap("simulator-settings-a");
    desk.tap("simulator-app-installed-a");
    // the device goes: its apps with it
    desk.hears(&device(json!({ "phase": "starting" })));
    desk.hears(&device(json!({})));
    assert!(!desk.there("simulator-app-list-a"));
}

#[test]
fn the_app_its_version_and_running_again_are_chosen_in_a_menu_that_stays_open() {
    let mut desk = Desk::new(launched(json!({ "metro": "theirs" })));
    let words = &t().session.simulator.app;
    let button = "simulator-app-options-a-trigger";
    desk.tap(button);
    assert!(desk.reads(words.their_metro) && desk.reads(words.debug) && desk.reads(words.relaunch_hint));
    for (row, sent) in [
        ("simulator-app-pick-ios:Tides", json!({ "kind": "choose", "app": "ios:Tides" })),
        ("simulator-app-version-Release", json!({ "kind": "choose", "configuration": "Release" })),
        ("simulator-app-relaunch", json!({ "kind": "choose", "relaunch": true })),
    ] {
        desk.tap(row);
        assert_eq!(desk.said(), [sent]);
    }
    desk.hears(&launched(json!({ "chosen": "ios:Tides" })));
    assert!(desk.reads(words.debug_xcode));
    desk.window.key(Key::Escape, false);
    desk.hears(&launched(json!({ "phase": "launching", "since": now() })));
    desk.tap(button);
    assert!(!desk.there("simulator-app-relaunch"), "not during a launch");
}

/// An app of 1 MB, or a folder that is none.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("snowkite-drop-{}", std::process::id())).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Info.plist"), "made up").unwrap();
    folder
}

impl Desk {
    fn drops(&mut self, path: PathBuf) {
        let [x, y, w, h] = self.rect("simulator-drop-a");
        let at = Some((x + w / 2.0, y + h / 2.0));
        // as a real one: it comes over the window, then over the screen
        for _ in 0..2 {
            self.window.rt.drag_files(vec![path.clone()], at);
            self.window.frame();
        }
        self.dragged = self.reads(&(t().session.simulator.app.drop_title)("iPhone 18"));
        self.window.rt.drop_files(vec![path], at);
        self.window.frame();
    }
}

#[test]
fn an_app_dropped_on_the_screen_is_sent_then_installed_and_nothing_else_is() {
    use std::io::{Read, Write};
    let mut desk = Desk::new(launched(json!({})));
    let words = &t().session.simulator.app;
    for (path, android) in [(folder("notes"), false), (folder("Notes.app"), true)] {
        desk.hears(&device(if android { json!({ "platform": "android" }) } else { json!({}) }));
        desk.drops(path);
        assert!(desk.reads(if android { words.not_apk } else { words.not_app }), "{}", desk.window.rt.accessibility_json());
        assert!(desk.dragged);
    }
    desk.hears(&device(json!({})));
    // a picture is for the message
    let picture = folder("pictures").join("a.png");
    std::fs::write(&picture, PNG).unwrap();
    desk.drops(picture);
    assert!(!desk.dragged && desk.window.rt.state.message_box.has_files("a"));

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
    let (asked, address) = channel();
    let (answer, answers) = channel::<&'static str>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let (mut head, mut byte) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) > 0 {
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            if head.starts_with("GET /pair") {
                write!(stream, "HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            std::io::copy(&mut (&mut stream).take(7), &mut std::io::sink()).unwrap();
            asked.send(head.split(' ').nth(1).unwrap().to_owned()).unwrap();
            write!(stream, "HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", answers.recv().unwrap()).unwrap();
        }
    });
    desk.window.rt.state.link = Some(link);
    let until = |desk: &mut Desk, done: &dyn Fn(&Desk) -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(desk) {
            assert!(Instant::now() < end, "{}", desk.window.rt.accessibility_json());
            desk.window.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let idle = |desk: &Desk| desk.window.rt.state.simulator_app.sending.is_empty();
    desk.said();
    desk.drops(folder("Hikes.app"));
    assert!(desk.reads(&(words.installing)("Hikes.app")));
    let address = |desk: &mut Desk| {
        desk.window.frame();
        address.recv_timeout(Duration::from_secs(20)).unwrap()
    };
    let first = address(&mut desk);
    let upload = first.strip_prefix("/simulator-app?upload=").and_then(|rest| rest.strip_suffix("&name=Hikes.app%2FInfo.plist")).expect(&first).to_owned();
    assert!(desk.said().is_empty(), "not before all of it is there");
    answer.send("204 No Content").unwrap();
    until(&mut desk, &idle);
    assert_eq!(desk.said(), [json!({ "kind": "install", "upload": upload })]);

    // refused
    desk.drops(folder("Hikes.app"));
    address(&mut desk);
    answer.send("400 Bad Request").unwrap();
    until(&mut desk, &idle);
    assert!(desk.reads(words.drop_failed) && desk.said().is_empty());

    // the device changed meanwhile: it is not put on another
    desk.drops(folder("Hikes.app"));
    address(&mut desk);
    desk.hears(&device(json!({ "udid": "U2" })));
    answer.send("204 No Content").unwrap();
    until(&mut desk, &idle);
    assert!(desk.said().is_empty());
}
