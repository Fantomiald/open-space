//! The window of one session, headless: its head, its tabs, the panel beside and what it asks of the server.

use std::sync::mpsc::Receiver;

use atrium_core::net::link::{News, Outbox};
use atrium_core::protocol;
use atrium_core::state::desk::{PanelView, TeamView};
use atrium_core::state::layout::out::OutTarget;
use atrium_core::state::{Change, desk};
use atrium_core::words::{self, t};
use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::{Atrium, app};

struct Desk {
    rt: Runtime<Atrium>,
    sent: Receiver<String>,
}

/// Wide enough for a panel beside the conversation.
const WIDE: f32 = 1720.0;
/// The conversation alone, or the panel alone.
const NARROW: f32 = 980.0;

impl Desk {
    fn new(width: f32) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, None)).headless_runtime((width, 900.0), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        rt.window_focus(true);
        Self { rt, sent }
    }

    /// With these sessions, all shown, the first one with the keyboard.
    fn with(width: f32, sessions: &[Value]) -> Self {
        let mut desk = Self::new(width);
        desk.hears(json!({ "t": "hello", "sessions": sessions, "browserAvailable": true, "preferences": { "language": "en" } }));
        for id in sessions.iter().rev().filter_map(|session| session["id"].as_str()) {
            desk.rt.update(|app, tx| app.show_beside(id, tx));
        }
        desk.draw();
        words::follow(Some("en"));
        desk
    }

    /// The server says `message`, as the link gives it: typed for the state, then as text for the places.
    fn hears(&mut self, message: Value) {
        let text = message.to_string();
        let typed = protocol::parse(&text).expect("a message");
        self.rt.update(|app, tx| {
            app.hear(News::Message(Box::new(typed)), tx);
            app.hear(News::Other(text), tx);
        });
        self.draw();
    }

    fn logs(&mut self, id: &str, events: &[Value]) {
        let events: Vec<Value> = events.iter().enumerate().map(|(at, ev)| json!({ "seq": at + 1, "at": 1, "ev": ev })).collect();
        self.hears(json!({ "t": "log", "sessionId": id, "events": events }));
    }

    fn draw(&mut self) {
        for _ in 0..20 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn there(&self, key: &str) -> bool {
        self.rt.find(key).is_some()
    }

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("{key} is not drawn"))
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
    }

    fn press(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn double_press(&mut self, key: &str) {
        let (x, y) = self.at(key);
        for _ in 0..2 {
            self.rt.pointer_down(x, y);
            self.rt.pointer_up(x, y);
        }
        self.draw();
    }

    fn drag(&mut self, key: &str, by: f32) {
        let (x, y) = self.at(key);
        self.rt.pointer_down(x, y);
        self.rt.pointer_move(x + by / 2.0, y);
        self.rt.pointer_move(x + by, y);
        self.rt.pointer_up(x + by, y);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn view(&self, id: &str) -> PanelView {
        self.rt.state.state.desk.ui().panel(id)
    }

    fn kept(&self, key: &str) -> Option<&Value> {
        self.rt.state.state.desk.kept(key)
    }

    /// What was sent of this type since the last time.
    fn sent(&self, kind: &str) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a message")).filter(|message| message["t"] == kind).collect()
    }

    /// The names of what has this role in the accessibility tree, with whether each is selected.
    fn named(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, names));
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut names);
        names
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(words)
    }
}

fn session(id: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": format!("Session {id}"), "title": null, "state": "wait", "turns": 1, "cwd": "/w", "resumable": true });
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

fn helpers() -> Vec<Value> {
    vec![
        json!({ "k": "start", "text": "Look at it" }),
        json!({ "k": "hire", "id": "one", "type": "general", "name": "Nora", "task": "Read the code", "prompt": "Read" }),
        json!({ "k": "hire", "id": "two", "type": "general", "name": "Check the prices", "task": "", "prompt": "Check" }),
        json!({ "k": "leave", "who": "one", "ok": true }),
        json!({ "k": "say", "who": "chef", "text": "Both are at it." }),
    ]
}

fn changes(id: &str) -> Value {
    json!({ "t": "changes", "sessionId": id, "changes": { "files": [{ "path": "/w/a.ts", "status": "modified", "added": 1402, "removed": 5, "patch": "" }], "added": 1402, "removed": 5, "touched": 1 } })
}

#[test]
fn a_session_has_only_the_tabs_it_can_show() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    let words = &t().focus.tabs;
    let pages = t().session.feed.pages_tab;
    assert_eq!(desk.named("tab"), [words.thread, words.changes, t().session.feed.files_tab, t().session.feed.browser_tab, pages]);
    // no browser on this computer, and a Mac whose apps can be driven
    desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({}))], "browserAvailable": false, "computerSupport": "yes", "preferences": { "language": "en" } }));
    let without = desk.named("tab");
    assert!(!without.contains(&t().session.feed.browser_tab.to_owned()), "{without:?}");
    assert!(without.contains(&t().computer.tab.to_owned()), "{without:?}");
}

#[test]
fn each_tab_shows_its_own_panel_in_place_of_the_conversation() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    assert!(desk.there("s-a/feed"));
    for (tab, view) in [("changes", PanelView::Changes), ("files", PanelView::Files), ("browser", PanelView::Browser), ("pages", PanelView::Pages)] {
        desk.press(&format!("tabs-a-{tab}"));
        assert_eq!(desk.view("a"), view, "{tab}");
        assert!(desk.there(&format!("panel-a-{tab}")), "{tab} has its panel");
        assert!(!desk.there("s-a/feed"), "{tab} is in the place of the conversation");
        assert!(desk.there("s-a/composer/scroll/message"), "the message box stays under {tab}");
    }
    desk.press("tabs-a-thread");
    assert!(desk.there("s-a/feed") && !desk.there("panel-a-pages"));
}

#[test]
fn two_sessions_are_on_two_tabs_at_once() {
    let mut desk = Desk::with(NARROW + 200.0, &[session("a", json!({})), session("b", json!({}))]);
    desk.press("tabs-a-changes");
    desk.press("tabs-b-files");
    assert_eq!((desk.view("a"), desk.view("b")), (PanelView::Changes, PanelView::Files));
    assert!(desk.there("panel-a-changes") && desk.there("panel-b-files"));
    desk.press("tabs-a-thread");
    assert!(desk.there("s-a/feed") && desk.there("panel-b-files"));
}

#[test]
fn with_room_a_panel_opens_beside_only_once_asked_for() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    assert!(desk.there("s-a/feed") && desk.there("tabs-a-thread") && !desk.there("work-a"));
    desk.press("tabs-a-files");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files"));
    assert!(!desk.there("tabs-a-thread"), "the tabs are over the panel");
    desk.press("work-a-browser");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-browser"));
    desk.press("panel-close-a");
    assert!(desk.there("s-a/feed") && desk.there("tabs-a-thread") && !desk.there("work-a"));
    assert_eq!(desk.kept("panelClosed"), None);
}

#[test]
fn a_panel_left_open_at_the_last_start_does_not_open_by_itself_and_its_share_is_found_again() {
    let mut desk = Desk::new(WIDE);
    desk.rt.update(|app, _| app.state.restore([("panelClosed".to_owned(), json!(false)), ("splitShare".to_owned(), json!(0.6))].into()));
    desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({}))], "browserAvailable": true, "preferences": { "language": "en" } }));
    assert!(!desk.there("work-a"));
    desk.press("tabs-a-changes");
    let (whole, work) = (desk.rect("split-box-a"), desk.rect("work-a"));
    assert!(((work[0] - whole[0]) / whole[2] - 0.6).abs() < 0.01, "{whole:?} {work:?}");
}

#[test]
fn a_press_in_a_session_marked_as_unread_goes_back_to_it() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "lastSeq": 5 }))]);
    desk.sent("seen");
    desk.hears(json!({ "t": "session", "session": session("a", json!({ "lastSeq": 5, "seenSeq": 5, "unread": true })) }));
    assert!(desk.sent("seen").is_empty(), "it stays unread, the keyboard in it");
    desk.press("s-a");
    assert_eq!(desk.sent("seen").first(), Some(&json!({ "t": "seen", "sessionId": "a", "seq": 5 })));
}

#[test]
fn the_split_is_dragged_kept_and_put_back_by_a_double_click() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.press("tabs-a-changes");
    let share = |desk: &Desk| {
        let (whole, work) = (desk.rect("split-box-a"), desk.rect("work-a"));
        (work[0] - whole[0]) / whole[2]
    };
    assert!((share(&desk) - 0.5).abs() < 0.01);
    desk.drag("split-a", 100.0);
    let dragged = share(&desk);
    assert!(dragged > 0.55, "{dragged}");
    let kept = desk.kept("splitShare").and_then(Value::as_f64).expect("a share") as f32;
    assert!((kept - dragged).abs() < 0.01, "{kept} {dragged}");
    // neither side gets too narrow to be read
    desk.drag("split-a", 2000.0);
    assert!(desk.rect("work-a")[2] >= 359.0);
    desk.drag("split-a", -2000.0);
    let whole = desk.rect("split-box-a");
    assert!(desk.rect("work-a")[0] - whole[0] >= 379.0);
    desk.double_press("split-a");
    assert!((share(&desk) - 0.5).abs() < 0.01);
    assert_eq!(desk.kept("splitShare"), Some(&Value::Null));
}

#[test]
fn every_action_of_the_head_is_in_its_menu() {
    let mut desk = Desk::with(NARROW + 200.0, &[session("a", json!({ "secrets": ["API_KEY", "TOKEN"] })), session("b", json!({}))]);
    desk.press("more-a-trigger");
    let menu = desk.named("menu-item").join("|");
    let words = &t().session.detail;
    for action in [words.pin, words.rename, words.duplicate, words.search, words.zoom, t().common.out.pop_out, words.keys, words.rest, words.switch_off] {
        assert!(menu.contains(action), "{action}: {menu}");
    }
}

#[test]
fn the_menu_opens_with_a_secondary_click_on_the_head_and_follows_the_session_while_open() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    let (x, y) = desk.at("name-a");
    desk.rt.secondary_down(x, y);
    desk.rt.secondary_up(x, y);
    desk.draw();
    assert!(desk.named("menu-item").iter().any(|name| name.contains(t().session.detail.rest)));
    // it starts to work and gets a title meanwhile: the menu stays, and the head says it
    desk.hears(json!({ "t": "session", "session": session("a", json!({ "state": "work", "title": "Another title" })) }));
    assert!(desk.named("menu-item").iter().any(|name| name.contains(t().session.detail.rest)), "still open");
    assert!(desk.says("Another title"));
    assert!(desk.named("image").contains(&t().session.states.work.to_owned()), "{:?}", desk.named("image"));
    desk.hears(json!({ "t": "session", "session": session("a", json!({ "resting": true })) }));
    assert!(desk.named("menu-item").iter().any(|name| name.contains(t().session.detail.wake)));
}

#[test]
fn a_double_click_on_the_name_renames_and_escape_leaves_it() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.double_press("name-a");
    assert!(desk.there("rename-a"));
    for letter in ["!", "?"] {
        desk.key(Key::Text(letter.into()));
    }
    desk.key(Key::Escape);
    assert!(!desk.there("rename-a") && desk.sent("rename").is_empty());

    desk.double_press("name-a");
    desk.key(Key::Text("!".into()));
    desk.key(Key::Enter);
    let sent = desk.sent("rename");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["name"].as_str().map(|name| name.replace('!', "")), Some("Session a".into()));
    assert!(!desk.there("rename-a"));
    // the same name: nothing to say
    desk.double_press("name-a");
    desk.key(Key::Enter);
    assert!(desk.sent("rename").is_empty() && !desk.there("rename-a"));
}

#[test]
fn a_name_typed_while_the_server_is_away_stays_in_its_field() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.double_press("name-a");
    desk.key(Key::Text("!".into()));
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.key(Key::Enter);
    assert!(desk.there("rename-a"), "it did not leave");
    assert!(!desk.rt.state.state.desk.ui().toasts.is_empty(), "and it is said");
}

#[test]
fn a_double_click_on_the_head_shows_it_alone_then_with_the_others() {
    let mut desk = Desk::with(NARROW + 200.0, &[session("a", json!({})), session("b", json!({}))]);
    let [x, y, w, _] = desk.rect("head-a");
    let twice = |desk: &mut Desk| {
        for _ in 0..2 {
            desk.rt.pointer_down(x + w - 90.0, y + 4.0);
            desk.rt.pointer_up(x + w - 90.0, y + 4.0);
        }
        desk.draw();
    };
    twice(&mut desk);
    assert_eq!(desk.rt.state.state.desk.ui().zoomed.as_deref(), Some("a"));
    desk.press("more-a-trigger");
    assert!(desk.named("menu-item").iter().any(|name| name.contains(t().session.detail.unzoom)));
}

#[test]
fn the_cross_closes_the_window_and_rest_closes_it_too() {
    let mut desk = Desk::with(NARROW + 200.0, &[session("a", json!({})), session("b", json!({}))]);
    desk.press("close-b");
    assert_eq!(desk.rt.state.state.desk.shown(), ["a"]);
    desk.press("more-a-trigger");
    desk.press("rest");
    assert_eq!(desk.sent("rest").len(), 1);
    assert!(desk.rt.state.state.desk.shown().is_empty());
}

#[test]
fn resting_with_work_under_way_and_switching_off_ask_first() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "background": [{ "id": "s1", "description": "watch", "kind": "shell" }] }))]);
    desk.press("more-a-trigger");
    desk.press("rest");
    assert!(desk.sent("rest").is_empty());
    assert!(desk.says(&(t().session.detail.rest_question)("Session a")));
    desk.press("leave-cancel");
    assert!(!desk.there("leave-dialog") && desk.sent("rest").is_empty());

    desk.press("more-a-trigger");
    desk.press("off");
    assert!(desk.says(&(t().session.detail.switch_off_question)("Session a")) && desk.says(t().session.detail.switch_off_text));
    // the server goes: the question stays, the session too
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.press("leave-confirm");
    assert!(desk.there("leave-dialog") && desk.sent("forget").is_empty());
    assert_eq!(desk.rt.state.state.desk.shown(), ["a"]);
    desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({}))], "preferences": { "language": "en" } }));
    assert!(desk.sent("forget").is_empty(), "nothing leaves by itself once the server is back");
    desk.press("leave-confirm");
    assert_eq!(desk.sent("forget"), [json!({ "t": "forget", "sessionId": "a" })]);
    assert!(desk.rt.state.state.desk.shown().is_empty());
}

#[test]
fn switching_off_a_branch_with_work_asks_what_becomes_of_it() {
    let worktree = json!({ "branch": "os/totals", "base": "main", "root": "/w/.t", "mainRoot": "/w", "home": "/w", "status": { "ahead": 2, "dirty": 1, "behind": 0, "files": 1, "head": "abc" } });
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "worktree": worktree }))]);
    let words = &t().branches.switch_off;
    for (choice, stays) in [("merge", true), ("keep", false)] {
        desk.press("more-a-trigger");
        desk.press("off");
        assert!(desk.says(&(words.title)("Session a")));
        desk.press(&format!("switch-off-{choice}"));
        assert_eq!(desk.sent("forget"), [json!({ "t": "forget", "sessionId": "a", "branch": choice })]);
        assert!(!desk.there(&format!("switch-off-{choice}")));
        // merging first: the session stays open until it is merged, to follow it
        assert_eq!(!desk.rt.state.state.desk.shown().is_empty(), stays, "{choice}");
    }
}

#[test]
fn a_question_goes_with_its_session() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({})), session("b", json!({}))]);
    let first = desk.rt.state.state.opened().expect("one").to_owned();
    desk.press(&format!("more-{first}-trigger"));
    desk.press("off");
    assert!(desk.there("leave-dialog"));
    desk.hears(json!({ "t": "forgotten", "sessionId": first }));
    assert!(!desk.there("leave-dialog"));
}

#[test]
fn the_agents_are_behind_one_button_those_at_work_first() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "state": "work" }))]);
    assert!(!desk.there("agents-a-trigger"));
    desk.logs("a", &helpers());
    // passing over it is enough, and it goes once left
    let (x, y) = desk.at("agents-a-trigger");
    desk.rt.pointer_move(x, y);
    desk.draw();
    let first = desk.rect("agents-a-row-two");
    let second = desk.rect("agents-a-row-one");
    assert!(first[1] < second[1], "the one at work first");
    desk.rt.pointer_move(x, y + 500.0);
    desk.draw();
    assert!(!desk.there("agents-a-row-one"));

    desk.press("agents-a-trigger");
    desk.press("agents-a-row-one");
    assert!(!desk.there("agents-a-row-one"), "chosen, the menu closes");
    assert!(desk.there("agent-a-one") && !desk.there("s-a/feed"), "its own thread");
    assert!(desk.says("Nora"));
    desk.press("tabs-a-thread");
    assert!(desk.there("s-a/feed"));
}

#[test]
fn the_agents_menu_opens_and_closes_with_the_keyboard() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.logs("a", &helpers());
    desk.rt.update(|_, tx| tx.focus("agents-a", true));
    desk.draw();
    desk.key(Key::Enter);
    assert!(desk.there("agents-a-row-one"));
    desk.key(Key::Escape);
    assert!(!desk.there("agents-a-row-one"));
}

#[test]
fn beside_a_panel_the_agents_keep_their_button_and_their_thread_a_way_back() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.press("tabs-a-files");
    assert!(!desk.there("agents-a-trigger"));
    desk.logs("a", &helpers());
    desk.press("agents-a-trigger");
    desk.press("agents-a-row-two");
    assert!(desk.there("agent-a-two") && desk.there("panel-a-files"));
    desk.press("agent-back-a");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files"));
}

#[test]
fn the_chips_say_the_changes_the_plan_the_branch_and_the_keys() {
    let worktree = json!({ "branch": "os/totals", "base": "main", "root": "/w/.t", "mainRoot": "/w", "home": "/w" });
    let mut desk = Desk::with(WIDE, &[session("a", json!({ "worktree": worktree, "secrets": ["API_KEY"] }))]);
    desk.logs("a", &[json!({ "k": "plan", "items": [{ "text": "Read", "status": "completed" }, { "text": "Write", "status": "in_progress" }] })]);
    desk.hears(changes("a"));
    assert!(desk.says(&(t().session.changes.line_counts)(1402.0, 5.0)));
    desk.press("chip-a-plan");
    assert!(desk.says("Write"));
    desk.key(Key::Escape);
    desk.press("chip-a-branch");
    assert_eq!(desk.rt.state.state.desk.ui().branches_for.as_ref().map(|(folder, _)| folder.as_str()), Some("/w"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_branches(None, None)));
    desk.draw();
    desk.press("chip-a-keys");
    assert_eq!(desk.rt.state.state.desk.ui().secrets.as_ref().map(|(session, _)| session.as_str()), Some("a"));
}

#[test]
fn with_little_room_the_chips_after_the_first_are_folded() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "secrets": ["API_KEY"] }))]);
    desk.logs("a", &[json!({ "k": "plan", "items": [{ "text": "Read", "status": "completed" }] })]);
    desk.hears(changes("a"));
    assert!(desk.there("chip-a-changes") && !desk.there("chip-a-keys"));
    desk.press("chip-a-more");
    assert!(desk.there("chip-a-keys") && desk.there("chip-a-plan"));
    desk.press("chip-a-keys");
    assert_eq!(desk.rt.state.state.desk.ui().secrets.as_ref().map(|(session, _)| session.as_str()), Some("a"));
}

#[test]
fn the_changes_chip_opens_the_changes_then_the_conversation() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.hears(changes("a"));
    desk.press("chip-a-changes");
    assert_eq!(desk.view("a"), PanelView::Changes);
    desk.press("chip-a-changes");
    assert_eq!(desk.view("a"), PanelView::Thread);
}

#[test]
fn a_window_asks_what_changed_as_it_opens_after_each_turn_and_after_a_cut() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    assert_eq!(desk.sent("changes"), [json!({ "t": "changes", "sessionId": "a" })]);
    desk.hears(json!({ "t": "session", "session": session("a", json!({ "title": "Named" })) }));
    assert!(desk.sent("changes").is_empty(), "nothing it asks about moved");
    desk.hears(json!({ "t": "session", "session": session("a", json!({ "turns": 2 })) }));
    assert_eq!(desk.sent("changes").len(), 1);
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.draw();
    assert!(desk.sent("changes").is_empty());
    desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({ "turns": 2 }))], "preferences": { "language": "en" } }));
    assert_eq!(desk.sent("changes").len(), 1);
}

#[test]
fn a_page_the_session_publishes_opens_beside_and_those_already_there_do_not() {
    let user = |n: u32| json!({ "k": "start", "text": format!("See https://claude.ai/code/artifact/0000000{n}-0000-4000-8000-000000000000") });
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.logs("a", &[user(1)]);
    assert_eq!(desk.view("a"), PanelView::Thread, "it was there when the thread loaded");
    desk.hears(json!({ "t": "ev", "sessionId": "a", "seq": 2, "at": 2, "ev": user(2) }));
    assert_eq!(desk.view("a"), PanelView::Thread, "no panel opens by itself");
    desk.press("tabs-a-files");
    desk.hears(json!({ "t": "ev", "sessionId": "a", "seq": 3, "at": 3, "ev": user(3) }));
    assert_eq!(desk.view("a"), PanelView::Pages);
    assert!(desk.there("panel-a-pages"));
}

fn team(member: &str) -> Value {
    json!({ "team": { "runId": "run1", "teamId": "team1", "name": "Flow", "member": member } })
}

#[test]
fn an_agent_of_a_pipeline_has_its_flow_and_goes_back_to_its_group() {
    let mut desk = Desk::with(NARROW, &[session("m", team("m1"))]);
    assert!(!desk.named("tab").contains(&t().session.feed.flow_tab.to_owned()), "its run is over: a session as any other");
    desk.hears(json!({ "t": "teams", "state": { "teams": [], "runs": [{ "id": "run1", "teamId": "team1", "teamName": "Flow", "at": 1, "task": "Work", "leadSessionId": "m", "members": [] }] } }));
    // together first: the room draws the whole window
    assert!(desk.there("room-m") && !desk.there("head-m"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.team_tab("run1", "m", Some("m"), "m")));
    desk.draw();
    assert!(desk.there("head-m"));
    desk.press("tabs-m-flow");
    assert!(desk.there("panel-m-flow"));
    desk.press("close-m");
    assert_eq!(desk.rt.state.state.desk.ui().team_view("run1"), TeamView::Salon);
    assert!(desk.there("room-m"), "the window stays, with the group in it");
}

#[test]
fn taking_it_out_is_asked_of_the_windows() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    let (_, effects) = desk.rt.state.state.act(|desk| desk.pop_out(&OutTarget::Session { session_id: "a".into() }));
    assert_eq!(effects.changes, [Change::Desk(desk::Change::PopOut("session:a".into()))]);
    desk.press("more-a-trigger");
    assert!(desk.there("pop-out"));
}

#[test]
fn an_error_an_untrusted_folder_and_the_work_under_way_are_said_in_the_head() {
    let desk = Desk::with(NARROW, &[session("a", json!({ "error": "The process stopped", "untrusted": true, "state": "work" }))]);
    assert!(desk.says("The process stopped"));
    assert!(desk.named("image").contains(&t().session.detail.untrusted.to_owned()));
    assert!(desk.named("image").contains(&t().session.states.work.to_owned()));
}

#[test]
fn a_session_gone_while_its_window_is_open_leaves_nothing_behind() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.double_press("name-a");
    desk.hears(json!({ "t": "forgotten", "sessionId": "a" }));
    assert!(!desk.there("head-a"));
    assert!(desk.rt.state.session_window.windows.is_empty());
}
