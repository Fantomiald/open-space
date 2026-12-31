//! The stack in the whole window, headless: windows carried, docked, left free and resized, by hand and by the keys.

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, PhysicalInput, Runtime, el};
use serde_json::{Value, json};
use snowkite_core::Part;
use snowkite_core::net::link::News;
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::layout::Rect;
use snowkite_core::state::layout::docking::mod_slot;
use snowkite_core::state::layout::out::MOD_HEAD;
use snowkite_core::words::t;

use super::{Stack, title_bar};
use crate::testing::nowhere;
use crate::{Place, Snowkite, app};

type Window = Runtime<Snowkite>;

const ENV: Env = Env { system_dark: true, scale: 1.0 };

/// Enough frames for measures and glides to come to rest.
fn draw(rt: &mut Window) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn hears(rt: &mut Window, value: &Value) {
    let message = protocol::parse(&value.to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    draw(rt);
}

fn hello(rt: &mut Window, ids: &[&str]) {
    let sessions: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "name": id, "title": null, "state": "wait" })).collect();
    hears(rt, &json!({ "t": "hello", "sessions": sessions, "mods": [{ "id": "demo", "name": "Demo", "url": "http://demo.localhost:9/mods/k3y/demo/", "version": 1 }] }));
}

fn blank(size: (f32, f32)) -> Window {
    let (outbox, _) = nowhere();
    let (_, news) = unbounded();
    let mut rt = app(Snowkite::new(outbox, news, None, None::<Part>)).headless_runtime(size, ENV);
    draw(&mut rt);
    rt
}

/// The sessions named, open side by side in a large window: the last one on the left.
fn window(ids: &[&str]) -> Window {
    let mut rt = blank((1700.0, 900.0));
    hello(&mut rt, ids);
    for id in ids {
        rt.update(|app, tx| app.show_beside(id, tx));
    }
    draw(&mut rt);
    rt
}

fn columns(rt: &Window) -> Vec<Vec<&str>> {
    rt.state.state.desk.ui().columns.iter().map(|column| column.iter().map(String::as_str).collect()).collect()
}

fn rect(rt: &Window, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.0)
}

fn alt(rt: &mut Window, held: bool) {
    rt.physical_input(PhysicalInput::Modifiers(Mods { alt: held, ..Mods::default() }));
    draw(rt);
}

/// Takes the window of `id` by its middle with Alt, and carries it there, without letting go.
fn take(rt: &mut Window, id: &str, to: (f32, f32)) {
    alt(rt, true);
    let (x, y) = middle(rect(rt, &format!("slot-{id}")));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move((x + to.0) / 2.0, (y + to.1) / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    draw(rt);
}

fn let_go(rt: &mut Window, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    alt(rt, false);
}

fn carry(rt: &mut Window, id: &str, to: (f32, f32)) {
    take(rt, id, to);
    let_go(rt, to);
}

/// A drag from one point to another.
fn drag(rt: &mut Window, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to.0, to.1);
    draw(rt);
}

fn press(rt: &mut Window, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(rt);
}

fn key(rt: &mut Window, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    draw(rt);
}

fn free(rt: &Window, id: &str) -> Option<Rect> {
    rt.state.state.desk.ui().free.boxes.get(id).copied()
}

#[test]
fn the_windows_fill_the_stack_with_a_hairline_between_them() {
    let rt = window(&["a", "b", "c"]);
    assert_eq!(columns(&rt), [["c"], ["b"], ["a"]]);
    let stack = rect(&rt, "stack");
    let [c, b, a] = ["slot-c", "slot-b", "slot-a"].map(|key| rect(&rt, key));
    assert!((c[0] - stack[0]).abs() < 1.0 && (a[0] + a[2] - stack[0] - stack[2]).abs() < 1.0, "{stack:?} {c:?} {a:?}");
    assert!((b[0] - c[0] - c[2] - 1.0).abs() < 1.0 && (a[0] - b[0] - b[2] - 1.0).abs() < 1.0, "{c:?} {b:?} {a:?}");
    assert!([a, b, c].iter().all(|slot| (slot[3] - stack[3]).abs() < 1.0));
}

#[test]
fn the_windows_of_the_grid_share_one_frame() {
    let mut rt = window(&["a", "b", "c"]);
    let of = |rt: &Window, id: &str| super::joint(&rt.state, id).map(|joint| (joint.sides, joint.corners.map(|corner| corner > 0.0)));
    // from the left: c, b, a
    assert_eq!(of(&rt, "c"), Some(([1.0, 0.0, 1.0, 1.0], [true, false, false, true])));
    assert_eq!(of(&rt, "b"), Some(([1.0, 0.0, 1.0, 0.0], [false; 4])));
    assert_eq!(of(&rt, "a"), Some(([1.0, 1.0, 1.0, 0.0], [false, true, true, false])));
    let [x, y, w, h] = rect(&rt, "slot-b");
    take(&mut rt, "b", (x + w / 2.0, y + h / 2.0 + 30.0));
    assert_eq!(of(&rt, "b"), None, "carried, it is a card of its own");
}

#[test]
fn a_window_is_carried_from_slot_to_slot() {
    let mut rt = window(&["a", "b"]);
    assert_eq!(columns(&rt), [["b"], ["a"]]);
    let [x, y, w, h] = rect(&rt, "slot-a");
    // over the right side of a: a column of its own after it
    let to = (x + w - 20.0, y + h / 2.0);
    take(&mut rt, "b", to);
    assert_eq!(columns(&rt), [["b"], ["a"]], "nothing is moved before it is let go");
    assert!(rect(&rt, "slot-a")[0] < x - 100.0, "the others show the place it would take");
    let_go(&mut rt, to);
    assert_eq!(columns(&rt), [["a"], ["b"]]);
    // over the top of the other one: above it, in its column
    let [x, y, w, _] = rect(&rt, "slot-a");
    carry(&mut rt, "b", (x + w / 2.0, y + 10.0));
    assert_eq!(columns(&rt), [["b", "a"]]);
    let ([bx, by, _, bh], [ax, ay, ..]) = (rect(&rt, "slot-b"), rect(&rt, "slot-a"));
    assert!((ax - bx).abs() < 1.0 && (ay - by - bh - 1.0).abs() < 1.0);
}

#[test]
fn let_go_in_the_void_it_floats_there_and_comes_back_to_the_grid() {
    let mut rt = window(&["a", "b"]);
    let before = rect(&rt, "slot-b");
    let [x, y, w, h] = rect(&rt, "slot-a");
    let to = (x + w / 2.0, y + h / 2.0 + 60.0);
    take(&mut rt, "b", to);
    let held = rect(&rt, "slot-b");
    assert!((held[2] - before[2]).abs() <= 1.0 && (held[3] - before[3]).abs() <= 1.0, "it keeps its size: {before:?} {held:?}");
    let_go(&mut rt, to);
    assert_eq!(columns(&rt), [["a"]]);
    assert!(free(&rt, "b").is_some());
    assert!(near(rect(&rt, "slot-b"), held), "where it was let go");
    assert_eq!(rt.state.state.desk.shown(), ["a", "b"], "still open");
    let stack = rect(&rt, "stack");
    assert!(near(rect(&rt, "slot-a"), stack), "the grid is shared again");

    rt.update(|app, tx| app.act(tx, |desk| desk.tidy_windows()));
    draw(&mut rt);
    assert_eq!((columns(&rt), free(&rt, "b")), (vec![vec!["b"], vec!["a"]], None));
}

#[test]
fn pushed_out_of_the_edge_it_takes_the_half_of_the_stack() {
    let mut rt = window(&["a", "b"]);
    // with no column under the pointer: over the side of one, a window takes a column of its own
    let to = middle(rect(&rt, "slot-a"));
    carry(&mut rt, "b", to);
    rt.update(|app, tx| app.close("a", tx));
    draw(&mut rt);
    let [x, y, w, h] = rect(&rt, "stack");
    let to = (x + w + 60.0, y + h / 2.0);
    take(&mut rt, "b", to);
    let zone = rect(&rt, "zone");
    assert!((zone[0] - x - w / 2.0).abs() < 12.0 && (zone[2] - w / 2.0).abs() < 24.0, "the right half is shown: {zone:?}");
    let_go(&mut rt, to);
    assert!(near(rect(&rt, "slot-b"), zone));
    assert!(rt.presented("zone").is_none());
}

#[test]
fn escape_or_a_session_that_closes_ends_a_drag_and_moves_nothing() {
    let mut rt = window(&["a", "b"]);
    let (before, to) = (rect(&rt, "slot-b"), middle(rect(&rt, "slot-a")));
    take(&mut rt, "b", to);
    key(&mut rt, Key::Escape);
    assert!(near(rect(&rt, "slot-b"), before));
    let_go(&mut rt, to);
    assert_eq!(columns(&rt), [["b"], ["a"]]);
    assert_eq!(rt.state.state.desk.shown().len(), 2, "Escape ends the drag, not the session");

    take(&mut rt, "b", to);
    rt.update(|app, tx| app.close("b", tx));
    draw(&mut rt);
    assert!(rt.state.stack.carry.is_none());
    let_go(&mut rt, to);
    assert_eq!((columns(&rt), free(&rt, "b")), (vec![vec!["a"]], None));

    // the window goes behind in the middle of it
    hello(&mut rt, &["a", "b"]);
    rt.update(|app, tx| app.show_beside("b", tx));
    draw(&mut rt);
    rt.window_focus(true);
    take(&mut rt, "b", to);
    rt.window_focus(false);
    draw(&mut rt);
    assert!(rt.state.stack.carry.is_none());
    assert_eq!(columns(&rt), [["b"], ["a"]]);
}

#[test]
fn a_window_closed_beside_the_one_carried_does_not_drop_it() {
    let mut rt = window(&["a", "b", "c"]);
    let to = middle(rect(&rt, "slot-a"));
    take(&mut rt, "c", to);
    hears(&mut rt, &json!({ "t": "forgotten", "sessionId": "b" }));
    assert!(rt.state.stack.carried().is_some());
    let_go(&mut rt, to);
    assert!(free(&rt, "c").is_some());
}

/// The stack with a title bar over the window of "a", with a button in it.
fn with_bar(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let button = el().key("button").size(40.0, 20.0).on_press(|app: &mut Snowkite, tx: &mut rune::Tx| app.close("b", tx));
    let bar = title_bar(el().key("bar"), "a").pin(Some(600.0), Some(0.0), None, None).w(200.0).h(30.0).paint_order(90).child(button);
    el().w_full().h_full().child(Stack::view(app, cx).w_full()).child(bar)
}

#[test]
fn the_title_bar_carries_the_window_and_its_buttons_keep_their_click() {
    let (outbox, _) = nowhere();
    let (_, news) = unbounded();
    let mut spec = AppSpec::<Snowkite>::without_init("Snowkite", (1200., 800.), with_bar);
    spec.poll = Some(crate::poll);
    let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime((1200., 800.), ENV);
    draw(&mut rt);
    hello(&mut rt, &["a", "b"]);
    rt.update(|app, tx| app.show_beside("b", tx));
    draw(&mut rt);
    assert_eq!(columns(&rt), [["b"], ["a"]]);
    press(&mut rt, (700.0, 15.0));
    assert_eq!((columns(&rt).len(), rt.state.stack.carry.as_ref().and_then(|carry| carry.pointer)), (2, None), "a click moves nothing");
    drag(&mut rt, (700.0, 15.0), (20.0, 400.0));
    assert_eq!(columns(&rt), [["a"], ["b"]]);
    press(&mut rt, (610.0, 10.0));
    assert_eq!(columns(&rt), [["a"]]);
}

#[test]
fn alt_let_go_gives_the_window_its_clicks_back() {
    let mut rt = window(&["a", "b"]);
    alt(&mut rt, true);
    assert!(rt.presented("take").is_some());
    alt(&mut rt, false);
    assert!(rt.presented("take").is_none());
    let at = middle(rect(&rt, "s-a/composer/scroll/message"));
    press(&mut rt, at);
    key(&mut rt, Key::Text("x".into()));
    assert_eq!(rt.state.message_box.text("a"), "x");
}

#[test]
fn a_gutter_shares_the_room_by_the_mouse_and_the_keys() {
    let mut rt = window(&["a", "b"]);
    let gutter = rect(&rt, "gutter-column-b");
    let from = middle(gutter);
    let width = rect(&rt, "slot-b")[2];
    drag(&mut rt, from, (from.0 + 100.0, from.1));
    assert!((rect(&rt, "slot-b")[2] - width - 100.0).abs() <= 1.0);
    // no narrower than a column can be
    let from = middle(rect(&rt, "gutter-column-b"));
    drag(&mut rt, from, (from.0 - 2000.0, from.1));
    assert!((rect(&rt, "slot-b")[2] - 320.0).abs() <= 1.0);
    // by the arrows, then shared out evenly
    rt.update(|_, tx| tx.focus("gutter-column-b", true));
    draw(&mut rt);
    key(&mut rt, Key::Right);
    assert!((rect(&rt, "slot-b")[2] - 336.0).abs() <= 1.0);
    key(&mut rt, Key::Enter);
    assert!((rect(&rt, "slot-b")[2] - width).abs() <= 1.0);
    drag(&mut rt, middle(gutter), (from.0 + 60.0, from.1));
    let at = middle(rect(&rt, "gutter-column-b"));
    for _ in 0..2 {
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
        rt.frame(1.0 / 60.0);
    }
    draw(&mut rt);
    assert!((rect(&rt, "slot-b")[2] - width).abs() <= 1.0, "a double click does too");
    assert_eq!(rt.accessibility_json().to_string().matches(t().common.stack.resize_columns).count(), 1);
}

#[test]
fn a_gutter_between_two_windows_of_a_column_and_escape_puts_it_back() {
    let mut rt = window(&["a", "b"]);
    let [x, y, w, _] = rect(&rt, "slot-a");
    carry(&mut rt, "b", (x + w / 2.0, y + 10.0));
    let height = rect(&rt, "slot-b")[3];
    let (x, y) = middle(rect(&rt, "gutter-row-b"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x, y + 90.0);
    draw(&mut rt);
    assert!((rect(&rt, "slot-b")[3] - height - 90.0).abs() <= 1.0);
    key(&mut rt, Key::Escape);
    rt.pointer_up(x, y + 90.0);
    draw(&mut rt);
    assert!((rect(&rt, "slot-b")[3] - height).abs() <= 1.0);
}

/// "b" left free over "a", at a known place.
fn one_free() -> Window {
    let mut rt = window(&["a", "b"]);
    rt.update(|app, tx| app.act(tx, |desk| desk.place_window("b", Rect { left: 0.25, top: 0.25, width: 0.5, height: 0.5 })));
    draw(&mut rt);
    rt
}

#[test]
fn a_free_window_is_resized_by_its_sides_and_corners() {
    let mut rt = one_free();
    let before = rect(&rt, "slot-b");
    let corner = (before[0] + before[2], before[1] + before[3]);
    drag(&mut rt, corner, (corner.0 + 40.0, corner.1 - 50.0));
    let after = rect(&rt, "slot-b");
    assert!(near(after, [before[0], before[1], before[2] + 40.0, before[3] - 50.0]), "{before:?} {after:?}");
    let left = (after[0], after[1] + after[3] / 2.0);
    drag(&mut rt, left, (left.0 + 5000.0, left.1));
    let after = rect(&rt, "slot-b");
    assert!((after[2] - 320.0).abs() <= 1.0, "no smaller than a readable window");
    let kept = free(&rt, "b");
    let top = (after[0] + after[2] / 2.0, after[1]);
    rt.pointer_move(top.0, top.1);
    rt.pointer_down(top.0, top.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(top.0, top.1 + 30.0);
    draw(&mut rt);
    key(&mut rt, Key::Escape);
    rt.pointer_up(top.0, top.1 + 30.0);
    draw(&mut rt);
    assert_eq!(free(&rt, "b"), kept, "Escape puts it back");
}

#[test]
fn a_press_on_a_free_window_is_not_for_the_one_under_it() {
    let mut rt = one_free();
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.focus("b");
            desk.set_panel("b", PanelView::Flow);
        });
    });
    draw(&mut rt);
    let at = middle(rect(&rt, "slot-b"));
    press(&mut rt, at);
    assert_eq!(rt.state.state.opened(), Some("b"));
    assert_eq!(rt.state.state.desk.ui().panel("b"), PanelView::Flow, "what it showed is still there");
    let [x, y, ..] = rect(&rt, "slot-a");
    press(&mut rt, (x + 30.0, y + 200.0));
    assert_eq!(rt.state.state.opened(), Some("a"));
}

#[test]
fn the_free_window_touched_last_is_in_front() {
    let mut rt = one_free();
    rt.update(|app, tx| app.act(tx, |desk| desk.place_window("a", Rect { left: 0.4, top: 0.4, width: 0.5, height: 0.5 })));
    draw(&mut rt);
    assert_eq!(rt.state.state.desk.ui().free.order, ["b", "a"]);
    let [x, y, ..] = rect(&rt, "slot-b");
    press(&mut rt, (x + 30.0, y + 60.0));
    assert_eq!(rt.state.state.desk.ui().free.order, ["a", "b"]);
    let both = middle(rect(&rt, "slot-b"));
    press(&mut rt, both);
    assert_eq!(rt.state.state.opened(), Some("b"), "over both, the front one is pressed");
}

#[test]
fn one_shown_alone_covers_the_others_which_come_back_as_they_were() {
    let mut rt = window(&["a", "b"]);
    let events: Vec<Value> = (1..=30).map(|seq| json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": format!("## Part {seq}\n\n- one\n- two") } })).collect();
    hears(&mut rt, &json!({ "t": "log", "sessionId": "a", "events": events }));
    draw(&mut rt);
    let before = rect(&rt, "slot-a");
    let (x, y) = middle(before);
    rt.set_wheel_glide(false);
    rt.wheel(x, y, 900.0);
    draw(&mut rt);
    assert_eq!(rt.scroll_at_bottom("feed-a"), Some(false));
    rt.update(|app, tx| app.act(tx, |desk| desk.zoom(Some("b"))));
    draw(&mut rt);
    assert!(near(rect(&rt, "slot-b"), rect(&rt, "stack")));
    assert!(rt.find("gutter-column-b").is_none());
    // the keyboard cannot go under it
    let mut reached = vec![];
    for _ in 0..12 {
        key(&mut rt, Key::Tab);
        reached.extend(rt.elements().into_iter().filter(|element| element.focused).map(|element| element.path));
    }
    assert!(reached.iter().any(|path| path.contains("slot-b")) && !reached.iter().any(|path| path.contains("slot-a")), "{reached:?}");
    assert!(rt.state.state.layout.covered());
    rt.update(|app, tx| app.act(tx, |desk| desk.zoom(None)));
    draw(&mut rt);
    assert!(near(rect(&rt, "slot-a"), before));
    assert_eq!(rt.scroll_at_bottom("feed-a"), Some(false), "scrolled where it was");
}

#[test]
fn four_sessions_and_a_mod_are_found_again_after_a_restart() {
    let folder = std::env::temp_dir().join(format!("snowkite-stack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let start = || {
        // as the app starts: what was left is read, the window is drawn, then the server speaks
        let (outbox, _) = nowhere();
        let (_, news) = unbounded();
        let mut snowkite = Snowkite::new(outbox, news, None, None::<Part>);
        snowkite.remember(&folder);
        let mut rt = app(snowkite).headless_runtime((1700.0, 900.0), ENV);
        draw(&mut rt);
        hello(&mut rt, &["a", "b", "c", "d"]);
        rt
    };
    let mut rt = start();
    let slot = mod_slot("demo");
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.arrange(vec![vec!["a".into()], vec!["b".into(), slot.clone()], vec!["c".into()]], None);
            desk.place_window("d", Rect { left: 0.1, top: 0.2, width: 0.4, height: 0.5 });
            desk.open_mod("demo");
        });
    });
    draw(&mut rt);
    let from = middle(rect(&rt, "gutter-row-b"));
    drag(&mut rt, from, (from.0, from.1 + 70.0));
    let keys = ["slot-a", "slot-b", "slot-c", "slot-d"];
    let left = keys.map(|key| rect(&rt, key));
    let mod_at = rt.state.state.layout.slots().clone();
    assert_eq!(mod_at.len(), 1, "{:?}", columns(&rt));
    drop(rt);

    let rt = start();
    assert_eq!(columns(&rt), [vec!["a"], vec!["b", "mod:demo"], vec!["c"]]);
    assert_eq!(keys.map(|key| rect(&rt, key)), left);
    assert_eq!(*rt.state.state.layout.slots(), mod_at);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn told_the_width_after_the_sessions_the_window_stays_as_it_was_left() {
    let (outbox, _) = nowhere();
    let (_, news) = unbounded();
    let mut rt = app(Snowkite::new(outbox, news, None, None::<Part>)).headless_runtime((1200., 800.), ENV);
    let hand_made = vec![vec!["a".to_owned()], vec!["b".to_owned(), "c".to_owned()]];
    rt.update(|app, tx| app.act(tx, |desk| desk.arrange(hand_made.clone(), None)));
    draw(&mut rt);
    assert_eq!(rt.state.state.desk.ui().columns, hand_made);
}

#[test]
fn a_window_made_small_then_large_closes_what_does_not_fit_and_no_more() {
    let mut rt = window(&["a", "b", "c", "d"]);
    rt.update(|app, tx| app.act(tx, |desk| desk.place_window("d", Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.8 })));
    draw(&mut rt);
    let large = rect(&rt, "slot-d");
    rt.set_viewport((1000.0, 700.0), 1.0);
    draw(&mut rt);
    assert_eq!(columns(&rt).len(), 2, "{:?}", columns(&rt));
    let (stack, small) = (rect(&rt, "stack"), rect(&rt, "slot-d"));
    assert!(small[0] + 120.0 <= stack[0] + stack[2] && small[1] >= stack[1], "within reach: {stack:?} {small:?}");
    // too narrow for two: the one in use alone, the others kept
    rt.set_viewport((900.0, 700.0), 1.0);
    draw(&mut rt);
    let shown = rt.state.state.desk.shown().to_vec();
    let front = rt.state.state.opened().expect("a session").to_owned();
    assert!(near(rect(&rt, &format!("slot-{front}")), rect(&rt, "stack")));
    assert!(rt.presented("gutter-column-c").is_none() && rt.presented("free-d").is_none());
    let next = shown.iter().find(|id| **id != front).expect("another").clone();
    rt.update(|app, tx| app.show(&next, tx));
    draw(&mut rt);
    assert!(near(rect(&rt, &format!("slot-{next}")), rect(&rt, "stack")), "the one shown next takes its place");

    rt.set_viewport((1700.0, 900.0), 1.0);
    draw(&mut rt);
    assert_eq!(rt.state.state.desk.shown().len(), shown.len());
    assert!(near(rect(&rt, "slot-d"), large), "a free window finds its size again");
}

#[test]
fn a_mod_docked_is_carried_and_its_page_stays_loaded() {
    let mut rt = window(&["a", "b"]);
    let slot = mod_slot("demo");
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.open_mod("demo");
            desk.arrange(vec![vec!["b".into()], vec!["a".into()], vec![slot.clone()]], None);
        });
    });
    draw(&mut rt);
    let page = rt.native_views()[0].view_id;
    let stack = rect(&rt, "stack");
    let at = rt.state.state.layout.slots()["demo"];
    assert!(at.left > f64::from(stack[0]) && (at.height - f64::from(stack[3])).abs() < 1.0, "in the window: {at:?}");

    // carried by its own title bar, which the mods' windows draw: the same handler
    let step = |rt: &mut Window, phase, x: f64, y: f64| {
        let id = mod_slot("demo");
        rt.update(|app, tx| super::held(app, &id, phase, (x, y), tx));
        draw(rt);
    };
    let from = (at.left + 50.0, at.top + 20.0);
    step(&mut rt, super::Hold::Taken, from.0, from.1);
    let to = (f64::from(stack[0]) + 10.0, 400.0);
    step(&mut rt, super::Hold::Moved, to.0, to.1);
    let (id, carried) = rt.state.state.layout.carried().expect("it follows the pointer");
    assert!(id == "demo" && (carried.left - (to.0 - 50.0)).abs() < 1.0 && (carried.width - at.width).abs() < 1.0);
    assert!(rt.presented("zone").is_some(), "the place it would take");
    assert_eq!(rt.native_views()[0].view_id, page);
    step(&mut rt, super::Hold::LetGo, to.0, to.1);
    assert_eq!(columns(&rt), [vec![slot.as_str()], vec!["b"], vec!["a"]]);
    assert_eq!(rt.state.state.layout.carried(), None);

    // to the void: it floats at its size, where its window reads it
    let at = rt.state.state.layout.slots()["demo"];
    step(&mut rt, super::Hold::Taken, at.left + 50.0, at.top + 20.0);
    let to = (f64::from(stack[0]) + 600.0, 400.0);
    step(&mut rt, super::Hold::Moved, to.0, to.1);
    step(&mut rt, super::Hold::LetGo, to.0, to.1);
    assert_eq!(columns(&rt), [["b"], ["a"]]);
    let kept = rt.state.state.desk.kept("mod-placement:demo").expect("its place");
    assert!((kept["left"].as_f64().unwrap() - (to.0 - 50.0)).abs() <= 9.0, "{kept}");
    assert_eq!(kept["size"]["height"].as_f64().unwrap(), at.height - MOD_HEAD);
    assert_eq!((rt.state.state.layout.placed(), rt.state.state.layout.slots().len()), (1, 0));
    assert_eq!(rt.native_views()[0].view_id, page, "never loaded again");
}

#[test]
fn a_new_session_starts_beside_the_others_or_over_them_when_full() {
    let mut rt = window(&["a", "b"]);
    rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(Default::default()))));
    draw(&mut rt);
    let (launcher, b) = (rect(&rt, "slot-launcher"), rect(&rt, "slot-b"));
    assert!(launcher[0] + launcher[2] < b[0], "first, as the session it starts will be");
    rt.update(|app, tx| app.act(tx, |desk| desk.close_launcher()));
    draw(&mut rt);
    assert!(rt.presented("slot-launcher").is_none());

    let mut rt = window(&["a", "b", "c", "d", "e", "f"]);
    rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(Default::default()))));
    draw(&mut rt);
    assert!(near(rect(&rt, "slot-launcher"), rect(&rt, "stack")));
}

#[test]
fn what_is_small_says_so() {
    let mut rt = window(&["a"]);
    assert!(!super::compact(&rt.state, "a"));
    rt.update(|app, tx| app.show_beside("b", tx));
    hello(&mut rt, &["a", "b"]);
    rt.update(|app, tx| app.show_beside("b", tx));
    draw(&mut rt);
    assert!(super::compact(&rt.state, "a"));
    rt.update(|app, tx| app.act(tx, |desk| desk.zoom(Some("a"))));
    assert!(!super::compact(&rt.state, "a"));
}

#[test]
fn made_larger_the_window_carried_and_the_gutter_stay_under_the_pointer() {
    let mut rt = window(&["a", "b"]);
    rt.update(|app, _| app.look.zoom_by(2));
    draw(&mut rt);
    let scale = rt.state.look.zoom();
    assert!(scale > 1.1);
    let [x, y, w, h] = rect(&rt, "slot-a");
    let to = (x + w / 2.0, y + h / 2.0 + 60.0);
    take(&mut rt, "b", to);
    let held = middle(rect(&rt, "slot-b"));
    let_go(&mut rt, to);
    assert!((held.0 - to.0).abs() < 10.0 * scale && (held.1 - to.1).abs() < 10.0 * scale, "{held:?} {to:?}");
    rt.update(|app, tx| app.act(tx, |desk| desk.tidy_windows()));
    draw(&mut rt);
    let (x, y) = middle(rect(&rt, "gutter-column-b"));
    drag(&mut rt, (x, y), (x + 40.0, y));
    let moved = middle(rect(&rt, "gutter-column-b")).0 - x;
    assert!((moved - 40.0).abs() <= 2.0, "{moved}");
}

/// "b" left free over "a", also free: both fields, the corner of "a" and a gutter are under blank parts of "b".
fn two_free() -> Window {
    let mut rt = window(&["a", "b", "c", "d"]);
    let mut place = |id: &'static str, rect| rt.update(|app, tx| app.act(tx, |desk| desk.place_window(id, rect)));
    place("a", Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.7 });
    place("b", Rect { left: 0.2, top: 0.2, width: 0.5, height: 0.7 });
    draw(&mut rt);
    rt
}

#[test]
fn nothing_goes_through_a_free_window_to_what_it_covers() {
    let mut rt = two_free();
    let (a, b) = (rect(&rt, "slot-a"), rect(&rt, "slot-b"));
    let inside = |x: f32, y: f32| x > b[0] && x < b[0] + b[2] && y > b[1] && y < b[1] + b[3];

    // a click over the field of the window under it, then typing
    let field = rect(&rt, "s-a/composer/scroll/message");
    let y = middle(field).1;
    let xs: Vec<f32> = (4..b[2] as usize).step_by(4).map(|at| b[0] + at as f32).filter(|x| *x > field[0] && *x < field[0] + field[2]).collect();
    for x in [xs[0], xs[xs.len() / 2], xs[xs.len() - 1]] {
        assert!(inside(x, y));
        press(&mut rt, (x, y));
        key(&mut rt, Key::Text("x".into()));
    }
    assert_eq!((rt.state.message_box.text("a"), rt.state.state.opened()), ("", Some("b")));

    // the hidden corner, and the gutter of the grid
    let corner = (a[0] + a[2], a[1] + a[3]);
    assert!(inside(corner.0, corner.1));
    drag(&mut rt, corner, (corner.0 + 50.0, corner.1 + 30.0));
    let gutter = rect(&rt, "gutter-column-d");
    let at = (middle(gutter).0, b[1] + b[3] / 2.0);
    assert!(inside(at.0, at.1));
    let docked = rect(&rt, "slot-d");
    for step in 0..12 {
        let from = (at.0, b[1] + 20.0 + step as f32 * 50.0);
        drag(&mut rt, from, (from.0 + 40.0, from.1));
    }
    assert!(near(rect(&rt, "slot-a"), a) && near(rect(&rt, "slot-b"), b) && near(rect(&rt, "slot-d"), docked));
}

#[test]
fn the_wheel_over_a_free_window_leaves_the_one_under_it_where_it_was() {
    let mut rt = one_free();
    let events: Vec<Value> = (1..=40).map(|seq| json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": format!("## Part {seq}\n\n- one\n- two") } })).collect();
    hears(&mut rt, &json!({ "t": "log", "sessionId": "a", "events": events }));
    draw(&mut rt);
    rt.set_wheel_glide(false);
    let [x, y, _, h] = rect(&rt, "slot-b");
    // over its thread, which has nothing to scroll, and over its padding
    for at in [(x + 100.0, y + h / 2.0), (x + 4.0, y + h - 30.0), (x + 4.0, y + h / 2.0)] {
        rt.wheel(at.0, at.1, 900.0);
        draw(&mut rt);
        assert_eq!(rt.scroll_at_bottom("feed-a"), Some(true), "{at:?}");
    }
}

#[test]
fn what_is_dragged_back_where_it_was_taken_is_as_it_was() {
    let there_and_back = |rt: &mut Window, (x, y): (f32, f32)| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        for to in [90.0, 0.0] {
            rt.pointer_move(x + to, y);
            draw(rt);
        }
        rt.pointer_up(x, y);
        draw(rt);
    };
    let mut rt = window(&["a", "b"]);
    let before = rect(&rt, "slot-b");
    let at = middle(rect(&rt, "gutter-column-b"));
    there_and_back(&mut rt, at);
    assert!(near(rect(&rt, "slot-b"), before));

    let mut rt = one_free();
    let kept = free(&rt, "b");
    let [x, y, w, h] = rect(&rt, "slot-b");
    there_and_back(&mut rt, (x + w, y + h / 2.0));
    assert_eq!(free(&rt, "b"), kept);
}
