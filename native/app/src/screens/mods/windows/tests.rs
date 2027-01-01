//! The mods in the whole window, headless: a page is a place here, what it says is given and what it is told is kept.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::Part;
use snowkite_core::net::link::{Outbox, news};
use snowkite_core::state::desk::{AddonsPage, Click, View};
use snowkite_core::state::layout::docking::mod_slot;
use snowkite_core::state::layout::out::{MOD_HEAD, OutTarget};
use snowkite_core::words::{self, t};

use super::page::{Heard, PRESSED};
use super::{Drawn, fitting};
use crate::{Snowkite, app};

struct Bench {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

fn a_mod(id: &str, more: Value) -> Value {
    let name = format!("{}{}", id[..1].to_uppercase(), &id[1..]);
    let mut one = json!({ "id": id, "name": name, "description": "Made up", "icon": "chart", "width": 320, "height": 300,
        "folder": format!("/mods/{id}"), "url": format!("http://{id}.localhost:9/mods/k3y/{id}/"), "version": 1, "opened": true });
    for (key, value) in more.as_object().expect("an object") {
        one[key] = value.clone();
    }
    one
}

fn hello(mods: &Value) -> Value {
    let session = |id: &str, name: &str, cwd: &str| json!({ "id": id, "name": name, "title": null, "state": "wait", "cwd": cwd });
    json!({ "t": "hello", "sessions": [session("a", "Ada", "/work/app"), session("w", "Writer", "/mods/draft")], "mods": mods })
}

fn started_as(snowkite: Snowkite, sent: Receiver<String>, size: (f32, f32)) -> Bench {
    words::follow(Some("en"));
    let rt = app(snowkite).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
    let mut bench = Bench { rt, sent };
    bench.draw();
    bench
}

impl Bench {
    fn sized(size: (f32, f32), mods: Value) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let mut bench = started_as(Snowkite::new(outbox, none, None, None::<Part>), sent, size);
        bench.hears(&hello(&mods));
        bench.said();
        bench
    }

    /// "clock" and "coins", none open.
    fn new() -> Self {
        Self::sized((1500.0, 900.0), json!([a_mod("clock", json!({})), a_mod("coins", json!({}))]))
    }

    fn draw(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn act(&mut self, click: impl FnOnce(&mut Click)) {
        let mut click = Some(click);
        self.rt.update(|app, tx| {
            if let Some(click) = click.take() {
                app.act(tx, click);
            }
        });
        self.draw();
    }

    /// Opens a mod left free, where it opens by itself.
    fn float(&mut self, id: &str) {
        self.act(|desk| {
            desk.open_mod(id);
            desk.undock_mod(id);
        });
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn: {}", self.rt.accessibility_json())).0
    }

    fn drawn(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(words)
    }

    fn press_at(&mut self, (x, y): (f32, f32)) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn press(&mut self, key: &str) {
        self.press_at(middle(self.rect(key)));
    }

    fn drag(&mut self, from: (f32, f32), by: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.rt.frame(1.0 / 60.0);
        for part in [0.5, 1.0] {
            self.rt.pointer_move(from.0 + by.0 * part, from.1 + by.1 * part);
            self.rt.frame(1.0 / 60.0);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(from.0 + by.0, from.1 + by.1);
        self.draw();
    }

    fn types(&mut self, words: &str) {
        self.rt.key(KeyEvent { key: Key::Text(words.into()), mods: Mods::default() });
        self.draw();
    }

    fn open(&self) -> &[String] {
        &self.rt.state.state.desk.ui().open_mods
    }

    fn placement(&self, id: &str) -> Value {
        self.rt.state.state.desk.kept(&format!("mod-placement:{id}")).cloned().unwrap_or_default()
    }

    /// What was sent to the server since last asked, but the ordinary life of the window.
    fn said(&mut self) -> Vec<Value> {
        let all: Vec<Value> = self.sent.try_iter().map(|one| serde_json::from_str(&one).expect("JSON")).collect();
        all.into_iter().filter(|one| !matches!(one["t"].as_str(), Some("presence" | "folderInfo" | "conversations" | "logs" | "open" | "seen"))).collect()
    }

    /// The web view of `id` tells `heard`.
    fn page(&mut self, id: &str, heard: Heard) {
        self.rt.state.mod_windows.pages.pretend(id, heard);
        self.draw();
    }

    fn kit(&mut self, id: &str, message: &Value) {
        self.page(id, Heard::Said(message.to_string()));
    }

    fn told(&mut self, id: &str) -> Vec<Value> {
        self.rt.state.mod_windows.pages.told(id)
    }
}

fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
}

fn apart(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.0)
}

/// A point of a title bar with no button under it.
fn bar(bench: &Bench, id: &str) -> (f32, f32) {
    let [x, y, _, h] = bench.rect(&format!("mod-{id}-head"));
    (x + 60.0, y + h / 2.0)
}

// ---- the windows

#[test]
fn two_mods_have_a_window_and_a_page_each_side_by_side() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.float("coins");
    let (clock, coins) = (bench.rect("mod-clock"), bench.rect("mod-coins"));
    assert!(apart(clock, coins), "{clock:?} {coins:?}");
    assert_eq!((clock[2], clock[3]), (320.0, 300.0 + MOD_HEAD as f32), "the size its manifest gives, under a title bar");
    let views: Vec<_> = bench.rt.native_views().iter().map(|view| view.view_id).collect();
    assert!(views.len() == 2 && views[0] != views[1], "a page each");
    assert!(bench.says("Mod Clock") && bench.says("Mod Coins"));
}

#[test]
fn a_docked_mod_fills_the_place_the_grid_kept_for_it() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.open_mod("clock"));
    let slot = bench.rt.state.state.layout.slots()["clock"];
    assert!(near(bench.rect("mod-clock"), [slot.left, slot.top, slot.width, slot.height].map(|side| side as f32)), "{slot:?} {:?}", bench.rect("mod-clock"));
    assert!(!bench.drawn("mod-clock-edge-se"), "the gutters of the grid resize it");
}

#[test]
fn its_title_bar_carries_it_and_docks_it_with_its_page_kept() {
    let mut bench = Bench::new();
    bench.float("clock");
    let (before, page) = (bench.rect("mod-clock"), bench.rt.native_views()[0].view_id);
    bench.drag(bar(&bench, "clock"), (260.0, 200.0));
    // the bar over the void of a session: dropped in the grid or left free, it follows the pointer
    let docked = |bench: &Bench| bench.rt.state.state.desk.ui().columns.iter().flatten().any(|id| *id == mod_slot("clock"));
    let after = bench.rect("mod-clock");
    assert!(docked(&bench) || (after[0] - before[0] - 260.0).abs() < 12.0 && (after[1] - before[1] - 200.0).abs() < 12.0, "{before:?} {after:?}");
    bench.act(|desk| desk.open_mod("clock"));
    assert_eq!(bench.rt.native_views()[0].view_id, page, "never loaded again");
}

#[test]
fn where_the_grid_moves_nothing_a_mod_is_still_carried() {
    let mut bench = Bench::sized((900.0, 800.0), json!([a_mod("clock", json!({}))]));
    bench.float("clock");
    let before = bench.rect("mod-clock");
    bench.drag(bar(&bench, "clock"), (150.0, 120.0));
    let after = bench.rect("mod-clock");
    assert!((after[0] - before[0] - 150.0).abs() < 2.0 && (after[1] - before[1] - 120.0).abs() < 2.0, "{before:?} {after:?}");
    assert_eq!(bench.placement("clock")["left"].as_f64(), Some(f64::from(after[0])));
    assert_eq!(bench.placement("clock")["size"], Value::Null, "carried, it keeps the mod's own size");
    // out of the window: it stays within reach
    bench.drag(bar(&bench, "clock"), (2000.0, 2000.0));
    let [x, y, w, h] = bench.rect("mod-clock");
    assert!(x + w <= 900.0 && y + h <= 800.0);
}

#[test]
fn a_corner_resizes_it_and_the_size_is_kept_after_a_restart() {
    let folder = std::env::temp_dir().join(format!("snowkite-mods-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let start = || {
        let (outbox, _, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let mut snowkite = Snowkite::new(outbox, none, None, None::<Part>);
        snowkite.remember(&folder);
        let mut bench = started_as(snowkite, sent, (1500.0, 900.0));
        bench.hears(&hello(&json!([a_mod("clock", json!({})), a_mod("coins", json!({}))])));
        bench
    };
    let mut bench = start();
    bench.float("clock");
    bench.float("coins");
    let [x, y, w, h] = bench.rect("mod-clock");
    bench.drag((x + w - 1.0, y + h - 1.0), (90.0, 60.0));
    let left = bench.rect("mod-clock");
    assert!(near(left, [x, y, w + 90.0, h + 60.0]), "{left:?}");
    assert_eq!(bench.placement("clock")["size"], json!({ "width": 410.0, "height": 360.0 }));
    drop(bench);

    let bench = start();
    assert_eq!(bench.open(), ["coins", "clock"], "the last one touched on top");
    assert_eq!(bench.rect("mod-clock"), left);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_double_click_folds_it_to_its_title_and_its_menu_unfolds_it() {
    let mut bench = Bench::new();
    bench.float("clock");
    let at = bar(&bench, "clock");
    for _ in 0..2 {
        bench.rt.pointer_down(at.0, at.1);
        bench.rt.pointer_up(at.0, at.1);
        bench.rt.frame(1.0 / 60.0);
    }
    bench.draw();
    assert!(bench.rect("mod-clock")[3] < 56.0, "{:?}", bench.rect("mod-clock"));
    assert!(bench.rt.native_views().is_empty(), "a folded mod has no page");
    assert_eq!(bench.placement("clock")["folded"], true);
    bench.press("mod-clock-more-trigger");
    bench.press("mod-fold");
    assert_eq!(bench.rt.native_views().len(), 1);
}

#[test]
fn the_menu_is_cut_out_of_the_page_and_takes_the_click() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.press("mod-clock-more-trigger");
    let [x, y, w, h] = bench.rect("mod-clock-more-menu");
    let page = bench.rect("mod-page-clock");
    assert!(y + h > page[1] + 20.0, "the menu is over the page");
    assert_eq!(bench.rt.native_views().len(), 1, "a menu that were modal would hide the page");
    let holes = &bench.rt.native_views()[0].occluders;
    let covers = |hole: [f32; 4]| hole[0] <= x.max(page[0]) + 0.5 && hole[1] <= y.max(page[1]) + 0.5 && hole[0] + hole[2] >= (x + w).min(page[0] + page[2]) - 0.5;
    assert!(holes.iter().any(|hole| covers(hole.rect)), "the menu at {x} {y} {w} {h} is not given up: {holes:?}");
    bench.press("mod-settings");
    assert_eq!(bench.rt.state.state.desk.ui().mod_settings.as_deref(), Some("clock"));
}

#[test]
fn a_press_in_the_page_closes_the_menu() {
    // the window hears nothing of a click that lands in the page
    let mut bench = Bench::new();
    bench.float("clock");
    bench.press("mod-clock-more-trigger");
    bench.kit("clock", &json!({ "openSpace": "ready" }));
    assert!(bench.rt.state.menus.is_open());
    bench.page("clock", Heard::Said(PRESSED.to_owned()));
    assert!(!bench.rt.state.menus.is_open());
}

#[test]
fn the_window_wears_the_cursor_the_page_wants_and_only_over_it() {
    let mut bench = Bench::new();
    bench.float("clock");
    let (x, y) = middle(bench.rect("mod-page-clock"));
    bench.rt.pointer_move(x, y);
    assert_eq!(bench.rt.cursor(), rune::Cursor::Default);
    for (said, shown) in [("pointer", rune::Cursor::Pointer), ("text", rune::Cursor::Text), ("default", rune::Cursor::Default), ("pointer", rune::Cursor::Pointer)] {
        bench.kit("clock", &json!({ "openSpace": "cursor", "cursor": said }));
        assert_eq!(bench.rt.cursor(), shown, "{said}");
    }
    let (x, y) = bar(&bench, "clock");
    bench.rt.pointer_move(x, y);
    bench.draw();
    assert_eq!(bench.rt.cursor(), rune::Cursor::Grab, "the title bar keeps its own");
}

#[test]
fn the_window_pressed_comes_to_the_front_and_no_other() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.float("coins");
    bench.act(|desk| {
        desk.keep("mod-placement:clock", json!({ "left": 300.0, "top": 200.0, "size": null, "folded": false }));
        desk.keep("mod-placement:coins", json!({ "left": 340.0, "top": 220.0, "size": null, "folded": false }));
    });
    assert_eq!(bench.open(), ["clock", "coins"]);
    // the bar of "coins", over the page of "clock"
    bench.press_at(bar(&bench, "coins"));
    assert_eq!(bench.open(), ["clock", "coins"]);
    let [x, y, ..] = bench.rect("mod-clock");
    bench.press_at((x + 60.0, y + 8.0));
    assert_eq!(bench.open(), ["coins", "clock"]);
}

#[test]
fn a_press_moves_no_window_not_placed_yet() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.float("coins");
    let (clock, coins) = (bench.rect("mod-clock"), bench.rect("mod-coins"));
    bench.press_at(bar(&bench, "clock"));
    assert_eq!((bench.open()[1].as_str(), bench.rect("mod-clock"), bench.rect("mod-coins")), ("clock", clock, coins));
}

#[test]
fn nothing_goes_through_a_mod_to_what_it_covers() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.show("a"));
    bench.float("clock");
    // its title bar over the row of the other session, in the list
    let row = bench.rect("w");
    bench.act(|desk| desk.keep("mod-placement:clock", json!({ "left": row[0], "top": row[1], "size": null, "folded": false })));
    let at = bar(&bench, "clock");
    assert!(at.0 < row[0] + row[2] && at.1 < row[1] + row[3], "{at:?} {row:?}");
    bench.press_at(at);
    assert_eq!(bench.rt.state.state.opened(), Some("a"));
    bench.press("mod-clock-close");
    bench.press_at(at);
    assert_eq!(bench.rt.state.state.opened(), Some("w"), "the row is there once the mod is gone");
}

#[test]
fn its_cross_closes_it_and_a_mod_deleted_elsewhere_goes() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.float("coins");
    bench.press("mod-clock-close");
    assert_eq!(bench.open(), ["coins"]);
    assert_eq!(bench.rt.native_views().len(), 1);
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("clock", json!({}))] }));
    assert!(bench.open().is_empty() && bench.rt.native_views().is_empty());
    assert_eq!(bench.rt.state.mod_windows.pages.count(), 0, "no page is left behind");
}

#[test]
fn as_a_page_it_takes_the_room_and_the_others_wait_loaded() {
    let mut bench = Bench::new();
    bench.float("coins");
    bench.act(|desk| desk.open_mod_page(Some("clock")));
    let [x, y, w, h] = bench.rect("mod-clock");
    assert!(x > 40.0 && x + w > 1480.0 && y <= 40.0 && h > 850.0, "{x} {y} {w} {h}");
    assert_eq!((bench.rt.native_views().len(), bench.rt.state.mod_windows.pages.count()), (1, 2));
    assert!(!bench.drawn("mod-clock-edge-se"));
    bench.press("mod-clock-close");
    assert_eq!((bench.rt.state.state.desk.ui().mod_page.as_deref(), bench.open().len()), (None, 1));
    assert!(near(bench.rect("mod-coins"), [bench.rect("mod-coins")[0], bench.rect("mod-coins")[1], 320.0, 300.0 + MOD_HEAD as f32]));
}

#[test]
fn a_mod_is_out_of_sight_where_the_page_shows_none() {
    let mut bench = Bench::new();
    bench.act(|desk| desk.open_mod("clock"));
    bench.float("coins");
    assert_eq!(bench.rt.native_views().len(), 2);
    // over a page, only those left free
    bench.act(|desk| desk.open_recap(true));
    assert_eq!(bench.rt.native_views().len(), 1);
    bench.act(|desk| desk.open_recap(false));
    // the settings cover everything, and the pages stay loaded
    bench.act(|desk| desk.open_settings(true, None, None));
    assert_eq!((bench.rt.native_views().len(), bench.rt.state.mod_windows.pages.count()), (0, 2));
    bench.act(|desk| desk.open_settings(false, None, None));
    assert_eq!(bench.rt.native_views().len(), 2);
    bench.act(|desk| desk.set_view(View::Dashboards));
    assert_eq!((bench.rt.native_views().len(), bench.rt.state.mod_windows.pages.count()), (0, 0));
}

#[test]
fn a_mod_being_built_says_by_whom_and_shows_the_session() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([a_mod("draft", json!({ "draft": true }))]));
    bench.float("draft");
    assert!(bench.rt.native_views().is_empty() && bench.says("Writer is coding it…"));
    assert!(!bench.drawn("mod-draft-reload"), "nothing to load again yet");
    bench.press("mod-draft-session");
    assert_eq!(bench.rt.state.state.opened(), Some("w"));
}

#[test]
fn taken_out_it_is_in_a_window_of_its_own_no_taller_than_its_content() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.press("mod-clock-more-trigger");
    bench.press("mod-pop-out");
    let target = OutTarget::Mod { mod_id: "clock".into() };
    assert_eq!(bench.rt.state.state.desk.ui().out, [snowkite_core::state::layout::out::out_key(&target)]);
    assert!(!bench.drawn("mod-clock"), "no longer in the main window");
}

/// A window taken out shrinks to what it shows first, before its figures came: it grows again with them, never past
/// the size it opened at, and never against the user.
#[test]
fn a_window_of_its_own_that_shrank_grows_again_with_its_content() {
    let at = |height| Drawn { width: 980.0, height, zoom: 1.0 };
    let shrunk = fitting(201.0, at(400.0), 400.0, None).expect("shrinks to the content");
    assert_eq!((shrunk.asked, shrunk.full), (201.0, 400.0));
    // not yet done by the system: nothing more is asked
    assert_eq!(fitting(201.0, at(400.0), 400.0, Some(shrunk)), None);
    let grown = fitting(560.0, at(201.0), 400.0, Some(shrunk)).expect("grows back");
    assert_eq!((grown.asked, grown.full), (400.0, 400.0));
    // the user made it smaller: it is left so
    assert_eq!(fitting(560.0, at(150.0), 400.0, Some(grown)), None);
}

// ---- the pages

#[test]
fn a_page_is_told_the_whole_look_of_the_window_once_it_listens() {
    let mut bench = Bench::new();
    bench.float("clock");
    assert!(bench.told("clock").is_empty(), "nothing before it asks");
    bench.kit("clock", &json!({ "openSpace": "ready" }));
    let told = bench.told("clock");
    assert_eq!((told.len(), told[0]["openSpace"].as_str(), told[0]["language"].as_str()), (1, Some("theme"), Some("fr")));
    // every name the page of Snowkite gives, and no other
    let source = include_str!("../../../../../../src/state/mods.ts");
    let list = source.split_once("MOD_TOKENS = [").expect("the names").1.split_once(']').expect("their end").0;
    let mut wanted: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
    wanted.sort_unstable();
    let vars = told[0]["vars"].as_object().expect("the variables");
    let mut given: Vec<&str> = vars.keys().map(String::as_str).collect();
    given.sort_unstable();
    assert_eq!(given, wanted);
    assert_eq!(vars["color-scheme"], "dark");
    bench.hears(&json!({ "t": "preferences", "preferences": { "windowStyle": "light", "language": "en" } }));
    let told = bench.told("clock");
    assert_eq!((told.len(), told[0]["vars"]["color-scheme"].as_str(), told[0]["style"].as_str()), (1, Some("light"), Some("light")));
}

#[test]
fn a_page_is_told_what_it_watches_and_nothing_of_another() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.float("coins");
    bench.kit("clock", &json!({ "openSpace": "watch", "name": "sessions" }));
    let told = bench.told("clock");
    assert_eq!((told[0]["name"].as_str(), told[0]["value"].as_array().map(Vec::len)), (Some("sessions"), Some(2)));
    bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "Ada", "state": "work", "cwd": "/work/app" } }));
    assert_eq!(bench.told("clock").last().expect("told again")["value"].as_array().map(Vec::len), Some(2));

    bench.kit("clock", &json!({ "openSpace": "env" }));
    assert_eq!(bench.said(), [json!({ "t": "modEnv", "id": "clock" })]);
    bench.hears(&json!({ "t": "modEnv", "id": "clock", "env": { "TOKEN": "made-up" } }));
    assert_eq!(bench.told("clock")[0]["env"]["TOKEN"], "made-up");
    assert!(bench.told("coins").is_empty());
}

#[test]
fn what_a_page_asks_to_start_waits_for_a_yes() {
    let trigger = json!({ "id": "trigger00001", "token": "key", "createdAt": 1, "name": "Nightly", "cwd": "/work/app", "prompt": "Look", "kind": "cron", "cron": "0 8 * * *", "enabled": true });
    let mut bench = Bench::sized((1500.0, 900.0), json!([a_mod("clock", json!({ "trigger": "trigger00001" }))]));
    bench.hears(&json!({ "t": "triggers", "state": { "triggers": [trigger], "runs": [], "keys": {} } }));
    bench.float("clock");
    bench.said();
    bench.kit("clock", &json!({ "openSpace": "run-trigger" }));
    assert!(bench.says("Start “Nightly”?") && bench.said().is_empty());
    bench.press("mod-ask-no");
    assert!(!bench.says("Start “Nightly”?") && bench.said().is_empty());
    bench.kit("clock", &json!({ "openSpace": "run-trigger" }));
    bench.press("mod-ask-yes");
    let said = bench.said();
    assert_eq!((said.len(), said[0]["t"].as_str(), said[0]["id"].as_str()), (1, Some("runTrigger"), Some("trigger00001")));
}

#[test]
fn it_is_as_tall_as_its_content_until_the_user_resizes_it() {
    let mut bench = Bench::new();
    bench.float("clock");
    bench.kit("clock", &json!({ "openSpace": "size", "height": 212 }));
    assert_eq!(bench.rect("mod-clock")[3], 212.0 + MOD_HEAD as f32);
}

#[test]
fn a_page_that_dies_is_loaded_again_and_one_that_keeps_dying_says_so() {
    let mut bench = Bench::new();
    bench.float("clock");
    let first = bench.rt.state.mod_windows.pages.number("clock");
    bench.page("clock", Heard::Stopped);
    assert_ne!(bench.rt.state.mod_windows.pages.number("clock"), first, "a new page");
    assert_eq!(bench.rt.native_views().len(), 1);
    bench.page("clock", Heard::Stopped);
    assert!(bench.says("This mod stopped twice in a row."), "{}", bench.rt.accessibility_json());
    assert!(bench.rt.native_views().is_empty());
    bench.press("mod-clock-reload");
    assert_eq!(bench.rt.native_views().len(), 1, "its button tries again");
}

#[test]
fn a_system_with_no_web_view_says_why_and_the_rest_works() {
    let why = "Mods need the system's web view, which is not installed.";
    crate::desktop::webview::pretend(Some(why));
    let mut bench = Bench::new();
    bench.float("clock");
    assert!(bench.says(why) && bench.rt.native_views().is_empty());
    bench.press("mod-clock-close");
    assert!(bench.open().is_empty());
    crate::desktop::webview::pretend(None);
}

#[test]
fn its_new_data_is_seen_once_it_is_shown() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([a_mod("clock", json!({ "unread": true }))]));
    assert!(bench.said().is_empty());
    bench.float("clock");
    assert_eq!(bench.said(), [json!({ "t": "modSeen", "id": "clock" })]);
}

#[test]
fn a_window_left_alone_says_that_no_page_came_and_its_button_tries_again() {
    let mut bench = Bench::new();
    bench.float("clock");
    assert!(bench.rt.state.mod_windows.pages.awaits("clock"), "the web view needs its holder in the window, which nobody tells");
    bench.rt.state.mod_windows.pages.make_late("clock");
    bench.draw();
    assert!(bench.says("This mod is not loading."), "{}", bench.rt.accessibility_json());
    bench.press("mod-clock-reload");
    assert!(!bench.says("This mod is not loading."));
}

#[test]
fn the_page_is_given_the_size_of_its_place_in_pixels() {
    let mut bench = Bench::new();
    bench.float("clock");
    let [_, _, w, h] = bench.rect("mod-page-clock");
    assert!((317.0..=320.0).contains(&w), "{w}");
    assert_eq!(bench.rt.state.mod_windows.pages.size("clock"), (w.round() as u32, h.round() as u32));
}

#[test]
fn a_new_version_loads_the_page_again_and_the_same_one_does_not() {
    let mut bench = Bench::new();
    bench.float("clock");
    let load = |bench: &Bench| {
        let number = bench.rt.state.mod_windows.pages.number("clock").expect("a page");
        bench.rt.state.state.workspace.pages.get(number).expect("known").load()
    };
    let first = load(&bench);
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("clock", json!({ "description": "Other words" }))] }));
    assert_eq!(load(&bench), first);
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("clock", json!({ "version": 2 }))] }));
    assert_ne!(load(&bench), first);
}

#[test]
fn the_page_of_a_mod_being_made_is_drawn_as_small_as_its_card() {
    let making = json!({ "draft": true, "width": 606, "addedAt": 1.0, "making": { "request": "A draft", "at": 1.0, "written": true } });
    let mut bench = Bench::sized((1500.0, 900.0), json!([a_mod("draft", making)]));
    let writer = json!({ "id": "w", "name": "Writer", "title": null, "state": "work", "cwd": "/mods/draft" });
    bench.hears(&json!({ "t": "session", "session": writer }));
    bench.act(|desk| desk.open_addons(Some(AddonsPage::Mods)));
    assert_eq!(bench.rt.state.mod_windows.pages.shrunk("draft"), Some(0.5));
    // it asks nothing of the user, who only looks at it
    bench.rt.state.mod_windows.pages.pretend("draft", Heard::Said(json!({ "openSpace": "run-trigger" }).to_string()));
    bench.draw();
    assert!(!bench.drawn("mod-ask-dialog"));
}

// ---- its settings

fn with_settings() -> Bench {
    let env = json!({ "env": [{ "name": "TOKEN", "label": "Of your account" }], "envSet": ["TOKEN", "EXTRA"], "refresh": 300 });
    let mut bench = Bench::sized((1500.0, 2200.0), json!([a_mod("clock", env)]));
    bench.rt.window_focus(true);
    bench.act(|desk| desk.open_mod_settings(Some("clock")));
    bench
}

#[test]
fn the_settings_send_what_was_changed_and_keep_the_variables_given() {
    let mut bench = with_settings();
    assert!(bench.says("Clock settings"));
    // the name has the keyboard
    bench.types("!");
    bench.press("mod-icon-star");
    bench.press("mod-set-tab-advanced");
    assert!(bench.says("Of your account") && bench.says("EXTRA"));
    bench.press("mod-set-pace-trigger");
    bench.press("mod-set-pace-option-60");
    bench.press("mod-set-save");
    let said = bench.said();
    assert_eq!(said.len(), 1, "{said:?}");
    let settings = &said[0]["settings"];
    assert_eq!((settings["name"].as_str(), settings["icon"].as_str(), settings["refresh"].as_u64()), (Some("Clock!"), Some("star"), Some(60)));
    assert_eq!(settings["env"], json!([{ "name": "TOKEN", "value": "" }, { "name": "EXTRA", "value": "" }]), "a value of nothing keeps the one given");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.addons == Some(AddonsPage::Mods) && ui.mod_settings.is_none(), "back to the page of the mods");
}

#[test]
fn settings_that_cannot_leave_stay_open_as_typed() {
    let mut bench = with_settings();
    bench.types("!");
    bench.rt.update(|app, tx| app.hear(snowkite_core::net::link::News::Gone, tx));
    bench.draw();
    bench.press("mod-set-save");
    assert_eq!(bench.rt.state.state.desk.ui().mod_settings.as_deref(), Some("clock"));
    assert!(bench.says("Clock!"));
}

#[test]
fn a_mod_changed_elsewhere_does_not_write_over_what_is_typed() {
    let mut bench = with_settings();
    bench.types("!");
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("clock", json!({ "name": "Other", "version": 2 }))] }));
    assert!(bench.says("Clock!"));
}

#[test]
fn a_bad_variable_name_is_said_and_nothing_is_saved() {
    let mut bench = with_settings();
    bench.press("mod-set-tab-advanced");
    bench.press(&format!("{}-add", super::settings::ROWS));
    bench.press(&format!("{}-2-name", super::settings::ROWS));
    bench.types("EXTRA");
    assert!(bench.says(t().mods.settings_view.env_invalid), "twice the same");
    bench.press("mod-set-save");
    assert!(bench.said().is_empty());
}

// ---- its service

fn with_jira(more: Value) -> Value {
    let mut one = a_mod(
        "clock",
        json!({ "connection": "jira", "connected": true, "uses": "one", "catalog": { "id": "jira", "version": 1 },
        "env": [{ "name": "JIRA_KEY", "label": "Key" }], "envSet": ["JIRA_KEY"] }),
    );
    more.as_object().expect("an object").iter().for_each(|(key, value)| one[key] = value.clone());
    one
}

#[test]
fn a_page_calls_its_service_and_hears_the_answer_no_other_page_does() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([with_jira(json!({})), a_mod("coins", json!({}))]));
    bench.float("clock");
    bench.float("coins");
    bench.said();
    bench.kit("clock", &json!({ "openSpace": "call", "call": "1", "operation": "tickets", "args": {} }));
    let said = bench.said();
    assert_eq!((said.len(), &said[0]["t"], &said[0]["id"]), (1, &json!("modCall"), &json!("clock")));
    bench.hears(&json!({ "t": "modAnswer", "call": said[0]["call"], "answer": { "ok": true, "value": [1] } }));
    assert_eq!(bench.told("clock")[0]["answer"]["value"], json!([1]));
    assert!(bench.told("coins").is_empty());
}

#[test]
fn a_page_is_told_its_connection_again_only_when_it_changes() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([with_jira(json!({}))]));
    bench.float("clock");
    bench.kit("clock", &json!({ "openSpace": "watch", "name": "connection" }));
    assert_eq!(bench.told("clock")[0]["value"]["at"], "0 one");
    bench.hears(&json!({ "t": "mods", "mods": [with_jira(json!({ "description": "Other words" }))] }));
    assert!(bench.told("clock").is_empty());
    bench.act(|desk| {
        desk.give_connection("clock", "two");
    });
    assert_eq!(bench.told("clock")[0]["value"]["at"], "1 one");
    bench.hears(&json!({ "t": "mods", "mods": [with_jira(json!({ "uses": "two" }))] }));
    assert_eq!(bench.told("clock")[0]["value"]["at"], "1 two");
}

#[test]
fn a_page_opens_the_dialog_and_writes_a_session_the_user_sends() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([with_jira(json!({}))]));
    bench.float("clock");
    bench.said();
    bench.kit("clock", &json!({ "openSpace": "connect" }));
    assert!(bench.says("Connect Jira"));
    bench.rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    bench.draw();
    assert!(!bench.says("Connect Jira") && !bench.open().is_empty(), "the dialog alone");
    bench.said();
    bench.kit("clock", &json!({ "openSpace": "draft-session", "text": "Look at PROJ-3" }));
    let draft = bench.rt.state.state.desk.ui().new_session.as_ref().and_then(|draft| draft.command.clone());
    assert!(draft.as_deref() == Some("Look at PROJ-3") || bench.says("Look at PROJ-3"));
    assert!(bench.said().iter().all(|one| one["t"] != "create"), "written, not sent");
}

#[test]
fn a_mod_shows_one_of_the_sessions() {
    let mut bench = Bench::sized((1500.0, 900.0), json!([with_jira(json!({}))]));
    bench.hears(&json!({ "t": "session", "session": { "id": "w", "name": "Writer", "title": null, "state": "wait", "cwd": "/w/shop" } }));
    bench.act(|desk| desk.set_view(View::Dashboards));
    bench.float("clock");
    bench.kit("clock", &json!({ "openSpace": "open-session", "id": "w" }));
    let state = &bench.rt.state.state;
    assert!(state.desk.ui().view == View::Focus && state.opened() == Some("w"));
}

#[test]
fn the_page_of_a_mod_being_made_opens_nothing() {
    let making = json!({ "draft": true, "connection": "jira", "making": { "request": "A draft", "at": 1.0, "written": true }, "addedAt": 1.0 });
    let mut bench = Bench::sized((1500.0, 900.0), json!([a_mod("draft", making)]));
    bench.hears(&json!({ "t": "session", "session": { "id": "w", "name": "Writer", "title": null, "state": "work", "cwd": "/mods/draft" } }));
    bench.act(|desk| desk.open_addons(Some(AddonsPage::Mods)));
    for message in [json!({ "openSpace": "connect" }), json!({ "openSpace": "draft-session", "text": "go" })] {
        bench.kit("draft", &message);
    }
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.mod_connecting.is_none() && ui.new_session.is_none() && ui.addons == Some(AddonsPage::Mods));
}

#[test]
fn its_settings_name_its_account_change_it_and_disconnect_it() {
    let mut bench = Bench::sized((1500.0, 1400.0), json!([with_jira(json!({}))]));
    bench.act(|desk| desk.open_mod_settings(Some("clock")));
    bench.hears(&json!({ "t": "tools", "state": { "servers": [], "connected": [{ "name": "atlassian", "tool": "atlassian",
        "connections": [{ "id": "one", "label": "Acme", "status": "connected" }] }] } }));
    assert!(bench.says("Connection") && bench.says("Jira") && bench.says("Acme"));
    // what its service asks for is given in the dialog, and a mod of the catalogue has no other variable
    assert!(!bench.says("JIRA_KEY") && !bench.says(t().mods.settings_view.add_variable));
    assert!(!bench.drawn("mod-set-button-reload"), "no automation of its own to run");
    bench.said();
    bench.press("mod-set-save");
    assert_eq!(bench.said()[0]["settings"]["env"], json!([{ "name": "JIRA_KEY", "value": "" }]), "the key given stays");

    bench.act(|desk| desk.open_mod_settings(Some("clock")));
    bench.press("mod-set-change");
    assert!(bench.says("Connect Jira"));
    bench.act(|desk| desk.open_mod_connect(None));
    bench.said();
    bench.press("mod-set-disconnect");
    assert_eq!(bench.said(), [json!({ "t": "disconnectMod", "id": "clock" })]);
    bench.hears(&json!({ "t": "mods", "mods": [with_jira(json!({ "connected": false, "uses": null, "envSet": [] }))] }));
    assert!(bench.says("Not connected"));
    bench.press("mod-set-connect");
    assert_eq!(bench.rt.state.state.desk.ui().mod_connecting.as_deref(), Some("clock"));
}

// ---- the files outside its folder

const REAL: &str = "/home/sam/team/limits.json";

/// The mod "limits", its one file answered as `state`.
fn limits(state: &str) -> Value {
    a_mod(
        "limits",
        json!({ "files": [{ "name": "limits", "path": "~/team/limits.json", "label": "The team's limits" }], "fileStates": [{ "name": "limits", "real": REAL, "state": state }] }),
    )
}

fn asking(mods: Value) -> Bench {
    let mut bench = Bench::sized((1500.0, 900.0), mods);
    bench.float("limits");
    bench.said();
    bench
}

fn answered(allow: bool) -> Value {
    json!({ "t": "allowModFiles", "id": "limits", "files": [{ "name": "limits", "real": REAL }], "allow": allow })
}

#[test]
fn a_mod_asking_for_a_file_shows_where_it_leads_and_no_page_until_the_answer() {
    let mut bench = asking(json!([limits("ask")]));
    assert!(bench.says("Let Limits change this file?") && bench.says(REAL) && bench.says("The team's limits"), "{}", bench.rt.accessibility_json());
    assert!(bench.rt.native_views().is_empty(), "nothing of the mod is drawn over the question");
    bench.press("files-limits-allow");
    assert_eq!(bench.said(), [answered(true)]);
    // the server lists it allowed: its page
    bench.hears(&json!({ "t": "mods", "mods": [limits("allowed")] }));
    assert_eq!(bench.rt.native_views().len(), 1);
    assert!(!bench.drawn("files-limits-allow"));
}

#[test]
fn not_now_says_no_and_the_page_shows() {
    let mut bench = asking(json!([limits("ask")]));
    bench.press("files-limits-later");
    assert_eq!(bench.said(), [answered(false)]);
    bench.hears(&json!({ "t": "mods", "mods": [limits("denied")] }));
    assert_eq!(bench.rt.native_views().len(), 1);
}

#[test]
fn a_closed_file_is_said_and_never_answered_for() {
    let closed = json!({ "name": "keys", "real": "/home/sam/.ssh/config", "state": "closed" });
    let mut both = limits("ask");
    both["fileStates"].as_array_mut().expect("a list").push(closed.clone());
    let mut bench = asking(json!([both]));
    assert!(bench.says("/home/sam/.ssh/config") && bench.says("Snowkite never opens this file to a mod") && bench.says("Let Limits change this file?"));
    bench.press("files-limits-allow");
    assert_eq!(bench.said(), [answered(true)], "the closed one is not part of the yes");
    // closed files alone ask nothing
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("limits", json!({ "fileStates": [closed] }))] }));
    assert!(!bench.drawn("files-limits-allow"));
    assert_eq!(bench.rt.native_views().len(), 1);
}

#[test]
fn a_mod_with_an_account_to_connect_asks_for_it_first() {
    let mut both = limits("ask");
    both["connection"] = json!("jira");
    let bench = asking(json!([both]));
    assert!(!bench.drawn("files-limits-allow") && bench.drawn("choice-limits"), "{}", bench.rt.accessibility_json());
}

#[test]
fn its_settings_list_its_files_and_take_a_yes_back() {
    let mut bench = asking(json!([limits("allowed")]));
    bench.act(|desk| desk.open_addons(Some(AddonsPage::Mods)));
    bench.act(|desk| desk.open_mod_settings(Some("limits")));
    bench.said();
    assert!(bench.says(REAL) && bench.says("Allowed"), "{}", bench.rt.accessibility_json());
    assert!(bench.says(&format!("Withdraw: {REAL}")));
    bench.press("mod-set-file-limits");
    assert_eq!(bench.said(), [answered(false)]);
    bench.hears(&json!({ "t": "mods", "mods": [limits("denied")] }));
    assert!(bench.says(&format!("Allow: {REAL}")));
    bench.press("mod-set-file-limits");
    assert_eq!(bench.said(), [answered(true)]);
    bench.hears(&json!({ "t": "mods", "mods": [limits("closed")] }));
    assert!(!bench.drawn("mod-set-file-limits"), "nothing to answer for a closed file");
}

#[test]
fn a_window_left_free_grows_to_show_the_answers() {
    let mut low = limits("ask");
    low["height"] = json!(240);
    let mut bench = asking(json!([low.clone()]));
    let [_, top, _, height] = bench.rect("mod-limits");
    let [_, allow, _, tall] = bench.rect("files-limits-allow");
    assert!(height > 240.0 + MOD_HEAD as f32 && allow + tall <= top + height, "{top} {height} {allow}");
    low["fileStates"][0]["state"] = json!("allowed");
    bench.hears(&json!({ "t": "mods", "mods": [low] }));
    assert_eq!(bench.rect("mod-limits")[3], 240.0 + MOD_HEAD as f32, "its own size again");
}
