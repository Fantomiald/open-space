//! The rail and the tag editor in a whole window, with real clicks, drags and keys, and what the server is told.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, row};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::{AddonsPage, View};
use snowkite_core::words::t;

use super::{rail, session_tags};
use crate::Snowkite;
use crate::theme::sizes;

const SESSIONS: [&str; 3] = ["a", "b", "c"];

/// The rail beside the heads of three sessions and of a run of a pipeline.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let mut heads = col().grow(1.0).gap(200.0);
    for id in SESSIONS.into_iter().chain(["run"]) {
        let tags = session_tags(app, id, cx);
        heads = heads.child(row().key(format!("head-{id}")).child(tags));
    }
    row().w_full().h_full().child(rail(app, None, cx)).child(heads)
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

/// The head of a session whose window is `WIDTH` points wide.
fn head<const WIDTH: u16>(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let tags = session_tags(app, "a", cx);
    crate::frame(|_, _| col(), app, cx).child(row().absolute(0.0, 0.0).key("s-a").w(f32::from(WIDTH)).child(tags))
}

type Drawn = fn(&Snowkite, &mut Cx<Snowkite>) -> El;

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

impl Bench {
    fn new(preferences: Value) -> Self {
        Self::of(view, preferences)
    }

    fn of(view: Drawn, preferences: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Rail", (1200., 900.), view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime((1200., 900.), Env::new(true, 1.0));
        rt.window_focus(true);
        let mut bench = Self { rt, up, sent };
        let session = |id: &str| json!({ "id": id, "name": id, "title": format!("Session {id}"), "state": "wait", "cwd": format!("/work/{id}"), "tags": ["Pro"] });
        let made = |id: &str, unread: bool| json!({ "id": id, "name": id.to_uppercase(), "icon": "chart", "unread": unread, "folder": format!("/mods/{id}") });
        bench.hears(&json!({ "t": "hello", "sessions": SESSIONS.map(session), "roots": ["/work"], "preferences": preferences }));
        bench.hears(&json!({ "t": "mods", "mods": [made("clock", true), made("coins", false), made("notes", false), made("spare", false)] }));
        bench.hears(&json!({ "t": "teams", "state": {
            "teams": [{ "id": "team", "name": "Release", "note": "", "members": [{ "id": "m", "name": "Scout" }] }],
            "runs": [{ "id": "run", "teamId": "team", "teamName": "Release", "tags": ["Pro"], "members": [] }],
        } }));
        bench.hears(&json!({ "t": "triggers", "state": { "triggers": [
            { "id": "daily", "name": "Digest", "kind": "cron", "cron": "5 9 * * 1-5" },
            { "id": "hook", "name": "Hook", "kind": "webhook", "cron": "" },
        ] } }));
        bench.hears(&json!({ "t": "commands", "commands": [{ "name": "kit:tidy", "aliases": ["tidy"], "description": "Tidies up" }] }));
        bench.said();
        bench
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.draw();
    }

    /// The connection goes, and comes back.
    fn lost(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn back(&mut self, preferences: &Value) {
        self.up.store(true, Ordering::SeqCst);
        let sessions: Vec<Value> = self.rt.state.state.sessions().iter().map(|session| serde_json::to_value(session).expect("a session")).collect();
        self.hears(&json!({ "t": "hello", "sessions": sessions, "preferences": preferences }));
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    /// What the server was told since the last time.
    fn said(&self) -> Vec<Value> {
        self.sent
            .try_iter()
            .map(|message| serde_json::from_str(&message).expect("a sent message"))
            .filter(|message: &Value| message["t"] != "seen" && message["t"] != "log")
            .collect()
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn at(&self, key: &str) -> (f32, f32) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        (x + w / 2.0, y + h / 2.0)
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.click_at(x, y);
    }

    fn click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn hover(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.draw();
    }

    fn menu(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.menu_at(x, y);
    }

    fn menu_at(&mut self, x: f32, y: f32) {
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.draw();
    }

    /// The pointer carries `key` onto the place of `onto`, and lets go.
    fn drag(&mut self, key: &str, onto: &str) {
        let ((x, y), (to_x, to_y)) = (self.at(key), self.at(onto));
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_move(x, y + (to_y - y) / 2.0);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_move(to_x, to_y);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_up(to_x, to_y);
        self.draw();
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.press(key, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt.update(move |_, tx| tx.focus(key, true));
        self.draw();
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    /// The names of what has this role, as they are read.
    fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, names));
        }
        let mut names = vec![];
        walk(&self.tree(), role, &mut names);
        names
    }

    /// The names of the buttons that are pressed.
    fn lit(&self) -> Vec<String> {
        fn walk(node: &Value, lit: &mut Vec<String>) {
            if node["states"].as_array().is_some_and(|states| states.contains(&json!("checked"))) {
                lit.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, lit));
        }
        let mut lit = vec![];
        walk(&self.tree(), &mut lit);
        lit
    }

    /// The buttons of the rail, from top to bottom, by their keys.
    fn order(&self, list: &str) -> Vec<String> {
        let mut found: Vec<_> =
            self.rt.elements().into_iter().filter(|one| !one.exiting && one.key.as_deref().is_some_and(|key| key.starts_with(list) && key.ends_with("-tab"))).collect();
        found.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        found.into_iter().filter_map(|one| one.key).map(|key| key.trim_start_matches(list).trim_end_matches("-tab").to_owned()).collect()
    }
}

fn pinned() -> Value {
    json!({ "language": "en", "railMods": ["clock", "coins", "notes"], "railShortcuts": [{ "kind": "pipeline", "id": "team" }, { "kind": "session", "id": "b" }] })
}

fn alt() -> Mods {
    Mods { alt: true, ..Mods::default() }
}

/// What the server answers to a changed setting: all of them.
fn told(bench: &mut Bench, changed: &Value) {
    let mut all = pinned();
    for (key, value) in changed.as_object().expect("settings") {
        all[key] = value.clone();
    }
    bench.hears(&json!({ "t": "preferences", "preferences": all }));
}

// the rail

#[test]
fn a_page_opens_and_is_lit() {
    let mut bench = Bench::new(pinned());
    bench.click("rail-pipelines");
    assert!(bench.rt.state.state.desk.ui().teams_open);
    bench.click("rail-automations");
    assert!(bench.rt.state.state.desk.ui().automata_open);
    bench.click("rail-dashboards");
    assert_eq!(bench.rt.state.state.desk.ui().view, View::Dashboards);
    bench.click("rail-sessions");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.view == View::Focus && !ui.teams_open && !ui.automata_open);
    bench.click("rail-recap");
    assert!(bench.rt.state.state.desk.ui().recap_open);
}

/// The settings lie over the page: a button of the rail's groups leaves them, as on the page (`onHeader`).
#[test]
fn a_click_or_a_key_on_the_rail_leaves_the_settings() {
    let mut bench = Bench::new(pinned());
    let open = |bench: &mut Bench| {
        bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
        bench.draw();
    };
    let shut = |bench: &Bench| !bench.rt.state.state.desk.ui().settings_open;
    for key in ["rail-sessions", "rail-pipelines", "rail-automations", "rail-dashboards", "rail-mod-coins-tab", "rail-shortcut-pipeline:team-tab", "rail-shortcut-session:b-tab"] {
        open(&mut bench);
        bench.click(key);
        assert!(shut(&bench), "{key}");
    }
    for key in ["rail-pipelines", "rail-mod-clock-tab", "rail-shortcut-session:b-tab"] {
        open(&mut bench);
        bench.focus(key);
        bench.press(Key::Enter, Mods::default());
        assert!(shut(&bench), "Enter on {key}");
    }
    // a shortcut opened alone, by Shift
    open(&mut bench);
    bench.focus("rail-shortcut-session:b-tab");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    assert!(shut(&bench), "Shift+Enter");
    // the recap mark is not of those groups: the page leaves the settings over it
    open(&mut bench);
    bench.click("rail-recap");
    assert!(!shut(&bench));
}

#[test]
fn a_mod_with_news_has_a_dot_until_it_is_open() {
    let mut bench = Bench::new(pinned());
    assert!(bench.there("rail-mod-clock-news"), "it has news");
    assert!(!bench.there("rail-mod-coins-news"), "it has none");
    bench.click("rail-mod-clock-tab");
    assert_eq!(bench.rt.state.state.desk.ui().mod_page.as_deref(), Some("clock"));
    assert!(!bench.there("rail-mod-clock-news"), "it is in sight");
    bench.click("rail-mod-clock-tab");
    assert_eq!(bench.rt.state.state.desk.ui().mod_page, None, "a second click closes it");
}

#[test]
fn the_dashboards_have_a_dot_when_one_of_their_mods_has_news() {
    let mut bench = Bench::new(json!({ "dashboards": [{ "id": "d", "name": "D", "tiles": [{ "mod": "clock", "x": 0, "y": 0, "w": 4, "h": 4 }] }] }));
    assert!(bench.there("rail-dashboards-news"));
    bench.click("rail-dashboards");
    assert!(!bench.there("rail-dashboards-news"));
}

#[test]
fn a_drag_changes_the_order_of_the_mods() {
    let mut bench = Bench::new(pinned());
    assert_eq!(bench.order("rail-mod-"), ["clock", "coins", "notes"]);
    bench.drag("rail-mod-clock-tab", "rail-mod-notes-tab");
    let said = bench.said();
    assert_eq!(said, [json!({ "t": "preferences", "preferences": { "railMods": ["coins", "notes", "clock"] } })]);
    assert_eq!(bench.rt.state.state.desk.ui().mod_page, None, "the drag is not a click");
    told(&mut bench, &said[0]["preferences"]);
    assert_eq!(bench.order("rail-mod-"), ["coins", "notes", "clock"]);
}

#[test]
fn a_drag_dropped_in_place_or_given_up_changes_nothing() {
    let mut bench = Bench::new(pinned());
    let (x, y) = bench.at("rail-mod-clock-tab");
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    bench.rt.pointer_move(x, y + 10.0);
    bench.rt.pointer_up(x, y + 10.0);
    bench.draw();
    assert!(bench.said().is_empty(), "dropped in place");
    bench.rt.pointer_down(x, y);
    bench.rt.pointer_move(x, y + 76.0);
    bench.rt.frame(1.0 / 60.0);
    bench.rt.window_focus(false);
    bench.draw();
    assert!(bench.said().is_empty(), "the window lost the keyboard");
    assert_eq!(bench.order("rail-mod-"), ["clock", "coins", "notes"]);
}

#[test]
fn a_mod_unpinned_elsewhere_during_its_drag_stays_unpinned() {
    let mut bench = Bench::new(pinned());
    let ((x, y), (_, to)) = (bench.at("rail-mod-clock-tab"), bench.at("rail-mod-notes-tab"));
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    bench.rt.pointer_move(x, to);
    bench.rt.frame(1.0 / 60.0);
    told(&mut bench, &json!({ "railMods": ["coins", "notes"] }));
    bench.rt.pointer_up(x, to);
    bench.draw();
    assert!(bench.said().is_empty());
    bench.click("rail-mod-coins-tab");
    assert_eq!(bench.rt.state.state.desk.ui().mod_page.as_deref(), Some("coins"), "the rail let go of it");
}

#[test]
fn keys_change_the_order_and_keep_the_keyboard_on_what_moves() {
    let mut bench = Bench::new(pinned());
    bench.focus("rail-mod-clock-tab");
    bench.press(Key::Up, alt());
    assert!(bench.said().is_empty(), "already first");
    bench.press(Key::Down, alt());
    let said = bench.said();
    assert_eq!(said, [json!({ "t": "preferences", "preferences": { "railMods": ["coins", "clock", "notes"] } })]);
    told(&mut bench, &said[0]["preferences"]);
    assert_eq!(bench.rt.presented_focus_key(), Some("rail-mod-clock-tab"));
    bench.press(Key::Down, alt());
    assert_eq!(bench.said()[0]["preferences"]["railMods"], json!(["coins", "notes", "clock"]));
}

#[test]
fn shortcuts_are_ordered_apart_from_the_mods() {
    let mut bench = Bench::new(pinned());
    assert_eq!(bench.order("rail-shortcut-"), ["pipeline:team", "session:b"]);
    bench.drag("rail-shortcut-session:b-tab", "rail-shortcut-pipeline:team-tab");
    assert_eq!(bench.said()[0]["preferences"], json!({ "railShortcuts": [{ "kind": "session", "id": "b" }, { "kind": "pipeline", "id": "team" }] }));
    bench.focus("rail-shortcut-pipeline:team-tab");
    // from where the drop left it, the server not having answered yet
    bench.press(Key::Up, alt());
    assert_eq!(bench.said()[0]["preferences"]["railShortcuts"][0]["id"], "team");
}

#[test]
fn an_order_the_server_does_not_get_is_said_and_stays_as_it_was() {
    let mut bench = Bench::new(pinned());
    bench.lost();
    bench.drag("rail-mod-clock-tab", "rail-mod-notes-tab");
    assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1, "the user is told");
    assert_eq!(bench.order("rail-mod-"), ["clock", "coins", "notes"]);
    bench.back(&pinned());
    assert!(bench.said().iter().all(|message| message["t"] != "preferences"), "nothing goes on by itself");
}

#[test]
fn a_window_that_may_not_change_the_rail_cannot_order_it() {
    let mut bench = Bench::new(pinned());
    bench.hears(
        &json!({ "t": "hello", "sessions": [], "preferences": pinned(), "device": { "id": "d", "name": "Phone", "scope": { "messages": ["runTrigger"], "settings": [] } } }),
    );
    bench.hears(&json!({ "t": "mods", "mods": [{ "id": "clock", "name": "Clock" }, { "id": "coins", "name": "Coins" }] }));
    bench.said();
    if bench.rt.state.state.store.scope().is_none() {
        panic!("the window is no device: {:?}", bench.rt.state.state.store.device());
    }
    bench.drag("rail-mod-clock-tab", "rail-mod-coins-tab");
    bench.focus("rail-mod-clock-tab");
    bench.press(Key::Down, alt());
    assert!(bench.said().is_empty());
}

#[test]
fn a_shortcut_does_what_it_is_for() {
    let mut bench = Bench::new(json!({ "language": "en", "model": "made-up", "defaultFolder": "/work/app", "railShortcuts": [
        { "kind": "pipeline", "id": "team" }, { "kind": "trigger", "id": "daily" }, { "kind": "command", "id": "tidy" }, { "kind": "session", "id": "b" }, { "kind": "session", "id": "gone" },
    ] }));
    assert_eq!(bench.order("rail-shortcut-"), ["pipeline:team", "trigger:daily", "command:tidy", "session:b"], "one whose session is gone is not shown");
    assert!(bench.names("button").contains(&"Launch the Release pipeline".to_owned()), "{:?}", bench.names("button"));
    bench.click("rail-shortcut-trigger:daily-tab");
    assert_eq!(bench.said(), [json!({ "t": "runTrigger", "id": "daily" })]);
    assert_eq!(bench.rt.state.state.desk.ui().toasts[0].text, "“Digest” started");
    bench.click("rail-shortcut-command:tidy-tab");
    let said = bench.said();
    assert_eq!(
        (&said[0]["t"], &said[0]["options"]["cwd"], &said[0]["options"]["text"], &said[0]["options"]["model"]),
        (&json!("create"), &json!("/work/app"), &json!("/tidy"), &json!("made-up"))
    );
    bench.click("rail-shortcut-session:b-tab");
    assert_eq!(bench.rt.state.state.opened(), Some("b"));
    bench.click("rail-shortcut-pipeline:team-tab");
    assert_eq!(bench.rt.state.state.desk.ui().team_ask.as_ref().map(|asked| asked.0.as_str()), Some("team"), "asked, never launched by a click");
    assert!(bench.said().iter().all(|message| message["t"] != "launchTeam"));
}

const THREE_LINES: &str = "Read it again:\n- the names\n- the tests";

fn with_prompts() -> Value {
    let kept = |id: &str, name: &str, text: &str| json!({ "id": id, "name": name, "text": text });
    json!({ "language": "en", "railShortcuts": [{ "kind": "snippet", "id": "aaaa" }, { "kind": "snippet", "id": "gone" }], "snippets": [
        kept("aaaa", "Second look", THREE_LINES), kept("bbbb", "tests", "!npm test"), kept("cccc", "", "nameless"), kept("dddd", "Empty", " "),
    ] })
}

#[test]
fn a_shortcut_writes_its_prompt_in_the_open_session_and_never_sends_it() {
    let mut bench = Bench::new(with_prompts());
    assert_eq!(bench.order("rail-shortcut-"), ["snippet:aaaa"], "one whose prompt is gone is not shown");
    assert!(bench.names("button").contains(&"Write the prompt Second look".to_owned()), "{:?}", bench.names("button"));
    bench.rt.update(|app, tx| app.show("b", tx));
    bench.draw();
    bench.said();
    bench.click("rail-shortcut-snippet:aaaa-tab");
    assert_eq!(bench.rt.state.message_box.text("b"), THREE_LINES);
    bench.focus("rail-shortcut-snippet:aaaa-tab");
    bench.key(Key::Enter);
    assert_eq!(bench.rt.state.message_box.text("b"), format!("{THREE_LINES}\n\n{THREE_LINES}"), "after what was typed");
    assert!(bench.said().iter().all(|message| !["send", "create", "shell"].iter().any(|kind| message["t"] == *kind)));
}

#[test]
fn a_shortcut_writes_its_prompt_in_a_new_session_when_none_is_open() {
    let mut bench = Bench::new(with_prompts());
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.select(None)));
    bench.draw();
    bench.click("rail-shortcut-snippet:aaaa-tab");
    let asked = bench.rt.state.state.desk.ui().new_session.as_ref().and_then(|draft| draft.command.as_deref());
    assert_eq!(asked, Some(THREE_LINES));
    assert!(bench.said().iter().all(|message| message["t"] != "create" && message["t"] != "send"));
}

#[test]
fn a_prompt_removed_takes_its_shortcut_away() {
    let mut bench = Bench::new(with_prompts());
    assert_eq!(bench.order("rail-shortcut-"), ["snippet:aaaa"]);
    bench.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "railShortcuts": with_prompts()["railShortcuts"], "snippets": [] } }));
    assert!(bench.order("rail-shortcut-").is_empty());
}

#[test]
fn a_prompt_is_added_to_the_rail_by_its_name() {
    let mut bench = Bench::new(with_prompts());
    bench.menu_at(28.0, 850.0);
    bench.click("rail-add");
    assert!(bench.names("menu-item").contains(&"Write a prompt…".to_owned()), "{:?}", bench.names("menu-item"));
    bench.click("rail-add-snippet");
    assert_eq!(bench.names("list-box"), ["Which prompt?"]);
    assert_eq!(bench.names("list-box-option"), ["tests, !npm test"], "nor one already there, nor one without a name or a text");
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["preferences"]["railShortcuts"][2], json!({ "kind": "snippet", "id": "bbbb" }));
}

#[test]
fn without_a_prompt_the_choice_says_where_to_write_one() {
    let mut bench = Bench::new(json!({ "language": "en" }));
    bench.menu_at(28.0, 850.0);
    bench.click("rail-add");
    bench.click("rail-add-snippet");
    assert!(bench.tree().to_string().contains("No saved prompt: Settings > Saved prompts"));
}

#[test]
fn shift_opens_a_session_alone() {
    let mut bench = Bench::new(pinned());
    bench.rt.update(|app, tx| app.show_beside("c", tx));
    bench.draw();
    bench.focus("rail-shortcut-session:b-tab");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    assert_eq!(bench.rt.state.state.desk.shown(), ["b"]);
    bench.rt.update(|app, tx| app.show_beside("c", tx));
    bench.draw();
    assert_eq!(bench.rt.state.state.desk.shown().len(), 2);
    bench.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { shift: true, ..Mods::default() }));
    bench.click("rail-shortcut-session:b-tab");
    assert_eq!(bench.rt.state.state.desk.shown(), ["b"], "and with the pointer");
}

#[test]
fn the_menu_of_a_mod_opens_it_and_takes_it_off_the_rail() {
    let mut bench = Bench::new(pinned());
    bench.menu("rail-mod-coins-tab");
    let rows = bench.names("menu-item");
    assert_eq!(
        rows,
        ["Open as a page", "Open beside the sessions", "Open floating", "Pop out", "Remove from the rail", "Settings", "Edit with an agent", "Move up", "Move down"],
        "{rows:?}"
    );
    bench.click("mod-unpin");
    assert_eq!(bench.said()[0]["preferences"]["railMods"], json!(["clock", "notes"]));
    bench.menu("rail-mod-coins-tab");
    bench.click("mod-open-floating");
    assert_eq!(bench.rt.state.state.desk.ui().open_mods, ["coins"]);
}

#[test]
fn the_menu_of_the_rail_adds_a_mod_and_a_shortcut_found_by_its_name() {
    let mut bench = Bench::new(pinned());
    bench.menu_at(28.0, 850.0);
    bench.click("rail-add-mod");
    bench.click("rail-add-mod-spare");
    assert_eq!(bench.said()[0]["preferences"]["railMods"], json!(["clock", "coins", "notes", "spare"]));
    bench.menu_at(28.0, 850.0);
    bench.click("rail-add");
    bench.click("rail-add-session");
    assert_eq!(bench.names("list-box-option"), ["Session a, a", "Session c, c"], "one already there is not offered");
    bench.types("ession C");
    assert_eq!(bench.names("list-box-option"), ["Session c, c"]);
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["preferences"]["railShortcuts"][2], json!({ "kind": "session", "id": "c" }));
    assert!(!bench.there("rail-pick-search"), "the choice closes it");
}

#[test]
fn a_shortcut_that_cannot_be_kept_leaves_the_choice_open() {
    let mut bench = Bench::new(pinned());
    bench.menu_at(28.0, 850.0);
    bench.click("rail-add");
    bench.click("rail-add-trigger");
    assert_eq!(bench.names("list-box-option"), ["Digest, Mon-Fri, 09:05 AM", "Hook, Webhook"]);
    bench.types("hook");
    bench.lost();
    bench.key(Key::Enter);
    assert!(bench.there("rail-pick-search") && bench.names("list-box-option") == ["Hook, Webhook"], "what was typed stays");
    bench.key(Key::Escape);
    assert!(!bench.there("rail-pick-search"));
}

// its pages

const PAGES: [&str; 7] = ["rail-sessions", "rail-pipelines", "rail-automations", "rail-work", "rail-tools", "rail-mods", "rail-dashboards"];

/// The buttons of the pages, from top to bottom.
fn pages(bench: &Bench) -> Vec<&'static str> {
    let mut found: Vec<_> = PAGES.into_iter().filter(|key| bench.there(key)).collect();
    found.sort_by(|a, b| bench.at(a).1.total_cmp(&bench.at(b).1));
    found
}

fn hidden(pages: &[&str]) -> Value {
    json!([{ "t": "preferences", "preferences": { "railHidden": pages } }])
}

#[test]
fn the_pages_are_in_the_order_of_main_and_the_dashboards_need_a_mod_or_a_dashboard() {
    let mut bench = Bench::new(pinned());
    assert_eq!(pages(&bench), PAGES);
    bench.click("rail-tools");
    assert_eq!(bench.rt.state.state.desk.ui().addons, Some(AddonsPage::Tools));
    bench.click("rail-mods");
    assert_eq!(bench.rt.state.state.desk.ui().addons, Some(AddonsPage::Mods));
    assert_eq!(bench.lit(), [t().common.header.mods]);
    bench.hears(&json!({ "t": "mods", "mods": [] }));
    assert_eq!(pages(&bench), PAGES[..6]);
    told(&mut bench, &json!({ "dashboards": [{ "id": "d", "name": "D", "tiles": [] }] }));
    assert_eq!(pages(&bench), PAGES);
}

#[test]
fn a_mod_with_news_puts_a_dot_on_the_page_of_the_mods() {
    let mut bench = Bench::new(pinned());
    assert!(bench.there("rail-mods-news"));
    bench.hears(&json!({ "t": "mods", "mods": [{ "id": "clock", "name": "CLOCK", "unread": false }] }));
    assert!(!bench.there("rail-mods-news"));
}

#[test]
fn a_page_is_hidden_by_its_menu_and_shown_again_by_the_one_of_the_rail() {
    let mut bench = Bench::new(pinned());
    bench.menu("rail-tools");
    bench.click("rail-hide");
    let said = bench.said();
    assert_eq!(json!(said), hidden(&["tools"]));
    assert_eq!(bench.rt.state.state.desk.ui().toasts[0].text, (t().mods.rail_hidden)(t().common.header.tools));
    assert_eq!(bench.rt.presented_focus_key(), Some("rail-mods"), "the keyboard is on the button beside");
    told(&mut bench, &said[0]["preferences"]);
    assert!(!bench.there("rail-tools"));

    bench.menu_at(28.0, 850.0);
    bench.click("rail-pages");
    assert_eq!(bench.names("menu-item-check-box").len(), 6, "{:?}", bench.tree());
    bench.click("rail-page-tools");
    assert_eq!(json!(bench.said()), hidden(&[]));
    assert!(bench.there("rail-page-mods"), "several may be ticked");
    told(&mut bench, &json!({ "railHidden": [] }));
    assert_eq!(pages(&bench), PAGES);
}

#[test]
fn a_page_hidden_while_it_is_open_stays_until_it_is_left() {
    let mut bench = Bench::new(pinned());
    bench.click("rail-dashboards");
    bench.menu("rail-dashboards");
    bench.click("rail-hide");
    let said = bench.said();
    assert_eq!(json!(said), hidden(&["dashboards"]));
    assert_eq!(bench.rt.state.state.desk.ui().toasts[0].text, (t().mods.rail_hidden_later)(t().common.header.dashboards));
    told(&mut bench, &said[0]["preferences"]);
    assert!(bench.there("rail-dashboards"), "the rail says where one is");
    // its own menu has nothing more to say: the one of the rail opens
    bench.menu("rail-dashboards");
    assert!(!bench.there("rail-hide") && bench.there("rail-pages"));
    bench.key(Key::Escape);
    bench.click("rail-sessions");
    assert!(!bench.there("rail-dashboards"));
}

#[test]
fn a_page_whose_hiding_the_server_does_not_get_stays_and_only_that_is_said() {
    let mut bench = Bench::new(pinned());
    bench.menu("rail-tools");
    bench.lost();
    bench.click("rail-hide");
    assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1);
    assert_ne!(bench.rt.state.state.desk.ui().toasts[0].text, (t().mods.rail_hidden)(t().common.header.tools));
    assert!(bench.there("rail-tools"));
}

#[test]
fn a_small_window_and_a_device_that_may_not_change_it_show_every_page() {
    let mut all = pinned();
    all["railHidden"] = json!(["tools"]);
    let mut bench = Bench::new(all.clone());
    assert!(!bench.there("rail-tools"));
    bench.rt.set_viewport((600.0, 900.0), 1.0);
    bench.draw();
    assert!(bench.there("rail-tools"));
    bench.menu("rail-tools");
    assert!(!bench.there("rail-hide") && !bench.there("rail-pages"), "a tick there would show nothing");
    bench.key(Key::Escape);
    bench.rt.set_viewport((1200.0, 900.0), 1.0);
    bench.draw();
    let scope = json!({ "messages": ["addTool"], "preferences": [] });
    bench.hears(
        &json!({ "t": "hello", "sessions": [], "preferences": all, "mods": [{ "id": "clock", "name": "Clock" }], "device": { "id": "d", "name": "Phone", "scope": scope } }),
    );
    assert!(bench.there("rail-tools"));
    bench.menu("rail-tools");
    assert!(!bench.there("rail-hide"));
}

// its mods, carried

/// The pointer takes `key` and goes to `x`, `y`, without letting go.
fn carry(bench: &mut Bench, key: &str, x: f32, y: f32) {
    let (from_x, from_y) = bench.at(key);
    bench.rt.pointer_move(from_x, from_y);
    bench.rt.pointer_down(from_x, from_y);
    bench.rt.pointer_move(from_x, from_y + 6.0);
    bench.rt.frame(1.0 / 60.0);
    bench.rt.pointer_move(x, y);
    bench.draw();
}

/// The mods from top to bottom as they are drawn, the one carried among them.
fn drawn(bench: &Bench) -> Vec<String> {
    let mut found: Vec<_> = ["clock", "coins", "notes"].map(|id| (bench.rt.presented(&format!("rail-mod-{id}-tab")).expect("a mod").0[1], id.to_owned())).into();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn a_mod_is_dropped_where_the_preview_shows_it() {
    let mut bench = Bench::new(pinned());
    let (_, y) = bench.at("rail-mod-notes-tab");
    // over the edge of the rail, and a little under the last one
    carry(&mut bench, "rail-mod-clock-tab", 52.0, y + 30.0);
    assert_eq!(drawn(&bench), ["coins", "notes", "clock"]);
    bench.rt.pointer_up(52.0, y + 30.0);
    // it stays there while the server answers
    bench.draw();
    assert_eq!(drawn(&bench), ["coins", "notes", "clock"]);
    let said = bench.said();
    assert_eq!(said, [json!({ "t": "preferences", "preferences": { "railMods": ["coins", "notes", "clock"] } })]);
    told(&mut bench, &said[0]["preferences"]);
    assert_eq!(drawn(&bench), ["coins", "notes", "clock"]);
}

#[test]
fn a_mod_that_leaves_the_rail_or_is_given_up_with_escape_puts_the_order_back() {
    let mut bench = Bench::new(pinned());
    let (x, y) = bench.at("rail-mod-notes-tab");
    carry(&mut bench, "rail-mod-clock-tab", x, y);
    assert_eq!(drawn(&bench), ["coins", "notes", "clock"]);
    bench.rt.pointer_move(300.0, y);
    bench.draw();
    assert_eq!(drawn(&bench), ["clock", "coins", "notes"], "out of the rail");
    bench.rt.pointer_up(300.0, y);
    bench.draw();
    assert!(bench.said().is_empty(), "dropped outside");
    carry(&mut bench, "rail-mod-clock-tab", x, y);
    bench.key(Key::Escape);
    assert_eq!(drawn(&bench), ["clock", "coins", "notes"], "Escape");
    bench.rt.pointer_up(x, y);
    bench.draw();
    assert!(bench.said().is_empty());
    assert_eq!(bench.rt.state.state.desk.ui().mod_page, None, "neither is a click");
}

#[test]
fn an_order_no_answer_came_for_is_put_back_when_the_server_is() {
    let mut bench = Bench::new(pinned());
    bench.drag("rail-mod-clock-tab", "rail-mod-notes-tab");
    assert_eq!(drawn(&bench), ["coins", "notes", "clock"]);
    bench.lost();
    bench.back(&pinned());
    let mods = ["clock", "coins", "notes"].map(|id| json!({ "id": id, "name": id }));
    bench.hears(&json!({ "t": "mods", "mods": mods }));
    assert_eq!(drawn(&bench), ["clock", "coins", "notes"]);
}

#[test]
fn a_mod_is_moved_from_its_menu_and_its_place_is_said() {
    let mut bench = Bench::new(pinned());
    bench.menu("rail-mod-clock-tab");
    bench.click("mod-up");
    assert!(bench.said().is_empty(), "already first");
    bench.key(Key::Escape);
    bench.menu("rail-mod-clock-tab");
    bench.click("mod-down");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "railMods": ["coins", "clock", "notes"] } })]);
    assert!(bench.tree().to_string().contains(&(t().mods.rail_place)("CLOCK", 2.0, 3.0)));
    assert_eq!(bench.rt.presented_focus_key(), Some("rail-mod-clock-tab"));
}

#[test]
fn a_mod_of_the_catalogue_offers_another_account() {
    let mut bench = Bench::new(pinned());
    let made = |id: &str, more: Value| {
        let mut made = json!({ "id": id, "name": id });
        made.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        made
    };
    bench.hears(&json!({ "t": "mods", "mods": [made("clock", json!({ "catalog": { "id": "jira", "version": 1 }, "connection": "jira" })), made("coins", json!({}))] }));
    bench.menu("rail-mod-coins-tab");
    assert!(!bench.there("mod-another"));
    bench.key(Key::Escape);
    bench.menu("rail-mod-clock-tab");
    bench.click("mod-another");
    assert_eq!(bench.said(), [json!({ "t": "installMod", "entry": "jira", "another": true })]);
}

// the tags

#[test]
fn a_tag_is_added_and_removed_on_three_sessions_apart() {
    let mut bench = Bench::new(json!({ "savedTags": [{ "name": "Urgent", "hint": "" }, { "name": "PDF", "hint": "" }] }));
    for id in SESSIONS {
        bench.click(&format!("tags-{id}-add"));
        bench.click("tag-pick-saved-PDF");
        assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": id, "tags": ["Pro", "PDF"] })]);
        assert!(bench.there("tag-pick-search"), "several may be ticked");
        bench.key(Key::Escape);
        assert!(!bench.there("tag-pick-search"));
        bench.hover(&format!("tags-{id}-0"));
        bench.click(&format!("tags-{id}-0-remove"));
        assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": id, "tags": [] })]);
    }
}

#[test]
fn the_tags_of_a_run_are_told_as_the_run_s() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-run-add");
    bench.types("night");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "tagTeamRun", "runId": "run", "tags": ["Pro", "night"] })]);
}

#[test]
fn a_tag_of_the_same_name_in_capitals_is_not_doubled() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-a-add");
    bench.types("PRO");
    assert!(!bench.there("tag-pick-create"), "it is the one there");
    assert!(bench.there("tag-pick-session-Pro"));
    bench.key(Key::Escape);
    bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/work/a", "tags": ["Pro", "PDF"] } }));
    bench.click("tags-a-1");
    bench.press(Key::Command('a'), Mods::CMD);
    bench.types("PRO");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": "a", "tags": ["Pro"] })]);
}

#[test]
fn keys_move_in_the_picker_and_a_digit_ticks_a_saved_tag() {
    let mut bench = Bench::new(json!({ "savedTags": [{ "name": "Urgent", "hint": "" }, { "name": "PDF", "hint": "" }] }));
    bench.click("tags-a-add");
    bench.key(Key::Text("2".into()));
    assert_eq!(bench.said()[0]["tags"], json!(["Pro", "PDF"]));
    bench.key(Key::Down);
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["tags"], json!(["Pro", "Urgent"]));
    bench.key(Key::Up);
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["tags"], json!([]), "back on the session's own");
}

#[test]
fn a_suggested_tag_is_taken_or_refused() {
    let mut bench = Bench::new(json!({}));
    let told = |bench: &mut Bench, tags: Value| {
        bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/work/a", "tags": tags, "suggestedTag": "Billing" } }))
    };
    told(&mut bench, json!([]));
    bench.click("tags-a-suggested-keep");
    assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": "a", "tags": ["Billing"] })]);
    bench.click("tags-a-suggested-drop");
    assert_eq!(bench.said(), [json!({ "t": "dismissSuggestedTag", "sessionId": "a" })]);
    told(&mut bench, json!(["Pro"]));
    assert!(!bench.there("tags-a-suggested-keep"), "only while there is none");
    bench.click("tags-a-add");
    bench.key(Key::Down);
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["tags"], json!(["Pro", "Billing"]), "offered in the picker as well");
}

#[test]
fn a_tag_is_kept_among_the_user_s_own_from_the_picker() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-a-add");
    bench.click("tag-pick-keep-Pro");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "savedTags": [{ "name": "Pro", "hint": "" }] } })]);
    bench.click("tag-pick-manage");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.settings_open && ui.settings_row.as_deref() == Some("savedTags"));
    assert!(!bench.there("tag-pick-search"));
}

#[test]
fn five_tags_at_most() {
    let mut bench = Bench::new(json!({ "savedTags": [{ "name": "Six", "hint": "" }] }));
    bench.click("tags-a-add");
    bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/work/a", "tags": ["1", "2", "3", "4", "5"] } }));
    assert!(!bench.there("tags-a-add"));
    bench.click("tag-pick-saved-Six");
    assert!(bench.said().is_empty());
}

#[test]
fn the_t_key_opens_the_picker_of_the_session_and_a_click_outside_closes_it() {
    let mut bench = Bench::new(json!({}));
    bench.rt.update(|app, tx| app.show("b", tx));
    bench.draw();
    bench.key(Key::Text("t".into()));
    assert!(bench.there("tag-pick-search"));
    bench.types("new");
    bench.key(Key::Enter);
    assert!(bench.said().contains(&json!({ "t": "tags", "sessionId": "b", "tags": ["Pro", "new"] })));
    bench.click_at(1100.0, 850.0);
    assert!(!bench.there("tag-pick-search"));
}

#[test]
fn what_is_typed_stays_when_the_server_is_not_there() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-a-add");
    bench.types("night");
    bench.lost();
    bench.key(Key::Enter);
    assert!(bench.there("tag-pick-create"), "still there to be added");
    bench.back(&json!({}));
    bench.said();
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["tags"], json!(["Pro", "night"]));
    assert!(!bench.there("tag-pick-create"));
}

#[test]
fn a_session_that_goes_takes_its_picker_with_it() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-a-add");
    bench.hears(&json!({ "t": "sessionGone", "sessionId": "a" }));
    bench.hears(&json!({ "t": "hello", "sessions": [], "preferences": {} }));
    assert!(!bench.there("tag-pick-search"));
    assert_eq!(bench.rt.state.shortcuts.tag, None);
}

#[test]
fn a_narrow_head_counts_the_tags_and_lists_them_at_a_click() {
    for (view, chips) in [(head::<900> as Drawn, 3), (head::<700>, 1), (head::<400>, 0)] {
        let mut bench = Bench::of(view, json!({}));
        bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/work/a", "tags": ["Pro", "PDF", "Late"] } }));
        assert_eq!((0..3).filter(|at| bench.there(&format!("tags-a-{at}"))).count(), chips);
        assert_eq!(bench.there("tags-a-pile"), chips < 3);
        if chips == 3 {
            continue;
        }
        bench.click("tags-a-pile");
        bench.click("tag-pile-1-remove");
        assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": "a", "tags": ["Pro", "Late"] })]);
        bench.click("tag-pile-2");
        assert!(!bench.there("tag-pile-2"), "the list gives its place to the field");
        bench.press(Key::Command('a'), Mods::CMD);
        bench.types("Soon");
        bench.key(Key::Enter);
        assert_eq!(bench.said(), [json!({ "t": "tags", "sessionId": "a", "tags": ["Pro", "PDF", "Soon"] })]);
    }
}

#[test]
fn escape_leaves_a_tag_as_it_was_and_the_keyboard_reaches_its_cross() {
    let mut bench = Bench::new(json!({}));
    bench.click("tags-a-0");
    bench.types("x");
    bench.key(Key::Escape);
    assert!(bench.said().is_empty() && !bench.there("tags-a-field"));
    bench.focus("tags-a-0-remove");
    bench.key(Key::Enter);
    assert_eq!(bench.said()[0]["tags"], json!([]));
}

#[test]
fn every_control_has_a_name() {
    let mut bench = Bench::new(pinned());
    let named = |bench: &Bench, roles: &[&str]| {
        for role in roles {
            let names = bench.names(role);
            assert!(!names.is_empty() && names.iter().all(|name| !name.is_empty()), "{role}: {names:?}");
        }
    };
    named(&bench, &["button", "navigation"]);
    bench.click("tags-a-add");
    named(&bench, &["button", "text-input", "menu-item-check-box", "dialog"]);
}

// where its menus open

/// The menu of `button` is at its right, 8 points away, top to top.
fn beside_of(bench: &Bench, menu: &str, button: &str) {
    let ([left, top, ..], [x, y, w, _]) = (bench.rt.presented(menu).unwrap_or_else(|| panic!("{menu} is not drawn")).0, bench.rt.presented(button).expect("the button").0);
    assert!((left - (x + w + 8.0)).abs() < 1.0 && (top - y).abs() < 1.0, "{menu} is at {left}, {top}; {button} ends at {}, {y}", x + w);
}

fn menu_key(bench: &mut Bench, on: &str) {
    bench.focus(on);
    bench.press(Key::Function(10), Mods { shift: true, ..Mods::default() });
}

fn opens_beside(button: &str) {
    let menu = format!("{button}-menu");
    let mut bench = Bench::new(pinned());
    // a press in a corner of the button, not in its middle
    let [x, y, ..] = bench.rt.presented(button).expect("the button").0;
    bench.menu_at(x + 4.0, y + 4.0);
    beside_of(&bench, &menu, button);
    bench.key(Key::Escape);
    menu_key(&mut bench, button);
    beside_of(&bench, &menu, button);
    bench.key(Key::Escape);
    assert_eq!(bench.rt.presented_focus_key(), Some(button), "the button has the keyboard again");
}

#[test]
fn the_menu_of_a_page_opens_beside_its_button() {
    opens_beside("rail-tools");
}

#[test]
fn the_menu_of_a_mod_opens_beside_its_button() {
    opens_beside("rail-mod-coins-tab");
}

#[test]
fn the_menu_of_a_shortcut_opens_beside_its_button() {
    opens_beside("rail-shortcut-session:b-tab");
}

#[test]
fn the_menu_of_the_empty_rail_opens_beside_the_button_that_has_the_keyboard_or_at_the_pointer() {
    let mut bench = Bench::new(pinned());
    // the mark of the recap has no menu of its own: Shift+F10 there is the rail's
    menu_key(&mut bench, "rail-recap");
    beside_of(&bench, "rail-void-menu", "rail-recap");
    // from the keyboard the first row is chosen already: Enter opens its pages
    bench.key(Key::Enter);
    assert!(bench.there("rail-page-tools"), "Enter does the first row");
    bench.key(Key::Escape);
    bench.key(Key::Escape);
    assert_eq!(bench.rt.presented_focus_key(), Some("rail-recap"), "the button has the keyboard again");
    bench.menu_at(28.0, 700.0);
    let [left, top, ..] = bench.rt.presented("rail-void-menu").expect("the menu").0;
    assert!((left - 28.0).abs() < 1.0 && (top - 700.0).abs() < 1.0, "{left}, {top}");
}
