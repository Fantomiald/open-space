//! The whole editor, headless: the hand and the keys on it, and what the server is sent and says.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent};
use rune_kit::headless::node_graph::{PortEndpoint, node_el_key};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;

use super::*;
use crate::testing::inks;

const SIZE: (f32, f32) = (1200.0, 900.0);
const T: &str = "team00000001";
const RUN: &str = "run000000001";

thread_local! {
    /// what the window shows: an editor, a run, or nothing
    static SHOWN: RefCell<String> = const { RefCell::new(String::new()) };
}

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let shown = SHOWN.with_borrow(Clone::clone);
    match shown.as_str() {
        "" => el(),
        RUN => run(app, RUN, cx),
        "run-wide" => run_in(app, RUN, Run { upright: false, open: Rc::new(|_, _, _| {}), go: None }, cx),
        "prompt" => {
            editor_in(app, T, Around { prompt: Some(page_field(app)), side: Some(el().role("status").label("What its page shows").size(10.0, 10.0)), ..Around::default() }, cx)
        }
        team => editor(app, team, cx),
    }
}

/// A text field of the page over the canvas. Its text is kept with that of the search, not on screen here.
fn page_field(app: &Snowkite) -> El {
    let typed = app.graph.boards.get(T).and_then(|board| board.ui.texts.get(&fields::Text::Search)).map(|typing| typing.edit.clone());
    fn kept(app: &mut Snowkite) -> &mut rune::TextEdit {
        &mut app.graph.board(T).ui.texts.entry(fields::Text::Search).or_default().edit
    }
    crate::kit::Field::new("prompt", "Prompt", &typed.unwrap_or_default()).on_edit(kept).build(&app.look.theme)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
    shown: String,
}

fn member(id: &str, after: &[&str]) -> Value {
    json!({ "id": id, "name": format!("Agent {id}"), "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": after })
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

fn team(members: &[Value]) -> Value {
    json!({ "id": T, "createdAt": 1, "name": "Release", "note": "", "cwd": "/work", "permissionMode": "auto", "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": members })
}

fn teams(members: &[Value], runs: &[Value]) -> Value {
    json!({ "t": "teams", "state": { "teams": [team(members)], "runs": runs } })
}

fn three() -> Vec<Value> {
    vec![member("a", &[]), member("b", &["a"]), member("c", &[])]
}

impl Desk {
    fn new(shown: &str, news: &[Value]) -> Self {
        Self::sized(shown, news, SIZE)
    }

    fn sized(shown: &str, news: &[Value], size: (f32, f32)) -> Self {
        snowkite_core::words::follow(Some("en"));
        SHOWN.set(shown.to_owned());
        let (outbox, up, sent) = Outbox::kept();
        let (_, news_in) = unbounded();
        let mut spec = rune::AppSpec::<Snowkite>::without_init("Snowkite", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        let rt = spec.with_state(Snowkite::new(outbox, news_in, None, None)).headless_runtime(size, Env::new(true, 1.0));
        let mut desk = Self { rt, sent, up, shown: shown.to_owned() };
        desk.rt.window_focus(true);
        desk.hears(json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "language": "en", "permissionMode": "auto" } }));
        for one in news {
            desk.hears(one.clone());
        }
        desk.frames();
        desk
    }

    fn of(members: &[Value]) -> Self {
        Self::new(T, &[teams(members, &[])])
    }

    fn hears(&mut self, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.frames();
    }

    /// Another place is shown.
    fn shows(&mut self, shown: &str) {
        shown.clone_into(&mut self.shown);
        SHOWN.set(shown.to_owned());
        self.rt.update(|_, _| {});
        self.frames();
    }

    fn step(&mut self, seconds: f64) {
        self.rt.update(|_, _| {});
        self.rt.frame(seconds);
    }

    fn frames(&mut self) {
        for _ in 0..4 {
            self.step(1.0 / 60.0);
        }
    }

    /// Time enough for what was changed to be sent.
    fn rests(&mut self) {
        for _ in 0..8 {
            self.step(0.1);
        }
    }

    fn board(&self) -> &Board {
        &self.rt.state.graph.boards[if self.shown == "run-wide" {
            RUN
        } else if self.shown == "prompt" {
            T
        } else {
            &self.shown
        }]
    }

    fn draft(&self) -> &TeamInput {
        &self.board().draft.as_ref().expect("a draft").input
    }

    fn own(&self, id: &str) -> &snowkite_core::protocol::TeamMember {
        self.draft().members.iter().find(|member| member.id == id).unwrap_or_else(|| panic!("no step {id}"))
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("no {key}: {}", self.tree())).0
    }

    fn there(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn middle(&self, key: &str) -> [f32; 2] {
        let [x, y, w, h] = self.rect(key);
        [x + w / 2.0, y + h / 2.0]
    }

    fn node(&self, id: &str) -> String {
        node_el_key(&self.board().key(), &id.into())
    }

    fn card(&self, id: &str) -> [f32; 2] {
        self.middle(&self.node(id))
    }

    fn handle(&self, out: &str, id: &str) -> [f32; 2] {
        self.middle(&format!("pull:{out}:{id}"))
    }

    fn spot(&self, id: &str) -> [f32; 2] {
        self.board().canvas.node(&id.into()).unwrap_or_else(|| panic!("no card {id}")).position
    }

    /// The middle of a link.
    fn link(&self, id: &str) -> [f32; 2] {
        let canvas = &self.board().canvas;
        let [x, y] = canvas.world_to_screen(canvas.resolve_edge_midpoint(canvas.edge(&id.into()).expect(id)).expect("drawn"));
        let [left, top, ..] = self.board().rect.expect("a pane");
        [left + x, top + y]
    }

    fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        self.rt.pointer_down(from[0], from[1]);
        self.frames();
        self.rt.pointer_move((from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0);
        self.frames();
        self.rt.pointer_move(to[0], to[1]);
        self.frames();
        self.rt.pointer_up(to[0], to[1]);
        self.frames();
    }

    fn tap(&mut self, [x, y]: [f32; 2]) {
        self.rt.pointer_move(x, y);
        self.frames();
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frames();
        self.frames();
    }

    fn click(&mut self, key: &str) {
        self.tap(self.middle(key));
    }

    /// One of the panel's, by the end of its key.
    fn press(&mut self, name: &str) {
        self.click(&format!("panel-{}-{name}", self.shown));
    }

    /// The same, from the keyboard first: it brings what is further down into sight.
    fn reaches(&mut self, name: &str) {
        self.tab_to(&format!("-{name}"));
        self.press(name);
    }

    fn pick(&mut self, name: &str, option: &str) {
        self.press(&format!("{name}-trigger"));
        self.press(&format!("{name}-option-{option}"));
    }

    fn mods(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frames();
    }

    fn key(&mut self, key: Key) {
        self.mods(key, Mods::default());
    }

    fn cmd(&mut self, letter: &str, shift: bool) {
        self.mods(Key::Text(letter.into()), Mods { cmd: true, shift, ..Mods::default() });
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.mods(Key::Text(letter.to_string()), Mods::default());
        }
    }

    fn focused(&self) -> String {
        self.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key).unwrap_or_default()
    }

    /// Tab until what has the keyboard ends so.
    fn tab_to(&mut self, end: &str) {
        for _ in 0..200 {
            if self.focused().ends_with(end) {
                return;
            }
            self.key(Key::Tab);
        }
        panic!("the keys do not reach {end}: {}", self.tree());
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn says(&self, words: &str) -> bool {
        self.tree().contains(words)
    }

    fn saved(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a message"));
        all.filter(|message| message["t"] == "saveTeam").collect()
    }

    fn zoom(&mut self, scale: f32) {
        self.rt.update(|app, tx| {
            let board = app.graph.boards.get_mut(T).unwrap();
            board.canvas.camera_mut().zoom_at(scale, [450.0, 400.0], tx);
            board.canvas.sync_live_shapes();
        });
        self.frames();
    }
}

/// What the page's own functions make of the same steps (`addAfter`, `insertBetween`, `withWait`, `linkKo` of
/// `src/state/teams.ts`, then `parseTeamInput`), run by Node.
fn made_by_the_page() -> Value {
    let step = |id: &str, name: &str, more: Value| with(json!({ "id": id, "name": name, "job": "", "command": "", "prompt": "", "model": "", "effort": "" }), more);
    json!({ "name": "Ship", "note": "", "cwd": "/work", "permissionMode": "auto", "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": [
        step("m1", "Agent 1", json!({ "after": [], "afterKo": ["m3"], "finish": "verdict" })),
        step("m2", "Agent 2", json!({ "after": ["m4"], "finish": "verdict" })),
        step("m3", "Script", json!({ "after": ["m2"], "script": { "command": "npm test", "minutes": 10, "keys": [] } })),
        step("m4", "Agent 4", json!({ "after": ["m1"], "wait": { "kind": "you" }, "finish": "verdict" })),
    ], "spawned": "close", "account": "" })
}

fn create_it(desk: &mut Desk) -> Value {
    // its name is its page's to ask
    let named = TeamInput { name: "Ship".into(), ..desk.draft().clone() };
    desk.rt.update(|app, tx| change(app, NEW, named, Some("name"), tx));
    desk.rt.update(|app, tx| assert!(create(app, tx), "{:?}", problem(app, NEW)));
    let sent = desk.saved().pop().expect("sent");
    assert_eq!(sent.get("id"), None, "a new one");
    sent["team"].clone()
}

#[test]
fn four_steps_made_by_the_mouse_are_saved_as_the_page_saves_them() {
    let mut desk = Desk::new(NEW, &[]);
    desk.click("first-step");
    desk.press("one-off");
    assert!(desk.says("Agent 1"));
    desk.click("grow:m1");
    desk.press("one-off");
    desk.click("grow:m2");
    desk.press("script");
    desk.click(&panel::field_key(NEW, "script"));
    desk.types("npm test");
    // on the link between the first two
    let [x, y] = desk.link("m1>m2");
    desk.rt.pointer_move(x, y);
    desk.frames();
    desk.click("insert:m1>m2");
    desk.press("one-off");
    desk.pick("wait", "you");
    // the script's KO goes back to the first
    let (from, to) = (desk.handle("ko", "m3"), desk.card("m1"));
    desk.drag(from, to);
    let lead = desk.card(LEAD);
    desk.tap(lead);
    desk.click(&panel::field_key(NEW, "name"));
    desk.types("Lena");
    assert_eq!(create_it(&mut desk), made_by_the_page());
}

#[test]
fn the_same_four_steps_are_made_by_the_keys_alone() {
    let mut desk = Desk::new(NEW, &[]);
    desk.tab_to(&format!(":node:{ADD}"));
    desk.key(Key::Enter);
    assert!(desk.focused().ends_with("-search"), "the keyboard is where one looks for an agent: {}", desk.focused());
    desk.tab_to("-one-off");
    desk.key(Key::Enter);
    desk.tab_to("grow:m1");
    desk.key(Key::Enter);
    desk.tab_to("-one-off");
    desk.key(Key::Enter);
    desk.tab_to("grow:m2");
    desk.key(Key::Enter);
    desk.tab_to(&format!("panel-{NEW}-script"));
    desk.key(Key::Enter);
    desk.tab_to(&panel::field_key(NEW, "script"));
    desk.types("npm test");
    desk.key(Key::Escape);
    // on a link: its menu
    desk.tab_to(":edge-label:m1>m2");
    desk.mods(Key::Function(10), Mods { shift: true, ..Mods::default() });
    assert!(desk.says("Insert here"), "{}", desk.tree());
    desk.key(Key::Enter);
    desk.tab_to("-one-off");
    desk.key(Key::Enter);
    desk.tab_to("-wait-trigger");
    desk.key(Key::Enter);
    desk.key(Key::Down);
    desk.key(Key::Enter);
    // from the script's KO dot to the input of the first
    desk.tab_to(":port:m3:ko");
    desk.key(Key::Enter);
    desk.tab_to(":port:m1:in");
    desk.key(Key::Enter);
    desk.tab_to(&format!(":node:{LEAD}"));
    desk.key(Key::Enter);
    desk.tab_to(&panel::field_key(NEW, "name"));
    desk.types("Lena");
    assert_eq!(create_it(&mut desk), made_by_the_page());
}

#[test]
fn a_move_a_link_and_a_removal_are_undone_and_done_again() {
    let mut desk = Desk::of(&three());
    let start = desk.draft().clone();
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1] + 60.0]);
    let moved = desk.draft().clone();
    let (from, to) = (desk.handle("ok", "c"), desk.card("b"));
    desk.drag(from, to);
    let linked = desk.draft().clone();
    let at = desk.card("a");
    desk.tap(at);
    desk.key(Key::Delete);
    let removed = desk.draft().clone();
    assert_eq!((removed.members.len(), &linked.members[1].after), (2, &vec!["a".to_owned(), "c".to_owned()]));
    for (letter, shift, expected) in [("z", false, &linked), ("z", false, &moved), ("z", false, &start), ("z", true, &moved), ("y", false, &linked), ("Z", true, &removed)] {
        desk.cmd(letter, shift);
        assert_eq!(desk.draft(), expected, "{letter} {shift}");
        assert_eq!(desk.board().canvas.nodes().len(), expected.members.len() + 2, "drawn too");
    }
    desk.click(&format!("undo-{T}"));
    assert_eq!(desk.draft(), &linked);
    desk.click(&format!("redo-{T}"));
    assert_eq!(desk.draft(), &removed);
}

#[test]
fn a_loop_is_refused_with_the_pages_words_by_the_hand_and_by_the_keys() {
    let mut desk = Desk::of(&three());
    let (from, to) = (desk.handle("ok", "b"), desk.card("a"));
    desk.drag(from, to);
    assert!(desk.own("a").after.is_empty());
    assert!(desk.says("They would wait for each other"), "{}", desk.tree());
    let (from, to) = (desk.handle("ok", "c"), desk.card(LEAD));
    desk.drag(from, to);
    assert!(desk.says("Only a step can take this link"));
    for _ in 0..60 {
        desk.step(0.1);
    }
    assert!(!desk.says("Only a step can take this link"), "said for a few seconds");
    desk.tab_to(":port:b:ok");
    desk.key(Key::Enter);
    desk.tab_to(":port:a:in");
    desk.key(Key::Enter);
    assert!(desk.own("a").after.is_empty());
    assert!(desk.says("They would wait for each other"));
    assert!(!desk.board().canvas.edges().iter().any(|edge| edge.id.as_str().contains("b>a")), "nor drawn");
}

#[test]
fn what_is_changed_is_saved_a_moment_later_and_at_once_when_the_editor_closes() {
    let mut desk = Desk::of(&three());
    let at = desk.card("a");
    desk.tap(at);
    desk.click(&panel::field_key(T, "job"));
    desk.types("Plan");
    assert!(desk.saved().is_empty(), "not a message for each letter");
    desk.rests();
    let [sent] = &desk.saved()[..] else { panic!("one save") };
    assert_eq!((&sent["id"], &sent["team"]["members"][0]["job"]), (&json!(T), &json!("Plan")));
    desk.types("s");
    desk.shows("");
    let [sent] = &desk.saved()[..] else { panic!("saved as it closes") };
    assert_eq!(sent["team"]["members"][0]["job"], "Plans");
    // opened again before the server has answered: still what was typed
    desk.shows(T);
    assert_eq!(desk.own("a").job, "Plans");
    assert!(!desk.board().draft.as_ref().unwrap().undo.can_undo(), "a new editor");
}

#[test]
fn without_the_server_nothing_is_lost_and_it_is_said() {
    let mut desk = Desk::of(&three());
    desk.up.store(false, Ordering::SeqCst);
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1]]);
    desk.rests();
    assert_eq!(saving(&desk.rt.state, T), Some((&Status::Blocked("Not connected to the server.".into()), false)));
    // closed, then the server is back: it goes by itself
    desk.shows("");
    assert!(desk.saved().is_empty());
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "language": "en" } }));
    desk.rests();
    assert!(desk.saved().is_empty(), "not before the pipelines of now are known");
    desk.hears(teams(&three(), &[]));
    desk.rests();
    let sent = desk.saved();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0]["team"]["members"][2]["uprightSpot"].is_object());
}

#[test]
fn a_draft_that_cannot_be_saved_says_why_and_is_kept() {
    let mut desk = Desk::of(&three());
    let at = desk.card("a");
    desk.tap(at);
    desk.click(&panel::field_key(T, "name"));
    desk.cmd("a", false);
    desk.key(Key::Backspace);
    desk.rests();
    assert!(desk.saved().is_empty());
    assert_eq!(saving(&desk.rt.state, T).unwrap().0, &Status::Blocked("Each agent has a name, different from the others.".into()));
    desk.shows("");
    desk.shows(T);
    assert_eq!(desk.own("a").name, "", "still there to be mended");
}

#[test]
fn another_windows_save_is_told_and_undo_gives_mine_back() {
    let mut desk = Desk::of(&three());
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1]]);
    let mine = desk.draft().clone();
    let mut theirs = three();
    theirs.push(member("d", &["b"]));
    desk.hears(teams(&theirs, &[]));
    assert_eq!(desk.draft().members.len(), 4, "the one saved is shown");
    let toasts = &desk.rt.state.state.desk.ui().toasts;
    assert!(toasts.iter().any(|toast| toast.text.starts_with("Release: ")), "what was not saved is said: {toasts:?}");
    desk.rests();
    assert!(desk.saved().is_empty(), "nothing goes over the other's save by itself");
    desk.cmd("z", false);
    assert_eq!(desk.draft(), &mine);
    desk.rests();
    assert_eq!(desk.saved().len(), 1, "taken back by hand, it is saved");
}

#[test]
fn my_own_save_coming_back_changes_nothing() {
    let mut desk = Desk::of(&three());
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1]]);
    desk.rests();
    let sent = desk.saved().remove(0);
    // changed again before the answer
    let from = desk.card("a");
    desk.drag(from, [from[0] - 100.0, from[1]]);
    let mine = desk.draft().clone();
    // the server says the default account back as none
    let mut kept = with(sent["team"].clone(), json!({ "id": T, "createdAt": 1 }));
    kept.as_object_mut().expect("a pipeline").remove("account");
    desk.hears(json!({ "t": "teams", "state": { "teams": [kept], "runs": [] } }));
    assert_eq!(desk.draft(), &mine);
    assert!(desk.rt.state.state.desk.ui().toasts.is_empty());
}

#[test]
fn a_pipeline_removed_elsewhere_with_changes_here_is_named() {
    let mut desk = Desk::of(&three());
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1]]);
    desk.hears(json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    assert!(desk.rt.state.state.desk.ui().toasts.iter().any(|toast| toast.text.starts_with("Release: ")));
    desk.rests();
    assert!(desk.saved().is_empty());
}

#[test]
fn a_drag_moves_one_card_by_the_pointers_distance_at_any_zoom() {
    for scale in [0.5, 1.0, 1.5] {
        let mut desk = Desk::of(&three());
        desk.zoom(scale);
        let (from, a, b) = (desk.card("c"), desk.spot("c"), desk.spot("a"));
        desk.drag(from, [from[0] - 90.0, from[1] + 60.0]);
        let moved = desk.spot("c");
        assert!((moved[0] - a[0] + 90.0 / scale).abs() <= 10.0 && (moved[1] - a[1] - 60.0 / scale).abs() <= 10.0, "{scale}: {a:?} {moved:?}");
        assert_eq!((moved[0] % 20.0, moved[1] % 20.0), (0.0, 0.0));
        assert_eq!(desk.spot("a"), b, "the others stay");
        let kept = desk.own("c").upright_spot.clone().expect("kept");
        assert_eq!([kept.x as f32, kept.y as f32], moved);
        assert_eq!(desk.board().ui.open, None, "a drag opens nothing");
    }
}

#[test]
fn a_wheel_in_the_middle_of_a_drag_leaves_the_card_under_the_pointer() {
    let mut desk = Desk::of(&three());
    let from = desk.card("c");
    desk.rt.pointer_down(from[0], from[1]);
    desk.frames();
    desk.rt.pointer_move(from[0] - 40.0, from[1]);
    desk.frames();
    desk.rt.wheel_event(WheelEvent::new(0.0, 60.0).at(from[0] - 40.0, from[1]));
    desk.frames();
    let now = desk.card("c");
    let grid = 10.0 * desk.board().canvas.scale() + 1.0;
    assert!((now[0] - from[0] + 40.0).abs() <= grid && (now[1] - from[1]).abs() <= grid, "{from:?} {now:?}");
    desk.rt.pointer_up(from[0] - 40.0, from[1]);
    desk.frames();
    assert!(desk.own("c").upright_spot.is_some());
}

/// One on a corner made the card look square.
#[test]
fn the_dots_of_the_ground_keep_away_from_the_cards_and_follow_the_camera() {
    let mut desk = Desk::of(&three());
    let clear = |desk: &Desk| {
        let (board, zoom) = (desk.board(), desk.board().canvas.scale());
        let dots = board.dots();
        for node in board.canvas.nodes() {
            let [x, y] = board.canvas.world_to_screen(node.position);
            let near =
                |[left, top]: &[f32; 2]| *left > x - 6.0 * zoom && *left < x + (node.size[0] + 6.0) * zoom && *top > y - 6.0 * zoom && *top < y + (node.size[1] + 6.0) * zoom;
            assert!(!dots.iter().any(near), "{}", node.id.as_str());
        }
        dots
    };
    let before = clear(&desk);
    assert!(before.len() > 100);
    let (at, drawn) = (desk.card("c"), desk.board().ground_dots.get());
    desk.rt.set_wheel_glide(false);
    desk.rt.wheel_event(WheelEvent::new(0.0, 7.0).at(at[0], at[1]));
    desk.rt.frame(1.0 / 60.0);
    assert!(desk.board().ground_dots.get() != drawn, "drawn again in the next frame");
    assert_ne!(clear(&desk), before);
}

#[test]
fn the_ground_keeps_its_dots_beside_a_wait() {
    let desk = Desk::of(&[member("a", &[]), member("b", &[]), with(member("c", &["a", "b"]), json!({ "wait": { "kind": "you" } }))]);
    let board = desk.board();
    let node = board.canvas.node(&"c".into()).expect("a card");
    let ([left, top], zoom) = (board.canvas.world_to_screen(node.position), board.canvas.scale());
    let beside = |[x, y]: &[f32; 2]| *x > left && *x < left + node.size[0] * zoom && *y > top && *y < top + 28.0 * zoom;
    assert!(board.dots().iter().any(beside));
}

#[test]
fn a_drag_given_up_with_escape_puts_the_card_back() {
    let mut desk = Desk::of(&three());
    let (from, before) = (desk.card("c"), desk.spot("c"));
    desk.rt.pointer_down(from[0], from[1]);
    desk.rt.pointer_move(from[0] + 90.0, from[1]);
    desk.frames();
    assert_ne!(desk.spot("c"), before);
    desk.key(Key::Escape);
    desk.rt.pointer_up(from[0] + 90.0, from[1]);
    desk.frames();
    assert_eq!((desk.spot("c"), desk.own("c").upright_spot.clone()), (before, None));
}

#[test]
fn a_link_pulled_from_a_handle_to_anywhere_on_a_card_is_kept() {
    for dot in [false, true] {
        let mut desk = Desk::of(&three());
        let from = desk.handle("ok", "c");
        let [x, y, w, h] = desk.rect(&desk.node("b"));
        desk.drag(from, if dot { [x + w / 2.0, y - 6.0] } else { [x + w - 12.0, y + h - 14.0] });
        assert_eq!(desk.own("b").after, ["a", "c"], "dot {dot}");
        assert!(desk.says("between Agent c and Agent b"), "{}", desk.tree());
        assert_eq!(desk.own("c").upright_spot, None, "pulling a dot moves no card");
    }
}

#[test]
fn a_link_let_go_in_the_void_makes_the_step_it_goes_to() {
    let mut desk = Desk::of(&three());
    let from = desk.handle("ok", "b");
    desk.drag(from, [from[0] - 60.0, from[1] + 120.0]);
    let made = desk.draft().members.last().unwrap().clone();
    assert_eq!((made.name.as_str(), &made.after[..], made.spot.is_some()), ("Agent 4", &["b".to_owned()][..], true));
    assert_eq!(desk.board().ui.open.as_deref(), Some(made.id.as_str()), "to be told what it does");
    // given up with Escape: nothing
    let before = desk.draft().clone();
    let from = desk.handle("ko", "c");
    desk.rt.pointer_down(from[0], from[1]);
    desk.rt.pointer_move(from[0] + 60.0, from[1] + 90.0);
    desk.frames();
    desk.key(Key::Escape);
    desk.rt.pointer_up(from[0] + 60.0, from[1] + 90.0);
    desk.frames();
    assert_eq!(desk.draft(), &before);
}

#[test]
fn a_pan_or_a_zoom_in_the_middle_of_a_pull_leaves_the_drop_under_the_pointer() {
    for zoom in [false, true] {
        let mut desk = Desk::of(&three());
        let from = desk.handle("ok", "b");
        desk.rt.pointer_down(from[0], from[1]);
        desk.frames();
        desk.rt.pointer_move(from[0] + 20.0, from[1] + 20.0);
        desk.frames();
        if zoom {
            desk.rt.magnify_event(MagnifyEvent::new(-0.3).at(300.0, 300.0));
        } else {
            desk.rt.wheel_event(WheelEvent::new(-60.0, 0.0).at(from[0] + 20.0, from[1] + 20.0));
        }
        desk.frames();
        let to = desk.card("c");
        desk.rt.pointer_move(to[0], to[1]);
        desk.frames();
        desk.rt.pointer_up(to[0], to[1]);
        desk.frames();
        assert_eq!(desk.own("c").after, ["b"], "zoom {zoom}");
    }
}

#[test]
fn a_click_on_the_ko_dot_asks_what_a_ko_does() {
    let mut desk = Desk::of(&three());
    let at = desk.handle("ko", "b");
    desk.tap(at);
    assert_eq!(desk.board().ui.open.as_deref(), Some("b"));
    assert!(desk.focused().ends_with("-ko-halt"), "{}", desk.focused());
    desk.press("ko-lead");
    assert_eq!(desk.own("b").on_ko.as_ref().map(|policy| policy.as_str().to_owned()).as_deref(), Some("lead"));
    assert!(desk.says("If KO, the lead decides"));
    // sent back: to whom is asked, and one step back undoes the whole choice
    desk.press("ko-back");
    desk.pick("ko-to-0", "a");
    assert_eq!((desk.own("a").after_ko.clone(), desk.own("b").on_ko.clone()), (Some(vec!["b".to_owned()]), None));
    assert!(desk.says("If KO, back to Agent a"));
    // given to another in its own row
    desk.pick("ko-to-0", "c");
    assert_eq!((desk.own("a").after_ko.clone(), desk.own("c").after_ko.clone()), (None, Some(vec!["b".to_owned()])));
    desk.press("ko-continue");
    assert_eq!(desk.own("c").after_ko, None);
    desk.cmd("z", false);
    assert_eq!(desk.own("c").after_ko, Some(vec!["b".to_owned()]));
}

#[test]
fn a_step_is_set_in_its_panel() {
    let agents = json!({ "t": "agents", "agents": [{ "id": "lib1", "name": "Otto", "role": "Reviewer", "prompt": "", "model": "sonnet", "effort": "", "skills": ["review"], "preset": true }] });
    let mut desk = Desk::new(T, &[agents, teams(&three(), &[])]);
    let at = desk.card("b");
    desk.tap(at);
    desk.pick("agent", "lib1");
    assert_eq!((desk.own("b").agent.as_deref(), desk.own("b").name.as_str()), (Some("lib1"), "Otto"));
    assert!(desk.says("Like Otto: /review") || desk.there("panel-team00000001-ko"), "{}", desk.tree());
    desk.press("finish-verdict");
    desk.click(&panel::field_key(T, "limit"));
    desk.types("30");
    desk.pick("limit-then", "halt");
    desk.press("tabs-run");
    desk.press("model-opus");
    desk.press("effort-high");
    desk.press("mode-plan");
    desk.press("fast");
    desk.press("more");
    desk.click(&panel::field_key(T, "role"));
    desk.types("qa ");
    desk.click(&panel::field_key(T, "rules"));
    desk.types("Edit");
    desk.key(Key::Enter);
    desk.types("Write");
    let saved = json!(desk.own("b"));
    assert_eq!(
        saved,
        with(
            member("b", &["a"]),
            json!({ "name": "Otto", "agent": "lib1", "finish": "verdict", "limit": { "minutes": 30, "action": "halt" }, "model": "opus", "effort": "high", "permissionMode": "plan", "fastMode": true, "role": "qa", "allowedTools": ["Edit", "Write"] })
        )
    );
    desk.press("tabs-step");
    let cross = "after-a";
    desk.press(cross);
    assert!(desk.own("b").after.is_empty());
}

/// Both names typed, then both rubbed out.
fn tools_typed(desk: &mut Desk, expect: impl Fn(&Desk) -> Vec<String>) {
    desk.click(&panel::field_key(T, "tools"));
    desk.types("Workflow");
    desk.key(Key::Enter);
    desk.types("CronCreate");
    assert_eq!(expect(desk), ["Workflow", "CronCreate"]);
    desk.cmd("a", false);
    desk.key(Key::Backspace);
    assert!(expect(desk).is_empty());
}

#[test]
fn an_agent_is_told_the_tools_it_starts_without() {
    // tall: the last field of an agent's panel is under its fold
    let mut desk = Desk::sized(T, &[teams(&three(), &[])], (SIZE.0, 1400.0));
    let at = desk.card("b");
    desk.tap(at);
    desk.press("tabs-run");
    desk.press("more");
    tools_typed(&mut desk, |desk| desk.own("b").restrict.as_ref().map(|restrict| restrict.tools.clone()).unwrap_or_default());
}

#[test]
fn the_lead_follows_the_default_agent_until_another_or_one_of_its_models_is_chosen() {
    let hello = json!({ "t": "hello", "sessions": [], "claude": { "found": true }, "preferences": { "language": "en", "defaultProvider": "codex" }, "workerStatus": { "codex": "ready", "gemini": "ready" },
        "workerDetails": { "codex": { "models": [{ "id": "gpt-6", "name": "GPT 6" }] } } });
    let mut desk = Desk::new(T, &[hello, teams(&three(), &[])]);
    desk.tap(desk.card(LEAD));
    desk.press("tabs-run");
    assert!(desk.says("Default (Codex)") && !desk.says("Opus"), "{}", desk.tree());
    desk.pick("model", "gpt-6");
    assert_eq!((desk.draft().lead.model.as_str(), desk.draft().lead.provider.as_deref()), ("gpt-6", Some("codex")));
    desk.pick("provider", "claude");
    assert_eq!((desk.draft().lead.model.as_str(), desk.draft().lead.provider.as_deref()), ("", Some("claude")));
    desk.pick("provider", "");
    assert_eq!(desk.draft().lead.provider, None);
    assert!(json!(desk.draft().lead).get("provider").is_none(), "nothing more is saved");
}

#[test]
fn the_lead_is_told_the_tools_it_starts_without_and_keeps_them() {
    let mut desk = Desk::of(&three());
    let at = desk.card(LEAD);
    desk.tap(at);
    desk.press("tabs-run");
    desk.press("more");
    for name in ["plugins", "servers", "skills"] {
        assert!(desk.there(&panel::field_key(T, name)), "{name}: {}", desk.tree());
    }
    for name in ["role", "rules"] {
        assert!(!desk.there(&panel::field_key(T, name)), "{name}");
    }
    let off = |desk: &Desk| desk.draft().lead.restrict.as_ref().map(|restrict| restrict.tools.clone()).unwrap_or_default();
    tools_typed(&mut desk, off);
    desk.types("Workflow");
    desk.press("tabs-step");
    desk.click(&panel::field_key(T, "name"));
    desk.types("!");
    desk.click(&panel::field_key(T, "prompt"));
    desk.types("Split the work.");
    assert_eq!(off(&desk), ["Workflow"]);
    // what is set is shown without being asked for again
    let at = desk.card("a");
    desk.tap(at);
    let at = desk.card(LEAD);
    desk.tap(at);
    desk.press("tabs-run");
    assert!(desk.there(&panel::field_key(T, "tools")), "{}", desk.tree());
}

#[test]
fn typing_in_one_field_is_one_step_back() {
    let mut desk = Desk::of(&three());
    let at = desk.card("a");
    desk.tap(at);
    desk.click(&panel::field_key(T, "prompt"));
    desk.types("Write it.");
    assert_eq!(desk.own("a").prompt, "Write it.");
    desk.click(&format!("undo-{T}"));
    assert_eq!(desk.own("a").prompt, "");
    assert!(!desk.says("Write it."), "the field too");
}

#[test]
fn a_wait_is_set_in_its_own_panel() {
    let mut desk = Desk::of(&three());
    let [x, y] = desk.link("a>b");
    desk.rt.pointer_move(x, y);
    desk.frames();
    desk.click("insert:a>b");
    desk.press("wait-delay");
    assert_eq!(desk.board().ui.open.as_deref(), Some("pause:b"));
    desk.click(&panel::field_key(T, "wait-label"));
    desk.types("Lunch");
    assert_eq!(json!(desk.own("b").wait), json!({ "kind": "delay", "minutes": 60, "label": "Lunch" }));
    assert!(desk.says("Waits: Lunch"));
    desk.press("kinds-pullRequest");
    assert_eq!(json!(desk.own("b").wait), json!({ "kind": "pullRequest", "event": "merged", "from": "a" }));
    desk.pick("pr-event", "approved");
    desk.press("pr-which-all");
    assert_eq!(json!(desk.own("b").wait), json!({ "kind": "pullRequest", "event": "approved", "from": "a", "all": true }));
    desk.press("back");
    assert_eq!(desk.board().ui.open, None);
    desk.click("gate:b");
    desk.press("remove");
    assert_eq!((desk.own("b").wait.clone(), desk.board().ui.open.clone()), (None, None));
}

#[test]
fn escape_closes_one_thing_at_a_time() {
    let mut desk = Desk::of(&three());
    let at = desk.card("b");
    desk.tap(at);
    desk.click(&panel::field_key(T, "name"));
    desk.key(Key::Escape);
    assert!(desk.board().ui.open.is_some() && desk.focused().is_empty(), "the field first: {}", desk.focused());
    desk.key(Key::Escape);
    assert_eq!(desk.board().ui.open, None);
    assert!(!desk.board().canvas.selected_nodes().is_empty());
    desk.key(Key::Escape);
    assert!(desk.board().canvas.selected_nodes().is_empty());
    desk.click("grow:b");
    assert!(desk.board().ui.adding.is_some());
    desk.key(Key::Escape);
    desk.key(Key::Escape);
    assert!(desk.board().ui.adding.is_none());
}

#[test]
fn a_click_on_the_ground_closes_the_panel_and_a_double_one_leaves_the_view() {
    let mut desk = Desk::new("prompt", &[teams(&three(), &[])]);
    assert!(desk.says("What its page shows") && desk.there("prompt"), "what its page puts around it");
    let at = desk.card("b");
    desk.tap(at);
    assert!(!desk.says("What its page shows"));
    desk.zoom(0.7);
    let ground = [40.0, 600.0];
    desk.tap(ground);
    desk.tap(ground);
    assert_eq!(desk.board().ui.open, None);
    assert!((desk.board().canvas.scale() - 0.7).abs() < 0.001, "{}", desk.board().canvas.scale());
    assert!(desk.says("What its page shows"));
}

#[test]
fn the_right_button_offers_what_can_be_done_there() {
    let secondary = |desk: &mut Desk, [x, y]: [f32; 2]| {
        desk.rt.pointer_move(x, y);
        desk.rt.secondary_down(x, y);
        desk.frames();
        desk.rt.secondary_up(x, y);
        desk.frames();
        desk.frames();
    };
    let mut desk = Desk::of(&three());
    let at = desk.card("b");
    secondary(&mut desk, at);
    for words in ["Edit", "Duplicate", "Add after", "Remove"] {
        assert!(desk.says(&format!("\"{words}\"")), "{words}: {}", desk.tree());
    }
    desk.key(Key::Down);
    desk.key(Key::Down);
    desk.key(Key::Enter);
    assert_eq!(desk.draft().members.len(), 4, "duplicated");
    assert_eq!((desk.own("m1").name.as_str(), &desk.own("m1").after[..]), ("Agent b 2", &["a".to_owned()][..]));
    desk.cmd("z", false);
    assert_eq!(desk.board().ui.open, None, "its panel goes with it");
    desk.rests();
    secondary(&mut desk, [40.0, 700.0]);
    assert!(desk.board().ui.adding.as_ref().is_some_and(|adding| adding.spot.is_some()), "a step is added there");
    assert!(!desk.rt.state.menus.is_open());
}

#[test]
fn a_selected_link_is_removed_and_launch_keeps_its_own() {
    let mut desk = Desk::of(&three());
    // beside the button that lights up in the middle
    let [x, y] = desk.link("a>b");
    let from = desk.handle("ok", "a");
    desk.tap([x - (x - from[0]) * 0.4, y - (y - from[1]) * 0.25]);
    desk.key(Key::Delete);
    assert!(desk.own("b").after.is_empty());
    let mut ids: Vec<&str> = desk.board().canvas.edges().iter().map(|edge| edge.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["start>a", "start>b", "start>c"]);
    for id in [LEAD, START] {
        let at = desk.card(id);
        desk.tap(at);
        desk.key(Key::Delete);
        assert!(desk.board().canvas.node(&id.into()).is_some(), "{id}");
    }
}

#[test]
fn the_arrows_move_the_card_picked_along_the_grid_in_one_step_back() {
    let mut desk = Desk::of(&three());
    let at = desk.card("c");
    desk.tap(at);
    let before = desk.spot("c");
    desk.key(Key::Right);
    desk.key(Key::Right);
    let after = desk.spot("c");
    assert!((after[0] - before[0] - 40.0).abs() <= 10.0 && after[0] % 20.0 == 0.0, "{before:?} {after:?}");
    desk.cmd("z", false);
    assert_eq!(desk.spot("c"), before);
}

#[test]
fn a_thirteenth_step_is_refused_with_the_pages_words() {
    let many: Vec<Value> = (0..12).map(|n| member(&format!("s{n}"), &[])).collect();
    let mut desk = Desk::of(&many);
    let before = desk.draft().clone();
    desk.rt.update(|app, tx| {
        duplicate(app, T, "s0", tx);
    });
    assert_eq!((desk.draft(), problem(&desk.rt.state, T)), (&before, Some(t().teams.errors.too_many)));
}

#[test]
fn news_in_the_middle_of_a_drag_does_not_cut_it() {
    let mut desk = Desk::of(&three());
    let (from, before) = (desk.card("c"), desk.spot("c"));
    desk.rt.pointer_down(from[0], from[1]);
    desk.rt.pointer_move(from[0] - 40.0, from[1]);
    desk.frames();
    desk.hears(teams(&three(), &[a_run("waiting", json!({}))]));
    desk.rt.pointer_move(from[0] - 100.0, from[1]);
    desk.frames();
    desk.rt.pointer_up(from[0] - 100.0, from[1]);
    desk.frames();
    assert!(desk.spot("c")[0] < before[0] - 80.0, "{before:?} {:?}", desk.spot("c"));
}

fn a_run(b: &str, more: Value) -> Value {
    let step = |id: &str, more: Value| with(json!({ "memberId": id }), more);
    with(
        json!({ "id": RUN, "teamId": T, "teamName": "Release", "at": 1, "task": "", "leadSessionId": "", "feed": [{ "id": 1, "at": 2, "kind": "ko", "from": "a" }], "members": [
            step("a", json!({ "step": "done", "verdict": "ko", "reason": "Two tests are red" })), step("b", json!({ "step": b })), step("c", json!({ "step": "started" })),
        ] }),
        more,
    )
}

#[test]
fn a_run_says_its_states_on_the_cards_as_they_come_and_is_read_only() {
    let members = [member("a", &[]), member("b", &["a"]), with(member("c", &[]), json!({ "script": { "command": "npm test", "minutes": 10, "keys": [] } }))];
    let mut desk = Desk::new(RUN, &[teams(&members, &[a_run("waiting", json!({}))])]);
    for said in ["Agent a, KO, Two tests are red", "Agent b, Waits: Agent a gave a KO", "Agent c, Running", "Under way, KO from Agent a"] {
        assert!(desk.says(said), "{said}: {}", desk.tree());
    }
    assert!(!desk.there("pull:ok:c") && !desk.there("grow:c"), "nothing to pull nor to add");
    let (from, before) = (desk.card("c"), desk.spot("c"));
    desk.drag(from, [from[0] + 100.0, from[1] + 100.0]);
    assert_eq!(desk.spot("c"), before);
    // taken up again, then ready for the user
    let mut next = a_run("ready", json!({}));
    next["members"][0] = json!({ "memberId": "a", "step": "done", "verdict": "ok" });
    desk.hears(teams(&members, &[next]));
    assert!(desk.says("Agent a, OK") && desk.says("Agent b, Waits for your go"), "{}", desk.tree());
    desk.click("go:b");
    let sent: Vec<Value> = desk.sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).collect();
    assert!(sent.contains(&json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "b" })), "{sent:?}");
    desk.hears(teams(&members, &[a_run("done", json!({ "ended": true }))]));
    assert!(desk.says("Ended"));
    desk.hears(teams(&members, &[]));
    assert!(desk.rt.state.graph.boards.is_empty(), "gone with its run");
}

#[test]
fn a_run_lies_sideways_when_it_fits() {
    let members = [member("a", &[]), member("b", &["a"])];
    let run = a_run("waiting", json!({}));
    let wide = Desk::new("run-wide", &[teams(&members, std::slice::from_ref(&run))]);
    assert!(wide.card("a")[0] < wide.card("b")[0] && (wide.card("a")[1] - wide.card("b")[1]).abs() < 30.0, "a column after the other");
    let tall = Desk::new(RUN, &[teams(&members, &[run])]);
    assert!(tall.card("a")[1] < tall.card("b")[1], "a row under the other");
}

#[test]
fn a_wait_before_a_step_with_two_links_stands_above_its_card_where_the_links_end() {
    let gated = with(member("c", &["a", "b"]), json!({ "wait": { "kind": "you" } }));
    let mut desk = Desk::of(&[member("a", &[]), member("b", &[]), gated]);
    let input = desk.board().canvas.port_world_position(&PortEndpoint::new("c", "in")).unwrap();
    let spot = desk.spot("c");
    assert_eq!(input[1], spot[1], "the links end at the wait");
    assert!(desk.says("Agent c, Waits: Your go"));
    let from = desk.card("c");
    desk.drag(from, [from[0], from[1] + 80.0]);
    let kept = desk.own("c").upright_spot.clone().expect("kept");
    assert_eq!((kept.y % 20.0, desk.spot("c")[1] + 36.0), (0.0, kept.y as f32), "the card is on the grid, its wait above it");
}

#[test]
fn a_long_wait_name_is_cut_to_two_lines_as_on_the_page() {
    let long = json!({ "wait": { "kind": "you", "label": "Your review of the whole release before anything goes out" } });
    // b has one link: its wait is on it; c has two: its wait stands before its card
    let desk = Desk::of(&[member("a", &[]), member("x", &[]), with(member("b", &["a"]), long.clone()), with(member("c", &["a", "x"]), long)]);
    for id in ["b", "c"] {
        let [_, _, width, height] = desk.rect(&format!("wait:{id}"));
        let zoom = desk.board().canvas.scale();
        assert!(width <= 160.0 * zoom + 1.0 && height > 20.0 * zoom && height <= 28.5 * zoom, "{id}: {width} {height}");
    }
}

#[test]
fn only_who_may_save_can_edit() {
    let mut desk = Desk::new("", &[teams(&three(), &[])]);
    desk.hears(
        json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "language": "en" }, "device": { "id": "phone", "name": "Phone", "scope": { "messages": ["send"], "preferences": [], "full": false } } }),
    );
    assert!(!manages(&desk.rt.state));
    desk.shows(T);
    let from = desk.card("c");
    desk.drag(from, [from[0] + 100.0, from[1]]);
    desk.tap(from);
    assert_eq!((desk.own("c").upright_spot.clone(), desk.board().ui.open.clone()), (None, None));
    assert!(!desk.there(&format!("undo-{T}")));
}

#[test]
fn a_new_agent_of_the_library_is_made_and_put_in_the_pipeline() {
    let mut desk = Desk::of(&three());
    desk.click("grow:b");
    desk.click(&format!("create-agent-{T}"));
    let sent: Vec<Value> = desk.sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).collect();
    let made = sent.iter().find(|message| message["t"] == "saveAgent").expect("asked of the server");
    let own = desk.draft().members.last().unwrap();
    assert_eq!((own.agent.as_deref(), &own.after[..]), (made["agent"]["id"].as_str(), &["b".to_owned()][..]));
}

#[test]
fn in_a_narrow_window_the_panel_is_a_sheet_over_the_foot_of_the_canvas() {
    let mut desk = Desk::sized("prompt", &[teams(&three(), &[])], (900.0, 900.0));
    assert!(!desk.says("What its page shows"));
    let at = desk.card("a");
    desk.tap(at);
    let ([x, y, w, h], pane) = (desk.rect(&panel::key(T)), desk.rect(&format!("pane-{T}")));
    assert!(x < 2.0 && w > 890.0 && (y + h - pane[1] - pane[3]).abs() < 3.0 && (h / pane[3] - 0.72).abs() < 0.02, "{x} {y} {w} {h} {pane:?}");
}

#[test]
fn what_was_saved_while_the_server_was_away_is_not_overwritten_when_it_is_back() {
    for closed in [false, true] {
        let mut desk = Desk::of(&three());
        desk.up.store(false, Ordering::SeqCst);
        desk.rt.update(|app, tx| app.hear(News::Gone, tx));
        let from = desk.card("c");
        desk.drag(from, [from[0] + 100.0, from[1]]);
        desk.rests();
        desk.up.store(true, Ordering::SeqCst);
        // the server is there a moment before its pipelines are heard
        desk.hears(json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "language": "en" } }));
        if closed {
            desk.shows("");
        }
        desk.rests();
        let mut theirs = three();
        theirs.push(member("d", &["b"]));
        desk.hears(teams(&theirs, &[]));
        desk.rests();
        assert!(desk.saved().is_empty(), "closed {closed}");
        assert!(desk.rt.state.state.desk.ui().toasts.iter().any(|toast| toast.text.starts_with("Release: ")), "said, closed {closed}");
        if !closed {
            assert_eq!(desk.draft().members.len(), 4, "theirs is shown");
        }
    }
}

#[test]
fn the_keys_of_a_field_of_the_page_stay_its_own() {
    let mut desk = Desk::new("prompt", &[teams(&three(), &[])]);
    let at = desk.card("c");
    desk.drag(at, [at[0] - 100.0, at[1]]);
    let at = desk.card("b");
    desk.tap(at);
    let moved = desk.draft().clone();
    desk.click("prompt");
    assert_eq!(desk.focused(), "prompt");
    desk.types("hello");
    for letter in ["z", "z", "y", "d"] {
        desk.cmd(letter, false);
        assert_eq!(desk.draft(), &moved, "Cmd+{letter}");
    }
    // Escape leaves the field first, as in the panel
    desk.key(Key::Escape);
    assert!(desk.focused().is_empty() && desk.board().ui.open.is_some(), "{}", desk.focused());
    desk.cmd("z", false);
    assert_ne!(desk.draft(), &moved, "out of the field they are the editor's again");
}

/// The step that waits and the one held back are named in the muted colour; their icons alone are dimmed, as is the mark
/// of the wait.
#[test]
fn a_step_that_waits_is_named_in_the_muted_colour() {
    let gated = with(member("b", &["c"]), json!({ "wait": { "kind": "you" } }));
    let members = [member("a", &[]), gated, member("c", &[]), member("d", &["a"])];
    let mut run = a_run("waiting", json!({}));
    run["members"].as_array_mut().unwrap().push(json!({ "memberId": "d", "step": "waiting" }));
    let desk = Desk::new(RUN, &[teams(&members, &[run])]);
    let c = desk.rt.state.look.theme.colors;
    assert_eq!(inks(&desk.rt, "Agent c"), [(c.text, 1.0)], "at work");
    for (name, why) in [("Agent b", "waits"), ("Agent d", "held back by the KO")] {
        assert_eq!(inks(&desk.rt, name), [(c.text_muted, 1.0)], "{why}");
    }
    assert_eq!(inks(&desk.rt, "Your go"), [(c.text_muted, 1.0)]);
    let all = desk.rt.elements();
    let gate = all.iter().find(|one| one.key.as_deref().is_some_and(|key| key == "gate:b")).expect("the wait");
    assert!((gate.opacity - 0.55).abs() < 0.01, "{}", gate.opacity);
    assert!(all.iter().any(|one| (one.opacity - 0.6).abs() < 0.01), "the faces");
}

#[test]
fn a_step_is_let_add_agents_from_its_panel_and_their_card_opens_it() {
    let mut desk = Desk::of(&three());
    desk.tap(desk.card("a"));
    desk.reaches("recruit");
    let recruit = |desk: &Desk| serde_json::to_value(&desk.own("a").recruit).unwrap();
    assert_eq!(recruit(&desk), json!({ "max": 4, "models": ["opus", "sonnet"] }));
    assert!(desk.spot("a")[1] < desk.spot("a+")[1] && desk.spot("a+")[1] < desk.spot("b")[1], "their card stands before what follows");
    assert!(desk.says("On demand, up to 4"));
    desk.reaches("recruit-max-6");
    desk.reaches("recruit-models-opus");
    assert_eq!(recruit(&desk), json!({ "max": 6, "models": ["sonnet"] }));
    // it is saved, and the card is no step of the pipeline
    desk.rests();
    let saved = desk.saved().pop().expect("sent");
    assert_eq!(saved["team"]["members"].as_array().unwrap().len(), 3);
    assert_eq!(saved["team"]["members"][1]["after"], json!(["a"]));
    desk.tap(desk.card("c"));
    assert_eq!(desk.board().ui.open.as_deref(), Some("c"));
    desk.tap(desk.card("a+"));
    assert_eq!(desk.board().ui.open.as_deref(), Some("a"));
    desk.cmd("z", false);
    assert_eq!(desk.own("a").recruit.as_ref().map(|recruit| recruit.models.len()), Some(2), "one step back");
    desk.reaches("recruit");
    assert_eq!(recruit(&desk), Value::Null);
    assert!(!desk.board().canvas.nodes().iter().any(|node| node.id.as_str() == "a+"));
}

#[test]
fn no_more_agents_are_let_in_than_a_pipeline_holds() {
    let mut members = three();
    members.extend((0..7).map(|at| member(&format!("m{at}"), &["a"])));
    let mut desk = Desk::of(&members);
    desk.tap(desk.card("c"));
    desk.reaches("recruit");
    assert_eq!(desk.own("c").recruit.as_ref().map(|recruit| recruit.max), Some(2));
    desk.tab_to("-recruit-max-2");
    desk.press("recruit-max-5");
    assert_eq!(desk.own("c").recruit.as_ref().map(|recruit| recruit.max), Some(2), "three too many");
}

#[test]
fn a_run_in_a_column_holds_the_agents_added_in_one_group() {
    let recruit = |id: &str| with(member(id, &["a"]), json!({ "recruitedBy": "a", "afterKo": ["b"] }));
    let crew = json!({ "cwd": "/work", "permissionMode": "auto", "language": "en", "agents": {}, "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": [
        member("a", &[]), with(recruit("r1"), json!({ "model": "opus" })), with(recruit("r2"), json!({ "model": "sonnet" })), recruit("r3"), recruit("r4"), member("b", &["r1", "r2", "r3", "r4"]),
    ] });
    let live: Vec<Value> = ["a", "r1", "r2", "r3", "r4", "b"]
        .iter()
        .map(|id| json!({ "memberId": id, "step": if id.starts_with('r') { "started" } else if *id == "a" { "done" } else { "waiting" } }))
        .collect();
    let run = json!({ "id": RUN, "teamId": T, "teamName": "Release", "at": 1, "task": "", "members": live, "crew": crew });
    let desk = Desk::new(RUN, &[teams(&three(), &[run])]);
    let mut links: Vec<&str> = desk.board().canvas.edges().iter().map(|edge| edge.id.as_str()).collect();
    links.sort_unstable();
    assert_eq!(links, ["a+>b", "a>a+", "start>a"]);
    assert!(desk.says("4 agents in parallel"));
    let named = |id: &str| desk.board().canvas.node(&id.into()).expect("a card").title.to_string();
    assert!(named("r1").contains("Opus") && named("r2").contains("Sonnet"), "{} {}", named("r1"), named("r2"));
    let group = desk.board().canvas.node(&"a+".into()).expect("a group");
    for id in ["r1", "r2", "r3", "r4"] {
        let card = desk.board().canvas.node(&id.into()).expect("a card");
        assert!((0..2).all(|axis| card.position[axis] > group.position[axis] && card.position[axis] + card.size[axis] < group.position[axis] + group.size[axis]), "{id}");
    }
}

#[test]
fn every_agent_added_has_a_card_of_the_same_size() {
    let steps = ["waiting", "ready", "started", "blocked", "failed", "interrupted", "done", "ko"];
    let long = "A long message that takes much more than the two lines a card keeps for it. ".repeat(4);
    let recruits: Vec<Value> = (0..8)
        .map(|at| {
            with(member(&format!("r{at}"), &["a"]), json!({ "recruitedBy": "a", "name": "A very long name ".repeat(at + 1), "job": if at % 2 == 0 { "" } else { "Developer" } }))
        })
        .collect();
    let mut members = vec![member("a", &[])];
    members.extend(recruits);
    let crew = json!({ "cwd": "/work", "permissionMode": "auto", "language": "en", "agents": {}, "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": members });
    let mut live = vec![json!({ "memberId": "a", "step": "done" })];
    live.extend(steps.iter().enumerate().map(|(at, step)| match *step {
        "ko" => json!({ "memberId": format!("r{at}"), "step": "done", "verdict": "ko", "reason": long }),
        step => json!({ "memberId": format!("r{at}"), "step": step }),
    }));
    let run = json!({ "id": RUN, "teamId": T, "teamName": "Release", "at": 1, "task": "", "members": live, "crew": crew });
    let desk = Desk::new(RUN, &[teams(&three(), &[run])]);
    let sizes: Vec<[f32; 2]> = (0..8).map(|at| desk.board().canvas.node(&format!("r{at}").as_str().into()).expect("a card").size).collect();
    assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
}
