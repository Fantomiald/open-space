//! The dashboards in the whole window, headless: what is done by hand and by keys, and what the server is then told.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx, WheelEvent};
use serde_json::{Value, json};
use snowkite_core::Part;
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::{Click, View};
use snowkite_core::state::workspace::modpage::{Around, TimeZone};
use snowkite_core::state::{Change, State, store};
use snowkite_core::words::{self, t};

use crate::{Place, Snowkite, app};

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

/// A mod named after its id, with `more` of its own.
fn a_mod(id: &str, more: Value) -> Value {
    let (first, rest) = id.split_at(1);
    let mut one = json!({ "id": id, "name": first.to_uppercase() + rest, "description": "Made up", "icon": "chart" });
    let fields = one.as_object_mut().expect("an object");
    fields.extend([("opened".into(), json!(true))]);
    fields.extend([("width".into(), json!(320)), ("height".into(), json!(300)), ("version".into(), json!(1))]);
    fields.extend([("folder".into(), json!(format!("/mods/{id}"))), ("url".into(), json!(format!("http://{id}.localhost:9/{id}/")))]);
    fields.extend(more.as_object().cloned().unwrap_or_default());
    one
}

fn tile(id: &str, [x, y, w, h]: [u64; 4]) -> Value {
    json!({ "mod": id, "x": x, "y": y, "w": w, "h": h })
}

fn board(id: &str, tiles: &[Value]) -> Value {
    json!({ "id": id, "name": id.to_uppercase(), "tiles": tiles })
}

fn hello(mods: &Value, dashboards: &Value) -> Value {
    let session = |id: &str, name: &str, cwd: &str| json!({ "id": id, "name": name, "title": null, "state": "wait", "cwd": cwd });
    json!({ "t": "hello", "sessions": [session("a", "Ada", "/work/app"), session("w", "Writer", "/mods/draft")], "mods": mods,
        "preferences": { "language": "en", "dashboards": dashboards } })
}

/// "clock" then "coins" beside it, on one dashboard.
fn pair() -> Value {
    json!([board("one", &[tile("clock", [0, 0, 4, 6]), tile("coins", [4, 0, 4, 6])])])
}

fn mods() -> Value {
    json!([a_mod("clock", json!({})), a_mod("coins", json!({}))])
}

impl Bench {
    fn sized(size: (f32, f32), mods: &Value, dashboards: &Value) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let rt = app(Snowkite::new(outbox, none, None, None::<Part>)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        let mut bench = Self { rt, up, sent };
        bench.rt.window_focus(true);
        bench.draw();
        bench.hears(&hello(mods, dashboards));
        // the first one was left open
        let open = dashboards[0]["id"].clone();
        bench.act(|desk| {
            desk.keep("dashboard", open);
            desk.set_view(View::Dashboards);
        });
        bench.said();
        bench
    }

    fn new() -> Self {
        Self::sized((1500.0, 900.0), &mods(), &pair())
    }

    fn draw(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    /// Does this to the window, then draws it.
    fn with(&mut self, act: impl FnOnce(&mut Snowkite, &mut Tx)) {
        let mut act = Some(act);
        self.rt.update(|app, tx| act.take().into_iter().for_each(|act| act(app, tx)));
        self.draw();
    }

    fn hears(&mut self, value: &Value) {
        self.with(|app, tx| news(&value.to_string()).for_each(|one| app.hear(one, tx)));
    }

    fn act(&mut self, click: impl FnOnce(&mut Click)) {
        self.with(|app, tx| app.act(tx, click));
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
        let [x, y, w, h] = self.rect(key);
        self.press_at((x + w / 2.0, y + h / 2.0));
    }

    /// Held from `from`, moved `by`, still held.
    fn hold(&mut self, from: (f32, f32), by: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.rt.frame(1.0 / 60.0);
        for part in [0.5, 1.0] {
            self.rt.pointer_move(from.0 + by.0 * part, from.1 + by.1 * part);
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn drag(&mut self, from: (f32, f32), by: (f32, f32)) {
        self.hold(from, by);
        self.rt.pointer_up(from.0 + by.0, from.1 + by.1);
        self.draw();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        self.key(Key::Text(words.into()), Mods::default());
    }

    fn focus(&mut self, key: &str) {
        self.with(|_, tx| tx.focus(key.to_owned(), true));
    }

    /// What was sent to the server since last asked, but the ordinary life of the window.
    fn said(&mut self) -> Vec<Value> {
        let all: Vec<Value> = self.sent.try_iter().map(|one| serde_json::from_str(&one).expect("JSON")).collect();
        all.into_iter().filter(|one| matches!(one["t"].as_str(), Some("preferences" | "create" | "deleteMod" | "installMod" | "modSeen" | "allowModFiles"))).collect()
    }

    /// The dashboards last asked for, and nothing else was.
    fn saved(&mut self) -> Value {
        let mut said = self.said();
        assert_eq!(said.len(), 1, "{said:?}");
        said.remove(0)["preferences"]["dashboards"].take()
    }

    fn told(&mut self, dashboards: &Value) {
        self.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "dashboards": dashboards } }));
    }

    fn lost(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.with(|app, tx| app.hear(News::Gone, tx));
    }

    /// The page of the first mod opened says the height its content needs.
    fn fits(&mut self, height: f64) {
        self.rt.update(|app, tx| {
            let ((), effects) = app.state.edit(|state, effects| {
                let State { store, teams, accounts, workspace, .. } = state;
                let around = Around { store, teams: teams.pipelines(), triggers: teams.automations(), costs: accounts.costs(), connections: 0, zone: &TimeZone::UTC, now: 0.0 };
                let page = (0..9).find(|number| workspace.pages.get(*number).is_some()).and_then(|number| workspace.pages.get_mut(number)).expect("a page");
                page.heard(&json!({ "openSpace": "size", "height": height }).to_string(), &around, effects);
            });
            app.apply(effects, tx);
        });
        self.draw();
    }
}

/// A point of a tile's title with no button under it.
fn title(bench: &Bench, id: &str) -> (f32, f32) {
    let [x, y, _, h] = bench.rect(&format!("tile-{id}-head"));
    (x + 60.0, y + h / 2.0)
}

fn corner(bench: &Bench, id: &str) -> (f32, f32) {
    let [x, y, w, h] = bench.rect(&format!("tile-{id}"));
    (x + w - 10.0, y + h - 10.0)
}

/// How far apart two columns are.
fn step(bench: &Bench) -> f32 {
    (bench.rect("dash-grid")[2] + 12.0) / 12.0
}

const ROW: f32 = 44.0;
const SHIFT: Mods = Mods::SHIFT;

// ---- a tile, by hand and by keys

#[test]
fn a_tile_carried_by_its_title_pushes_the_others_down() {
    let mut bench = Bench::new();
    let by = step(&bench) * 4.0;
    bench.hold(title(&bench, "clock"), (by, 10.0));
    assert!(bench.drawn("dash-spot"), "where it lands is shown");
    assert!(bench.said().is_empty(), "nothing is saved while it is held");
    let at = title(&bench, "clock");
    bench.rt.pointer_up(at.0, at.1);
    bench.draw();
    assert!(!bench.drawn("dash-spot"));
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [4, 0, 4, 6]), tile("coins", [4, 6, 4, 6])])]));
    let [clock, coins] = ["tile-clock", "tile-coins"].map(|key| bench.rect(key));
    assert!(clock[0] == coins[0] && clock[1] < coins[1], "shown at once, before the server answers");
}

#[test]
fn a_corner_pulled_resizes_the_tile() {
    let mut bench = Bench::new();
    let by = step(&bench) * 2.0;
    bench.drag(corner(&bench, "clock"), (by, ROW * 2.0));
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [0, 0, 6, 8]), tile("coins", [4, 8, 4, 6])])]));
}

#[test]
fn a_press_on_a_title_or_a_tile_put_back_saves_nothing() {
    let mut bench = Bench::new();
    let from = title(&bench, "clock");
    bench.press_at(from);
    bench.drag(from, (3.0, 0.0));
    bench.drag(from, (20.0, 5.0));
    assert!(bench.said().is_empty());
    let before = bench.rect("tile-clock");
    bench.hold(from, (step(&bench) * 4.0, 0.0));
    bench.key(Key::Escape, Mods::default());
    bench.rt.pointer_up(from.0, from.1);
    bench.draw();
    assert!(bench.said().is_empty(), "given up");
    assert_eq!(bench.rect("tile-clock"), before);
}

#[test]
fn arrows_move_a_tile_and_shift_resizes_it() {
    let mut bench = Bench::new();
    bench.focus("tile-clock-head");
    bench.key(Key::Right, Mods::default());
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [1, 0, 4, 6]), tile("coins", [4, 6, 4, 6])])]));
    bench.key(Key::Left, Mods::default());
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [0, 0, 4, 6]), tile("coins", [4, 0, 4, 6])])]), "from what was just asked");
    bench.key(Key::Left, Mods::default());
    assert!(bench.said().is_empty(), "at the edge already");
    bench.key(Key::Down, SHIFT);
    assert_eq!(bench.saved()[0]["tiles"][0], tile("clock", [0, 0, 4, 7]));
    bench.key(Key::Right, SHIFT);
    assert_eq!(bench.saved()[0]["tiles"][0], tile("clock", [0, 0, 5, 7]));
}

#[test]
fn an_arrow_down_goes_under_the_next_tile_and_up_over_it() {
    let under = json!([board("one", &[tile("clock", [0, 0, 4, 6]), tile("coins", [0, 6, 4, 4])])]);
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &under);
    bench.focus("tile-clock-head");
    bench.key(Key::Down, Mods::default());
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [0, 4, 4, 6]), tile("coins", [0, 0, 4, 4])])]));
    bench.key(Key::Down, Mods::default());
    assert!(bench.said().is_empty(), "the lowest already");
    bench.key(Key::Up, Mods::default());
    assert_eq!(bench.saved(), under);
}

#[test]
fn a_tile_is_taken_off_from_its_menu_by_mouse_and_by_keys() {
    let left = json!([board("one", &[tile("coins", [4, 0, 4, 6])])]);
    let mut bench = Bench::new();
    bench.press("tile-clock-more-trigger");
    bench.press("tile-off");
    assert_eq!(bench.saved(), left);
    assert!(!bench.drawn("tile-clock"));

    let mut bench = Bench::new();
    bench.focus("tile-clock-more-trigger");
    bench.key(Key::Enter, Mods::default());
    bench.types("Take");
    bench.key(Key::Enter, Mods::default());
    assert_eq!(bench.saved(), left);
}

#[test]
fn arrows_pressed_faster_than_the_server_answers_all_count() {
    let mut bench = Bench::new();
    bench.focus("tile-clock-head");
    bench.key(Key::Down, SHIFT);
    let first = bench.saved();
    bench.key(Key::Down, SHIFT);
    bench.saved();
    bench.told(&first);
    bench.key(Key::Down, SHIFT);
    assert_eq!(bench.saved()[0]["tiles"][0]["h"], 9);
    // what the server settled on in the end is what is shown
    bench.told(&pair());
    bench.key(Key::Down, SHIFT);
    assert_eq!(bench.saved()[0]["tiles"][0]["h"], 7);
}

// ---- what fails, and what goes on meanwhile

#[test]
fn a_tile_dropped_with_no_server_goes_back_with_a_word() {
    let mut bench = Bench::new();
    let before = bench.rect("tile-clock");
    let by = step(&bench) * 4.0;
    bench.hold(title(&bench, "clock"), (by, 0.0));
    bench.lost();
    let at = title(&bench, "clock");
    bench.rt.pointer_up(at.0, at.1);
    bench.draw();
    assert_eq!(bench.rect("tile-clock"), before);
    assert!(!bench.rt.state.state.desk.ui().toasts.is_empty(), "said");
}

#[test]
fn what_never_reached_the_server_is_not_shown_as_saved_once_it_is_back() {
    let mut bench = Bench::new();
    let before = bench.rect("tile-clock");
    bench.focus("tile-clock-head");
    bench.key(Key::Down, SHIFT);
    bench.saved();
    bench.lost();
    assert!(bench.rect("tile-clock")[3] > before[3], "kept while nobody knows");
    bench.up.store(true, Ordering::SeqCst);
    bench.hears(&hello(&mods(), &pair()));
    assert_eq!(bench.rect("tile-clock"), before);
}

#[test]
fn a_mod_deleted_while_it_is_carried_is_let_go() {
    let mut bench = Bench::new();
    let by = step(&bench) * 4.0;
    bench.hold(title(&bench, "clock"), (by, 0.0));
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("coins", json!({}))] }));
    bench.rt.pointer_up(700.0, 300.0);
    bench.draw();
    assert!(bench.said().is_empty() && !bench.drawn("dash-spot") && !bench.drawn("tile-clock"));
}

#[test]
fn leaving_the_dashboards_lets_go_of_what_was_held() {
    let mut bench = Bench::new();
    let by = step(&bench) * 4.0;
    bench.hold(title(&bench, "clock"), (by, 0.0));
    bench.act(|desk| desk.set_view(View::Focus));
    bench.rt.pointer_up(700.0, 300.0);
    bench.act(|desk| desk.set_view(View::Dashboards));
    assert!(bench.said().is_empty() && !bench.drawn("dash-spot"));
}

// ---- the pages of the mods

fn twelve() -> (Value, Value) {
    let ids: Vec<String> = (0..12).map(|at| format!("m{at:02}")).collect();
    let mods: Vec<Value> = ids.iter().map(|id| a_mod(id, json!({}))).collect();
    let tiles: Vec<Value> = ids.iter().zip(0_u64..).map(|(id, at)| tile(id, [at % 3 * 4, at / 3 * 8, 4, 8])).collect();
    (json!(mods), json!([board("one", &tiles)]))
}

#[test]
fn a_page_scrolled_under_the_head_is_cut_at_the_edge_of_the_grid() {
    let (mods, dashboards) = twelve();
    let mut bench = Bench::sized((1500.0, 900.0), &mods, &dashboards);
    for id in 0..12 {
        assert!(bench.says(&format!("M{id:02}, on the dashboard")));
    }
    let [x, top, w, _] = bench.rect("dash-scroll");
    let head = bench.rect("dash-head");
    assert!(head[1] + head[3] <= top);
    bench.rt.set_wheel_glide(false);
    bench.rt.wheel_event(WheelEvent::new(0.0, -100.0).at(x + w / 2.0, top + 200.0));
    bench.draw();
    let views = bench.rt.native_views();
    let under: Vec<_> = views.iter().filter(|view| view.rect[1] < top).collect();
    assert_eq!(under.len(), 3, "the first row is partly under the head");
    for view in under {
        let clip = view.clip.expect("it is cut");
        assert!(clip[1] >= top - 0.5, "{clip:?} shows above {top}");
    }
}

#[test]
fn a_page_that_comes_into_sight_is_asked_for_again() {
    let (mods, dashboards) = twelve();
    let mut bench = Bench::sized((1500.0, 900.0), &mods, &dashboards);
    let [x, top, w, h] = bench.rect("dash-scroll");
    assert!(bench.rect("tile-m11")[1] > top + h, "it starts out of sight");
    let in_sight = |bench: &Bench, id: &str| super::scene(&bench.rt.state).shows(&bench.rt.state, id);
    assert!(!in_sight(&bench, "m11") && in_sight(&bench, "m00"));
    bench.rt.set_wheel_glide(false);
    bench.rt.wheel_event(WheelEvent::new(0.0, -5000.0).at(x + w / 2.0, top + 200.0));
    bench.draw();
    assert!(in_sight(&bench, "m11") && !in_sight(&bench, "m00"));
}

#[test]
fn a_tile_carried_to_the_edge_scrolls_the_dashboard_and_lands_there() {
    let (mods, dashboards) = twelve();
    let mut bench = Bench::sized((1500.0, 900.0), &mods, &dashboards);
    let [_, top, _, h] = bench.rect("dash-scroll");
    let from = title(&bench, "m00");
    bench.hold(from, (0.0, top + h - 6.0 - from.1));
    for _ in 0..240 {
        bench.rt.frame(1.0 / 60.0);
    }
    assert!(bench.rect("dash-grid")[1] < top, "scrolled");
    let held = title(&bench, "m00");
    assert!((held.1 - (top + h - 6.0)).abs() < 30.0, "it stays under the pointer: {held:?}");
    bench.rt.pointer_up(from.0, top + h - 6.0);
    bench.draw();
    let saved = bench.saved();
    let lowest = saved[0]["tiles"].as_array().expect("tiles").iter().filter(|tile| tile["x"] == 0).max_by_key(|tile| tile["y"].as_u64()).expect("one")["mod"].clone();
    assert_eq!(lowest, "m00", "{saved}");
}

#[test]
fn a_carried_tile_is_over_the_page_of_another() {
    let mut bench = Bench::new();
    let by = step(&bench) * 3.0;
    bench.hold(title(&bench, "clock"), (by, 60.0));
    let [x, y, ..] = bench.rect("tile-clock");
    let coins = bench.rect("mod-page-coins");
    let views = bench.rt.native_views();
    let view = views.iter().find(|view| (view.rect[0] - coins[0]).abs() < 1.0 && (view.rect[1] - coins[1]).abs() < 1.0).expect("its page");
    assert!(view.occluders.iter().any(|hole| hole.rect[0] <= x.max(coins[0]) + 1.0 && hole.rect[1] <= y.max(coins[1]) + 1.0), "{:?}", view.occluders);
}

#[test]
fn the_corner_is_cut_out_of_the_page_once_the_tile_is_pointed_at() {
    let mut bench = Bench::new();
    let at = corner(&bench, "clock");
    bench.rt.pointer_move(at.0, at.1);
    bench.draw();
    assert!(cut_at(&bench, "clock", at), "the page would take the press: {:?}", bench.rt.native_views().iter().map(|view| &view.occluders).collect::<Vec<_>>());
}

/// Is the page of this tile cut out at that point, so the window gets the pointer there?
fn cut_at(bench: &Bench, id: &str, at: (f32, f32)) -> bool {
    let page = bench.rect(&format!("mod-page-{id}"));
    let views = bench.rt.native_views();
    let view = views.iter().find(|view| (view.rect[0] - page[0]).abs() < 1.0).expect("its page");
    let holds = |hole: [f32; 4]| hole[0] <= at.0 && at.0 <= hole[0] + hole[2] && hole[1] <= at.1 && at.1 <= hole[1] + hole[3];
    view.occluders.iter().any(|hole| holds(hole.rect))
}

/// Outside macOS the page's view keeps the pointer: the tile is never told it is pointed at.
#[test]
fn outside_macos_the_corner_is_there_without_a_pointer_and_resizes() {
    super::view::MAC.set(false);
    let mut bench = Bench::new();
    assert!(cut_at(&bench, "clock", corner(&bench, "clock")));
    let by = step(&bench) * 2.0;
    bench.drag(corner(&bench, "clock"), (by, ROW * 2.0));
    assert_eq!(bench.saved(), json!([board("one", &[tile("clock", [0, 0, 6, 8]), tile("coins", [4, 8, 4, 6])])]));
}

#[test]
fn on_macos_the_corner_waits_for_the_pointer() {
    super::view::MAC.set(true);
    let bench = Bench::new();
    assert!(!cut_at(&bench, "clock", corner(&bench, "clock")));
}

// ---- narrow, empty, being built

#[test]
fn a_narrow_window_has_one_column_as_tall_as_its_pages_that_nothing_moves() {
    let two = json!([board("one", &[tile("clock", [6, 0, 6, 6]), tile("coins", [0, 0, 6, 8])])]);
    let mut bench = Bench::sized((640.0, 900.0), &mods(), &two);
    let [clock, coins] = ["tile-clock", "tile-coins"].map(|key| bench.rect(key));
    let grid = bench.rect("dash-grid");
    assert_eq!((clock[2], coins[2]), (grid[2], grid[2]));
    assert_eq!(clock[1], coins[1] + coins[3] + 12.0, "in reading order");
    assert!(!bench.drawn("tile-clock-corner"));
    bench.drag(title(&bench, "clock"), (0.0, -300.0));
    bench.focus("tile-clock-head");
    bench.key(Key::Up, Mods::default());
    assert!(bench.said().is_empty());
    bench.fits(120.0);
    let tall: Vec<f32> = ["tile-clock", "tile-coins"].iter().map(|key| bench.rect(key)[3]).collect();
    assert!(tall.contains(&(120.0 + 42.0)), "one is as tall as its page, under its title: {tall:?}");
}

#[test]
fn an_empty_dashboard_says_so_and_takes_a_first_mod() {
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &json!([board("one", &[])]));
    assert!(bench.says(t().mods.dashboards.empty) && bench.says(t().mods.dashboards.empty_text));
    assert!(!bench.drawn("dash-add-trigger") && bench.drawn("dash-first-clock"), "they are there to be taken");
    bench.press("dash-first-coins");
    let saved = bench.saved();
    assert_eq!(saved[0]["tiles"][0]["mod"], "coins");
    assert!(bench.drawn("tile-coins"));
    // another one, where there is room
    bench.told(&saved);
    bench.press("dash-edit");
    bench.press("dash-add-trigger");
    bench.press("dash-add-clock");
    let saved = bench.saved();
    assert_eq!((saved[0]["tiles"][1]["x"].as_u64(), saved[0]["tiles"][1]["y"].as_u64()), (saved[0]["tiles"][0]["w"].as_u64(), Some(0)));
}

#[test]
fn a_mod_being_built_says_by_whom_never_by_a_name_it_does_not_have() {
    let draft = |more: Value| json!([a_mod("draft", json!({ "draft": true })), a_mod("coins", more)]);
    let mut bench = Bench::sized((1500.0, 900.0), &draft(json!({})), &json!([board("one", &[tile("draft", [0, 0, 4, 6])])]));
    assert!(bench.says("Writer is coding it") && !bench.drawn("tile-draft-reload"));
    bench.press("tile-draft-session");
    assert_eq!(bench.rt.state.state.opened(), Some("w"));
    let mut bench = Bench::sized((1500.0, 900.0), &draft(json!({})), &json!([board("one", &[tile("draft", [0, 0, 4, 6])])]));
    bench.hears(&json!({ "t": "session", "session": { "id": "w", "name": "Writer", "state": "work", "cwd": "/mods/draft", "hidden": true } }));
    assert!(!bench.says("Claude") && bench.says(&(t().mods.building)(None)));
}

// ---- before one is open

/// None was left open.
fn home(mods: &Value, dashboards: &Value) -> Bench {
    let mut bench = Bench::sized((1500.0, 900.0), mods, dashboards);
    bench.act(|desk| desk.keep("dashboard", json!("")));
    bench
}

#[test]
fn they_all_show_until_one_is_opened_and_the_way_back_leads_there() {
    let mut bench = home(&mods(), &two());
    assert!(bench.drawn("dash-open-one") && bench.drawn("dash-open-two") && !bench.drawn("dash-head"));
    bench.press("dash-open-two");
    assert!(bench.drawn("tile-coins") && !bench.drawn("dash-open-two"));
    assert_eq!(bench.rt.state.state.desk.kept("dashboard"), Some(&json!("two")));
    bench.act(|desk| desk.set_view(View::Focus));
    bench.act(|desk| desk.set_view(View::Dashboards));
    assert!(bench.drawn("tile-coins"), "the rail leads to the one left open");
    bench.press("dash-back");
    assert!(bench.drawn("dash-open-two") && !bench.drawn("tile-coins"));
}

#[test]
fn its_tile_has_what_is_done_with_it() {
    let mut bench = home(&mods(), &two());
    assert!(!bench.drawn("dash-own-two-remove"));
    let [x, y, w, h] = bench.rect("dash-open-two");
    bench.rt.pointer_move(x + w / 2.0, y + h / 2.0);
    bench.draw();
    bench.press("dash-own-two-remove");
    assert!(bench.says("Delete “TWO”?"));
    bench.press("dash-remove-yes");
    assert_eq!(bench.saved(), json!([two()[0]]));
}

#[test]
fn one_is_described_to_the_usual_agent_and_opened_once_made() {
    let mut bench = home(&mods(), &two());
    bench.press("dash-describe");
    bench.types("My errors");
    bench.key(Key::Enter, Mods::default());
    let asked = bench.said().remove(0);
    let options = &asked["options"];
    assert_eq!((&asked["t"], &options["background"]), (&json!("create"), &json!("dashboard")));
    assert!(options["text"].as_str().is_some_and(|text| text.contains("My errors") && text.contains("save_dashboard")));
    assert!(options.get("provider").is_none() && options.get("model").is_none(), "the settings say which agent: {options}");
    let writer = |state: &str| json!({ "t": "session", "session": { "id": "made", "name": "Ada", "state": state, "cwd": "/work", "hidden": true, "turns": 1 } });
    bench.hears(&writer("work"));
    assert!(bench.says(t().mods.dashboards.ask.busy));
    let mut more = two();
    more.as_array_mut().expect("a list").push(board("three", &[tile("clock", [0, 0, 4, 6])]));
    bench.told(&more);
    bench.hears(&writer("wait"));
    assert!(bench.drawn("tile-clock"), "it is opened");
    assert_eq!(bench.rt.state.state.desk.kept("dashboard"), Some(&json!("three")));
}

#[test]
fn the_one_shown_is_changed_by_its_field() {
    let mut bench = Bench::new();
    assert!(!bench.drawn("dash-change"), "nothing over it nor under it while it is only looked at");
    bench.press("dash-edit");
    let (bar, tiles) = (bench.rect("dash-ask"), bench.rect("dash-scroll"));
    assert!(bar[1] >= tiles[1] + tiles[3], "under the tiles, never over one");
    bench.press("dash-change");
    bench.types("Add the weather");
    bench.key(Key::Enter, Mods::default());
    let text = bench.said().remove(0)["options"]["text"].take();
    assert!(text.as_str().is_some_and(|text| text.contains("Add the weather") && text.contains("one")), "{text}");
}

#[test]
fn a_ready_made_one_installs_what_it_lacks_then_opens() {
    let entry = |id: &str| json!({ "id": id, "version": 1, "icon": "list", "name": { "en": id, "fr": id }, "description": { "en": "", "fr": "" } });
    let held = |id: &str| a_mod(id, json!({ "catalog": { "id": id, "version": 1 } }));
    let mut again = hello(&json!([held("sentry")]), &json!([]));
    again["modCatalog"] = json!([entry("sentry"), entry("kanban")]);
    let mut bench = home(&json!([held("sentry")]), &json!([]));
    bench.hears(&again);
    bench.said();
    assert!(!bench.drawn("dash-start-day"), "of mods there are");
    bench.press("dash-start-watch");
    assert_eq!(bench.said(), [json!({ "t": "installMod", "entry": "kanban" })]);
    bench.hears(&json!({ "t": "mods", "mods": [held("sentry"), held("kanban")] }));
    let saved = bench.saved();
    assert_eq!((saved[0]["name"].as_str(), saved[0]["tiles"].as_array().map(Vec::len)), (Some("On call"), Some(2)));
    assert!(bench.drawn("tile-kanban"));
}

// ---- several dashboards

fn two() -> Value {
    json!([board("one", &[tile("clock", [0, 0, 4, 6])]), board("two", &[tile("coins", [0, 0, 4, 6])])])
}

#[test]
fn a_tab_shows_its_dashboard_which_is_there_at_the_next_start() {
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &two());
    assert!(bench.drawn("tile-clock") && !bench.drawn("tile-coins"));
    bench.press("dash-tab-two");
    assert!(!bench.drawn("tile-clock") && bench.drawn("tile-coins"));
    assert_eq!(bench.rt.state.state.desk.kept("dashboard"), Some(&json!("two")), "under the page's key");
    assert!(bench.said().is_empty());
}

#[test]
fn a_dashboard_is_made_named_and_deleted() {
    let mut bench = home(&mods(), &pair());
    bench.press("dash-create");
    let made = bench.saved();
    assert_eq!((made[1]["name"].as_str(), made[1]["tiles"].as_array().map(Vec::len)), (Some("Dashboard 2"), Some(0)));
    bench.told(&made);
    // its name is selected: what is typed takes its place
    bench.types("Money");
    bench.key(Key::Enter, Mods::default());
    let named = bench.saved();
    assert_eq!(named[1]["name"], "Money");
    bench.told(&named);
    bench.press("dash-delete");
    assert!(bench.says("Delete “Money”?") && bench.said().is_empty(), "asked first");
    bench.press("dash-remove-yes");
    assert_eq!(bench.saved(), pair());
    assert!(bench.drawn("dash-open-one"), "the others are shown");
}

#[test]
fn a_name_given_up_or_left_empty_stays_and_one_left_for_elsewhere_is_kept() {
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &two());
    let double = |bench: &mut Bench, key: &str| {
        let [x, y, w, h] = bench.rect(key);
        for _ in 0..2 {
            bench.rt.pointer_down(x + w / 2.0, y + h / 2.0);
            bench.rt.pointer_up(x + w / 2.0, y + h / 2.0);
            bench.rt.frame(1.0 / 60.0);
        }
        bench.draw();
    };
    double(&mut bench, "dash-tab-two");
    bench.types("Other");
    bench.key(Key::Escape, Mods::default());
    assert!(bench.said().is_empty() && bench.drawn("dash-tab-two"));
    double(&mut bench, "dash-tab-two");
    bench.types("  ");
    bench.key(Key::Enter, Mods::default());
    assert!(bench.said().is_empty());
    double(&mut bench, "dash-tab-two");
    bench.types("Other");
    let at = title(&bench, "coins");
    bench.press_at(at);
    assert_eq!(bench.saved()[1]["name"], "Other");
}

#[test]
fn the_menu_of_a_tab_is_for_that_dashboard() {
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &two());
    let [x, y, w, h] = bench.rect("dash-tab-two");
    bench.rt.secondary_down(x + w / 2.0, y + h / 2.0);
    bench.rt.secondary_up(x + w / 2.0, y + h / 2.0);
    bench.draw();
    bench.press("dash-remove");
    assert!(bench.says("Delete “TWO”?"));
    bench.press("dash-remove-no");
    assert!(!bench.says("Delete “TWO”?") && bench.said().is_empty());
}

// ---- a mod of a tile

#[test]
fn its_settings_slide_over_the_dashboard() {
    let mut bench = Bench::new();
    let before = bench.rect("dash-scroll");
    bench.press("tile-clock-more-trigger");
    bench.press("mod-settings");
    assert_eq!(bench.rect("dashboards-panel")[2], crate::screens::shared::place::PANEL);
    assert_eq!(bench.rect("dash-scroll"), before, "the dashboard stays as it is under them");
    bench.press("mod-set-close");
    assert!(!bench.drawn("dashboards-panel"));
    bench.act(|desk| desk.open_mod_settings(Some("clock")));
    bench.key(Key::Escape, Mods::default());
    assert!(!bench.drawn("dashboards-panel"));
}

#[test]
fn edited_each_tile_can_be_taken_off() {
    let mut bench = Bench::new();
    bench.press("dash-edit");
    assert!(!bench.drawn("tile-clock-more-trigger"));
    assert!(!bench.drawn("tile-clock-before"), "the first one");
    bench.press("tile-coins-before");
    assert_eq!(bench.saved()[0]["tiles"][1], tile("coins", [0, 0, 4, 6]));
    bench.told(&pair());
    bench.press("tile-clock-off");
    assert_eq!(bench.saved(), json!([board("one", &[tile("coins", [4, 0, 4, 6])])]));
    bench.press("dash-edit");
    assert!(bench.drawn("tile-coins-more-trigger") && !bench.drawn("tile-coins-off"));
}

#[test]
fn one_that_fills_the_window_gives_it_back_on_escape() {
    let mut bench = Bench::new();
    bench.press("dash-full");
    assert!(bench.drawn("tile-clock") && !bench.drawn("rail-mods"));
    bench.key(Key::Escape, Mods::default());
    assert!(bench.drawn("tile-clock") && bench.drawn("rail-mods"));
}

#[test]
fn a_mod_goes_to_the_trash_after_a_yes() {
    let mut bench = Bench::new();
    bench.press("tile-clock-more-trigger");
    bench.press("tile-trash");
    assert!(bench.says("Move “Clock” to the Trash?") && bench.said().is_empty());
    bench.press("tile-trash-yes");
    assert_eq!(bench.said(), [json!({ "t": "deleteMod", "id": "clock" })]);
}

#[test]
fn what_is_new_keeps_its_dot_until_the_pointer_comes() {
    let fresh = json!([a_mod("clock", json!({ "unread": true })), a_mod("coins", json!({}))]);
    let mut bench = Bench::sized((1500.0, 900.0), &fresh, &pair());
    assert!(bench.drawn("tile-clock-news") && !bench.drawn("tile-coins-news"));
    bench.hears(&json!({ "t": "mods", "mods": mods() }));
    assert!(bench.drawn("tile-clock-news"), "seen by the server as soon as it is shown, not yet by the user");
    let at = title(&bench, "clock");
    bench.rt.pointer_move(at.0, at.1);
    bench.draw();
    assert!(!bench.drawn("tile-clock-news"));
}

#[test]
fn a_linked_device_shows_the_dashboards_as_they_are() {
    let mut bench = Bench::new();
    bench.hears(&json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": false } }));
    assert!(bench.drawn("tile-clock"));
    for key in ["dash-change", "dash-edit", "dash-add-trigger", "tile-clock-corner"] {
        assert!(!bench.drawn(key), "{key}");
    }
    let by = step(&bench) * 4.0;
    bench.drag(title(&bench, "clock"), (by, 0.0));
    assert!(bench.said().is_empty());
}

#[test]
fn the_time_of_its_data_is_told_and_goes_on() {
    let now = super::clock();
    let dated = json!([a_mod("clock", json!({ "dataAt": now - 200_000.0 })), a_mod("coins", json!({}))]);
    let bench = Bench::sized((1500.0, 900.0), &dated, &pair());
    assert!(bench.says("3m ago"), "{}", bench.rt.accessibility_json());
    assert!(bench.rt.next_wake().is_some_and(|wake| wake.as_secs() <= 60), "it is written again as time goes");
}

/// The hooks are called in every window: one that is not the main one leaves the dashboards alone.
#[test]
fn news_of_the_settings_is_not_an_answer_while_nothing_was_asked() {
    let mut bench = Bench::new();
    bench.rt.update(|app, tx| <super::Dashboards as Place>::changed(app, &Change::Store(store::Change::Preferences), tx));
    bench.draw();
    assert!(bench.drawn("tile-clock") && bench.said().is_empty());
}

#[test]
fn a_mod_of_the_catalogue_is_installed_from_the_menu_and_put_there() {
    let mut bench = Bench::sized((1500.0, 900.0), &mods(), &pair());
    let entry = |id: &str| json!({ "id": id, "version": 1, "icon": "list", "name": { "en": "Jira", "fr": "Jira" }, "description": { "en": "Your issues", "fr": "" } });
    let mut again = hello(&mods(), &pair());
    again["modCatalog"] = json!([entry("jira")]);
    bench.hears(&again);
    bench.said();
    bench.press("dash-edit");
    bench.press("dash-add-trigger");
    assert!(bench.says("Install Jira"));
    bench.press("dash-install-jira");
    assert_eq!(bench.said(), [json!({ "t": "installMod", "entry": "jira" })]);
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("clock", json!({})), a_mod("coins", json!({})), a_mod("jira", json!({ "catalog": { "id": "jira", "version": 1 } }))] }));
    let kept = bench.said();
    let tiles = kept.iter().find_map(|one| one["preferences"]["dashboards"][0]["tiles"].as_array().cloned()).expect("laid out");
    assert!(tiles.iter().any(|tile| tile["mod"] == "jira"), "it takes its place once it is there");
}

#[test]
fn a_dashboard_with_nothing_on_it_is_not_no_dashboard() {
    let bench = Bench::sized((1500.0, 900.0), &mods(), &json!([board("one", &[])]));
    assert!(bench.says(t().mods.dashboards.empty));
}

#[test]
fn a_tile_asks_about_its_mods_files_in_place_of_its_page() {
    let file = |state: &str| json!([{ "name": "limits", "real": "/home/sam/team/limits.json", "state": state }]);
    let clock = |state: &str| json!([a_mod("clock", json!({ "fileStates": file(state) }))]);
    let dashboards = json!([board("one", &[tile("clock", [0, 0, 4, 10])])]);
    let mut bench = Bench::sized((1500.0, 900.0), &clock("ask"), &dashboards);
    assert!(bench.says("Let Clock change this file?") && bench.says("/home/sam/team/limits.json"));
    assert!(bench.rt.native_views().is_empty());
    bench.press("files-clock-allow");
    assert_eq!(bench.said(), [json!({ "t": "allowModFiles", "id": "clock", "files": [{ "name": "limits", "real": "/home/sam/team/limits.json" }], "allow": true })]);
    bench.hears(&json!({ "t": "mods", "mods": clock("allowed") }));
    assert_eq!(bench.rt.native_views().len(), 1);
}
