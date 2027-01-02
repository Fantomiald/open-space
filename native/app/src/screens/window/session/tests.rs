//! The window of one session, headless: its head, its tools, the panel beside and what it asks of the server.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::{PanelView, TeamView};
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::state::{Change, desk};
use snowkite_core::words::{self, t};

use crate::{Snowkite, app};

struct Desk {
    rt: Runtime<Snowkite>,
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
        let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime((width, 900.0), Env { system_dark: true, scale: 1.0 });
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

    /// Picks a tool in the list of the head.
    fn tool(&mut self, id: &str, tool: &str) {
        self.press(&format!("tools-{id}"));
        self.press(&format!("tools-{id}-row-{tool}"));
    }

    fn middle_press(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.button_down(x, y, PointerButton::Middle);
        self.rt.button_up(x, y, PointerButton::Middle);
        self.draw();
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt.update(move |_, tx| tx.focus(key, true));
        self.draw();
    }

    /// The tabs over the panel, in order.
    fn tabs(&self) -> Vec<String> {
        fn walk(node: &Value, inside: bool, names: &mut Vec<String>) {
            let inside = inside || node["role"] == "tab-list" && node["name"] == t().focus.panel_tabs;
            if inside && node["role"] == "tab" {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, inside, names));
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), false, &mut names);
        names
    }

    /// Points at a tab: its cross comes, and is pressed.
    fn close_tab(&mut self, id: &str, tool: &str) {
        let (x, y) = self.at(&format!("work-{id}-{tool}"));
        self.rt.pointer_move(x, y);
        self.draw();
        self.press(&format!("work-{id}-{tool}-close"));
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

/// The rows of the list of the tools, by the name of their key.
fn tools(desk: &mut Desk, id: &str) -> Vec<&'static str> {
    const ALL: [&str; 10] = ["changes", "files", "browser-0", "browser-1", "browser-98", "browser-99", "simulator", "computer", "pages", "flow"];
    desk.press(&format!("tools-{id}"));
    let rows = ALL.into_iter().filter(|tool| desk.there(&format!("tools-{id}-row-{tool}"))).collect();
    desk.key(Key::Escape);
    rows
}

#[test]
fn a_session_has_only_the_tools_it_can_show() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    assert_eq!(tools(&mut desk, "a"), ["changes", "files", "browser-0"]);
    // its head has a button for what it changed: the list has the rest
    desk.hears(changes("a"));
    assert_eq!(tools(&mut desk, "a"), ["files", "browser-0"]);
    // a page it published, no browser on this computer, a Mac whose apps can be driven, an iOS app in its folder
    desk.logs("a", &[json!({ "k": "start", "text": "See https://claude.ai/code/artifact/00000001-0000-4000-8000-000000000000" })]);
    let hello = json!({ "t": "hello", "sessions": [session("a", json!({}))], "browserAvailable": false, "computerSupport": "yes", "iosFolders": ["/w"], "preferences": { "language": "en" } });
    desk.hears(hello);
    assert_eq!(tools(&mut desk, "a"), ["files", "simulator", "computer", "pages"]);
}

#[test]
fn without_room_a_tool_takes_the_place_of_the_conversation_and_chat_leads_back() {
    let mut desk = Desk::with(NARROW - 200.0, &[session("a", json!({}))]);
    assert!(desk.there("s-a/feed") && desk.tabs().is_empty());
    for (tool, panel, view) in [("changes", "changes", PanelView::Changes), ("files", "files", PanelView::Files), ("browser-0", "browser", PanelView::Browser)] {
        desk.tool("a", tool);
        assert_eq!(desk.view("a"), view, "{tool}");
        assert!(desk.there(&format!("panel-a-{panel}")) && !desk.there("s-a/feed"), "{tool} is in the place of the conversation");
        assert!(desk.there("s-a/composer/scroll/message"), "the message box stays under {tool}");
        assert!(!desk.there("panel-close-a") && !desk.there("panel-expand-a"), "there is nothing beside");
        desk.press("panel-back-a");
        assert!(desk.there("s-a/feed") && !desk.there(&format!("panel-a-{panel}")));
    }
    assert!(desk.says(t().focus.tools));
}

#[test]
fn two_sessions_show_two_tools_at_once() {
    let mut desk = Desk::with(NARROW + 200.0, &[session("a", json!({})), session("b", json!({}))]);
    desk.tool("a", "changes");
    desk.tool("b", "files");
    assert_eq!((desk.view("a"), desk.view("b")), (PanelView::Changes, PanelView::Files));
    assert!(desk.there("panel-a-changes") && desk.there("panel-b-files"));
    desk.press("panel-back-a");
    assert!(desk.there("s-a/feed") && desk.there("panel-b-files"));
}

#[test]
fn with_room_a_tool_opens_beside_and_the_last_one_closed_leaves_the_conversation_alone() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    assert!(desk.there("s-a/feed") && !desk.there("work-a"));
    desk.tool("a", "changes");
    desk.tool("a", "files");
    let words = &t().focus.tabs;
    assert_eq!(desk.tabs(), [words.changes, words.files]);
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files") && !desk.there("panel-back-a"));
    desk.press("work-a-changes");
    assert!(desk.there("panel-a-changes"));
    // one behind closes alone, the one shown gives way to the other
    desk.close_tab("a", "changes");
    assert_eq!((desk.tabs(), desk.view("a")), (vec![words.files.to_owned()], PanelView::Files));
    desk.close_tab("a", "files");
    assert!(desk.there("s-a/feed") && !desk.there("work-a"));
    assert_eq!(desk.view("a"), PanelView::Thread);
}

#[test]
fn the_cross_of_the_panel_keeps_its_tabs_for_the_next_time_and_so_does_a_window_closed() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.tool("a", "changes");
    desk.tool("a", "files");
    desk.press("panel-close-a");
    assert!(!desk.there("work-a"));
    desk.press("close-a");
    desk.rt.update(|app, tx| app.show_beside("a", tx));
    desk.draw();
    assert!(!desk.there("work-a"), "nothing opens by itself");
    desk.tool("a", "browser-0");
    let words = &t().focus.tabs;
    assert_eq!(desk.tabs(), [words.changes, words.files, words.browser]);
    desk.middle_press("work-a-files");
    assert_eq!(desk.tabs(), [words.changes, words.browser]);
}

#[test]
fn the_other_tools_wait_behind_the_plus() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.tool("a", "files");
    desk.press("add-tab-a-trigger");
    let words = &t().focus.tabs;
    let browser = &t().session.browser;
    assert_eq!(desk.named("menu-item"), [words.changes, words.browser, t().focus.shared_browser, browser.chrome]);
    desk.press("browser-99");
    assert_eq!(desk.tabs(), [words.files, t().focus.shared_browser]);
    assert_eq!(desk.view("a"), PanelView::Browser);
    assert_eq!(desk.rt.state.state.desk.ui().lanes.get("a"), Some(&99));
    // each browser has its own tab
    desk.press("add-tab-a-trigger");
    desk.press("browser-0");
    assert_eq!(desk.tabs(), [words.files, words.browser, t().focus.shared_browser]);
    assert_eq!(desk.rt.state.state.desk.ui().lanes.get("a"), Some(&0));
}

#[test]
fn a_tab_there_is_no_room_for_waits_behind_the_plus_and_the_one_shown_is_always_there() {
    let all = ["changes", "files", "browser-0", "browser-98", "browser-99", "computer"];
    for (width, fewest, most) in [(1440.0, 3, 5), (1200.0, 2, 4), (900.0, 6, 6), (600.0, 5, 6)] {
        let mut desk = Desk::new(width);
        desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({}))], "browserAvailable": true, "computerSupport": "yes", "preferences": { "language": "en" } }));
        words::follow(Some("en"));
        desk.rt.update(|app, _| all.iter().for_each(|tool| app.state.workspace.left_off.open_tool("a", tool)));
        for tool in all {
            desk.rt.update(|app, tx| {
                let lane = tool.strip_prefix("browser-").map(|lane| lane.parse().expect("a lane"));
                app.act(tx, |desk| {
                    desk.show_lane("a", lane.unwrap_or(0));
                    let view = if lane.is_some() { PanelView::Browser } else { PanelView::Changes };
                    desk.set_panel(
                        "a",
                        match tool {
                            "files" => PanelView::Files,
                            "computer" => PanelView::Computer,
                            _ => view,
                        },
                    );
                });
            });
            desk.draw();
            let drawn: Vec<&str> = all.into_iter().filter(|each| desk.there(&format!("work-a-{each}"))).collect();
            assert!(drawn.contains(&tool), "{width}: {tool} is shown, {drawn:?}");
            assert!((fewest..=most).contains(&drawn.len()), "{width}: {drawn:?}");
            // each is inside the panel, and none is lost
            let work = desk.rect("work-a");
            for each in &drawn {
                let tab = desk.rect(&format!("work-a-{each}"));
                assert!(tab[0] >= work[0] && tab[0] + tab[2] <= work[0] + work[2] - 30.0, "{width}: {each} {tab:?} in {work:?}");
            }
            if drawn.len() < all.len() {
                desk.press("add-tab-a-trigger");
                assert_eq!(desk.named("menu-item").len() + drawn.len(), all.len(), "{width}: {tool}");
                desk.key(Key::Escape);
            } else {
                assert!(!desk.there("add-tab-a-trigger"), "{width}: nothing waits");
            }
        }
    }
}

#[test]
fn a_tool_is_expanded_over_the_conversation_and_put_back() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.tool("a", "files");
    desk.press("panel-expand-a");
    assert!(!desk.there("s-a/feed") && desk.there("panel-a-files") && desk.there("panel-back-a") && !desk.there("panel-close-a"));
    assert!(desk.says(t().focus.panel_reduce));
    desk.press("panel-expand-a");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files"));
    // left by Chat, it is beside again the next time
    desk.press("panel-expand-a");
    desk.press("panel-back-a");
    assert!(desk.there("s-a/feed") && !desk.there("work-a"));
    desk.tool("a", "files");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files"));
}

#[test]
fn among_several_expanding_a_tool_shows_its_session_alone() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({})), session("b", json!({}))]);
    desk.tool("a", "files");
    desk.press("panel-expand-a");
    assert_eq!(desk.rt.state.state.desk.ui().zoomed.as_deref(), Some("a"));
    desk.press("panel-expand-a");
    assert_eq!(desk.rt.state.state.desk.ui().zoomed, None);
}

#[test]
fn the_tabs_are_walked_with_the_arrows_and_opened_and_closed_by_the_keyboard() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.tool("a", "changes");
    desk.tool("a", "files");
    desk.focus("work-a-files");
    desk.key(Key::Right);
    desk.key(Key::Enter);
    assert_eq!(desk.view("a"), PanelView::Changes, "after the last one comes the first");
    desk.key(Key::End);
    desk.key(Key::Enter);
    assert_eq!(desk.view("a"), PanelView::Files);
    desk.key(Key::Tab);
    desk.key(Key::Enter);
    assert_eq!(desk.tabs().len(), 1, "a tab has its cross after it");
    // the list of the head too
    desk.focus("tools-a");
    desk.key(Key::Enter);
    assert!(desk.there("tools-a-row-files"));
    desk.key(Key::Escape);
    assert!(!desk.there("tools-a-row-files"));
}

fn file(path: &str, mine: bool, added: u64, removed: u64) -> Value {
    json!({ "path": path, "status": "modified", "added": added, "removed": removed, "mine": mine })
}

#[test]
fn the_button_of_git_says_what_the_session_changed_and_opens_its_panel() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    assert!(!desk.there("head-git-a"), "nothing changed");
    desk.hears(changes("a"));
    assert!(desk.named("button").contains(&(t().focus.git_open)(1.0, 1402.0, 5.0)), "{:?}", desk.named("button"));
    assert_eq!(desk.view("a"), PanelView::Thread, "the panel never opens by itself");
    desk.press("head-git-a");
    assert_eq!(desk.view("a"), PanelView::Changes);
    assert!(desk.named("button").contains(&t().focus.git_close.to_owned()));
    desk.press("head-git-a");
    assert!(!desk.there("work-a"));
    // once its repositories are known, what it changed itself in them
    let repo = |files: Value| json!({ "t": "git", "sessionId": "a", "state": { "repos": [{ "root": "/w", "name": "w", "files": files }] } });
    desk.hears(repo(json!([file("a.ts", true, 3, 1), file("b.ts", false, 50, 50), file("c.ts", true, 4, 0)])));
    assert!(desk.named("button").contains(&(t().focus.git_open)(2.0, 7.0, 1.0)));
    desk.hears(repo(json!([file("b.ts", false, 50, 50)])));
    assert!(!desk.there("head-git-a"));
}

#[test]
fn the_button_of_the_tools_says_who_is_at_work_and_who_asks() {
    let hello = json!({ "t": "hello", "sessions": [session("a", json!({ "state": "work", "subagents": [{ "id": "s", "type": "browser-tester-1" }] }))], "browserAvailable": true, "computerSupport": "yes", "preferences": { "language": "en" } });
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.hears(hello);
    let named = |desk: &Desk, words: &str| desk.named("button").iter().any(|name| name == words);
    let tools = t().focus.tools;
    assert!(named(&desk, tools) && !desk.there("tools-a-dot"));
    // its browser is on a page, and a tester's browser runs
    let page = |url: &str| json!({ "tabs": [{ "id": "t1", "url": url, "title": "A page" }], "active": "t1" });
    desk.hears(json!({ "t": "browser", "sessionId": "a", "lane": 0, "browser": page("https://www.example.com/shop/") }));
    desk.hears(json!({ "t": "browser", "sessionId": "a", "lane": 1, "browser": page("about:blank") }));
    desk.press("tools-a");
    assert!(named(&desk, &format!("{}, example.com/shop", t().focus.tabs.browser)), "{:?}", desk.named("button"));
    assert!(named(&desk, &format!("{}, {}", (t().session.browser.tester)(1.0), t().focus.card_acts)), "{:?}", desk.named("button"));
    desk.key(Key::Escape);
    // its agent is at work in its own
    desk.logs("a", &[json!({ "k": "start", "text": "Look" }), json!({ "k": "act", "who": "chef", "id": "1", "tool": "mcp__playwright__browser_click", "verb": "", "detail": "" })]);
    assert!(named(&desk, &format!("{tools}: {}, {}", t().focus.tabs.browser, t().focus.agent_here)), "{:?}", desk.named("button"));
    assert!(desk.there("tools-a-dot"));
    // the Mac's apps ask for something: that comes first
    desk.hears(json!({ "t": "computer", "sessionId": "a", "computer": { "on": true, "card": { "id": "c", "app": { "bundleId": "com.example", "name": "Notes" } } } }));
    assert!(named(&desk, &format!("{tools}: {}, {}", t().computer.tab, t().focus.agent_asks)), "{:?}", desk.named("button"));
}

#[test]
fn the_agents_are_behind_one_button_those_at_work_first() {
    let mut desk = Desk::with(NARROW - 200.0, &[session("a", json!({ "state": "work" }))]);
    assert!(!desk.there("agents-a"));
    desk.logs("a", &helpers());
    assert!(desk.named("button").contains(&(t().session.feed.agents_title)(1.0, 2.0)));
    desk.press("agents-a");
    let (first, second) = (desk.rect("agents-a-row-two"), desk.rect("agents-a-row-one"));
    assert!(first[1] < second[1], "the one at work first");
    // named by what it does, or by its name without a task
    let feed = &t().session.feed;
    let rows = desk.named("button");
    assert!(rows.contains(&format!("Read the code, {}", feed.subagent_status.done)) && rows.contains(&format!("Check the prices, {}", feed.subagent_status.working)), "{rows:?}");
    desk.press("agents-a-row-one");
    assert!(!desk.there("agents-a-row-one"), "chosen, the list closes");
    assert!(desk.there("agent-a-one") && !desk.there("s-a/feed"), "its own thread");
    desk.press("agent-back-a");
    assert!(desk.there("s-a/feed"));
    // over a tool that took the place of the conversation, it leaves it
    desk.tool("a", "files");
    desk.press("agents-a");
    desk.press("agents-a-row-two");
    assert!(desk.there("agent-a-two") && !desk.there("panel-a-files"));
}

#[test]
fn beside_a_tool_the_thread_of_an_agent_takes_the_place_of_the_conversation() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.tool("a", "files");
    desk.logs("a", &helpers());
    desk.press("agents-a");
    desk.press("agents-a-row-two");
    assert!(desk.there("agent-a-two") && desk.there("panel-a-files"));
    desk.press("agent-back-a");
    assert!(desk.there("s-a/feed") && desk.there("panel-a-files"));
}

#[test]
fn the_chips_say_the_branch_and_the_keys_and_no_longer_the_plan() {
    let worktree = json!({ "branch": "os/totals", "base": "main", "root": "/w/.t", "mainRoot": "/w", "home": "/w" });
    let mut desk = Desk::with(WIDE, &[session("a", json!({ "worktree": worktree, "secrets": ["API_KEY"] }))]);
    desk.logs("a", &[json!({ "k": "plan", "items": [{ "text": "Read", "status": "completed" }, { "text": "Write", "status": "in_progress" }] })]);
    desk.hears(changes("a"));
    assert!(!desk.there("chip-a-plan") && !desk.there("chip-a-changes"));
    desk.press("chip-a-branch");
    assert_eq!(desk.rt.state.state.desk.ui().branches_for.as_ref().map(|(folder, _)| folder.as_str()), Some("/w"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_branches(None, None)));
    desk.draw();
    desk.press("chip-a-keys");
    assert_eq!(desk.rt.state.state.desk.ui().secrets.as_ref().map(|(session, _)| session.as_str()), Some("a"));
}

#[test]
fn with_little_room_the_chips_after_the_first_are_folded() {
    let ticket = json!({ "key": "SHOP-12", "title": "Totals", "url": "https://tickets.example.test/SHOP-12" });
    let background = json!([{ "id": "s1", "description": "watch", "kind": "shell" }]);
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "ticket": ticket, "secrets": ["API_KEY"], "background": background }))]);
    assert!(desk.there("chip-a-ticket") && !desk.there("chip-a-keys"));
    desk.press("chip-a-more");
    assert!(desk.there("chip-a-keys"));
    desk.press("chip-a-keys");
    assert_eq!(desk.rt.state.state.desk.ui().secrets.as_ref().map(|(session, _)| session.as_str()), Some("a"));
}

#[test]
fn the_head_keeps_its_name_and_its_buttons_however_narrow() {
    let tags = json!({ "tags": ["billing"], "secrets": ["API_KEY"] });
    for width in [1440.0, 900.0, 600.0, 400.0] {
        let mut desk = Desk::with(width, &[session("a", tags.clone())]);
        desk.logs("a", &helpers());
        desk.hears(changes("a"));
        let head = desk.rect("head-a");
        assert_eq!(desk.there("tags-a-add"), width != 400.0, "{width}: the tags, and the button that adds one, while there is room");
        assert_eq!(desk.there("head-git-a"), width != 400.0, "{width}: Git is in the head while there is room");
        let git = (width != 400.0).then_some("head-git-a");
        for key in git.into_iter().chain(["name-a", "agents-a", "tools-a", "more-a-trigger", "close-a", "chip-a-keys"]) {
            let [x, y, w, h] = desk.rect(key);
            assert!((y + h / 2.0 - (desk.rect("name-a")[1] + desk.rect("name-a")[3] / 2.0)).abs() < 2.0, "{width}: {key} is on the line of the name");
            assert!(
                w > 10.0 && x >= head[0] && x + w <= head[0] + head[2] + 0.5 && y >= head[1] && y + h <= head[1] + head[3] + 0.5,
                "{width}: {key} {:?} in {head:?}",
                [x, y, w, h]
            );
        }
    }
}

#[test]
fn a_cut_leaves_the_tools_as_they_were_and_a_session_gone_takes_its_list_with_it() {
    let hello = |sessions: Value| json!({ "t": "hello", "sessions": sessions, "browserAvailable": true, "preferences": { "language": "en" } });
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    desk.hears(changes("a"));
    desk.tool("a", "files");
    desk.press("head-git-a");
    desk.press("tools-a");
    desk.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.draw();
    assert_eq!(desk.view("a"), PanelView::Changes);
    desk.press("tools-a-row-browser-0");
    assert_eq!(desk.view("a"), PanelView::Browser, "what is only shown does not wait for the server");
    let words = &t().focus.tabs;
    assert_eq!(desk.tabs(), [&format!("{}, 1", words.changes), words.files, words.browser]);
    desk.hears(hello(json!([session("a", json!({}))])));
    assert_eq!((desk.tabs().len(), desk.view("a")), (3, PanelView::Browser));
    // the server starts again without it, its list open
    desk.press("tools-a");
    desk.hears(hello(json!([session("b", json!({}))])));
    assert!(!desk.there("tools-a-row-files") && desk.rt.state.session_window.open.is_none());
    assert!(desk.rt.state.session_window.changes.is_empty());
}

#[test]
fn a_simulator_that_goes_gives_way_to_the_conversation() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({}))]);
    let told = |simulator: Value| json!({ "t": "simulator", "sessionId": "a", "simulator": simulator });
    desk.hears(told(json!({ "udid": "u", "name": "Phone", "phase": "live", "act": "touch" })));
    assert!(desk.there("tools-a-dot"), "its agent is at work there");
    desk.tool("a", "simulator");
    desk.press("panel-expand-a");
    assert!(desk.there("panel-a-simulator") && !desk.there("s-a/feed"));
    desk.hears(told(Value::Null));
    assert!(desk.there("s-a/feed") && !desk.there("work-a"));
    desk.tool("a", "files");
    assert!(desk.there("s-a/feed"), "no longer expanded");
}

#[test]
fn what_moved_in_its_repositories_is_asked_again() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.sent("changes");
    desk.hears(json!({ "t": "gitStale", "sessionId": "a" }));
    assert_eq!(desk.sent("changes").len(), 1);
}

#[test]
fn a_panel_left_open_at_the_last_start_does_not_open_by_itself_and_its_share_is_found_again() {
    let mut desk = Desk::new(WIDE);
    desk.rt.update(|app, _| app.state.restore([("panelClosed".to_owned(), json!(false)), ("splitShare".to_owned(), json!(0.6))].into()));
    desk.hears(json!({ "t": "hello", "sessions": [session("a", json!({}))], "browserAvailable": true, "preferences": { "language": "en" } }));
    assert!(!desk.there("work-a"));
    desk.tool("a", "changes");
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
    desk.tool("a", "changes");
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
    assert!(desk.there("tools-a-dot"), "the button of the tools says it");
    desk.press("tools-a");
    assert!(!desk.there("tools-a-dot"), "seen");
    desk.press("tools-a-row-files");
    desk.hears(json!({ "t": "ev", "sessionId": "a", "seq": 3, "at": 3, "ev": user(3) }));
    assert_eq!(desk.view("a"), PanelView::Pages);
    assert!(desk.there("panel-a-pages") && !desk.there("tools-a-dot"));
}

fn team(member: &str) -> Value {
    json!({ "team": { "runId": "run1", "teamId": "team1", "name": "Flow", "member": member } })
}

#[test]
fn an_agent_of_a_pipeline_has_its_flow_and_goes_back_to_its_group() {
    let mut desk = Desk::with(NARROW, &[session("m", team("m1"))]);
    desk.press("tools-m");
    assert!(!desk.there("tools-m-row-flow"), "its run is over: a session as any other");
    desk.key(Key::Escape);
    desk.hears(json!({ "t": "teams", "state": { "teams": [], "runs": [{ "id": "run1", "teamId": "team1", "teamName": "Flow", "at": 1, "task": "Work", "leadSessionId": "m", "members": [] }] } }));
    // together first: the room draws the whole window
    assert!(desk.there("room-m") && !desk.there("head-m"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.team_tab("run1", "m", Some("m"), "m")));
    desk.draw();
    assert!(desk.there("head-m"));
    desk.tool("m", "flow");
    assert!(desk.there("panel-m-flow"));
    // it stays in the tabs, whatever is opened after it
    desk.press("add-tab-m-trigger");
    desk.press("files");
    assert_eq!(desk.tabs(), [t().focus.tabs.files, t().focus.tabs.flow]);
    assert!(!desk.there("work-m-flow-close") && desk.there("work-m-files-close"));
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

#[test]
fn the_repositories_are_asked_for_while_there_is_room_for_a_panel() {
    let mut wide = Desk::with(WIDE, &[session("a", json!({}))]);
    assert_eq!(wide.sent("git"), [json!({ "t": "git", "sessionId": "a" })]);
    wide.draw();
    assert!(wide.sent("git").is_empty(), "nothing moved");
    let mut narrow = Desk::with(NARROW, &[session("a", json!({}))]);
    assert!(narrow.sent("git").is_empty());
    narrow.tool("a", "changes");
    assert_eq!(narrow.sent("git").len(), 1, "its panel is open");
}

/// Three side by side on a laptop's window: the one with the keyboard, one that works, one that waits for an answer.
fn three_beside() -> Desk {
    let ask = json!({ "requestId": "r1", "tool": "Bash", "input": { "command": "npm test" }, "title": "Bash" });
    let sessions = [
        session("a", json!({ "title": "Export the invoices", "state": "work" })),
        session("b", json!({ "title": "Tidy the settings", "state": "work" })),
        session("c", json!({ "title": "Move the pictures", "state": "perm", "permissions": [ask] })),
    ];
    Desk::with(1440.0, &sessions)
}

#[test]
fn beside_others_a_session_that_waits_keeps_its_title_and_one_behind_steps_back() {
    let desk = three_beside();
    let c = desk.rt.state.look.theme.colors;
    let titled = |id: &str| {
        let all = desk.rt.elements();
        let prefix = format!("title-{id}");
        let name = all.iter().find(|one| one.text.is_some() && one.path.contains(&prefix)).unwrap_or_else(|| panic!("no title of {id}"));
        (name.text_color.expect("a colour"), name.opacity)
    };
    assert_eq!(titled("a"), (c.text, 1.0), "it has the keyboard");
    assert_eq!(titled("b"), (c.text_muted, 1.0));
    assert_eq!(titled("c"), (c.text, 1.0), "it waits for an answer");
}

#[test]
fn with_three_sessions_open_stop_is_whole() {
    let desk = three_beside();
    let all = desk.rt.elements();
    let stops: Vec<_> = all.iter().filter(|one| one.role == "button" && one.accessible_name.as_deref() == Some(t().session.detail.interrupt)).collect();
    assert!(stops.len() >= 2, "{:?}", all.iter().filter(|one| one.role == "button").map(|one| &one.accessible_name).collect::<Vec<_>>());
    for stop in stops {
        for (seen, whole) in stop.visible.iter().zip(stop.rect) {
            assert!((seen - whole).abs() < 0.5, "cut: {:?} of {:?}", stop.visible, stop.rect);
        }
    }
}

#[test]
fn the_button_that_adds_a_tag_waits_for_the_pointer_on_the_head_once_there_are_tags() {
    let opacity = |desk: &Desk| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("tags-a-add")).map(|one| one.layer_opacity * one.opacity).expect("the button");
    // without a tag it says that there may be one
    let desk = Desk::with(WIDE, &[session("a", json!({}))]);
    assert!(opacity(&desk) > 0.5, "{}", opacity(&desk));
    let mut desk = Desk::with(WIDE, &[session("a", json!({ "tags": ["billing"] }))]);
    desk.rt.pointer_move(1.0, 800.0);
    desk.draw();
    assert!(opacity(&desk) < 0.05, "{}", opacity(&desk));
    let (x, y) = desk.at("name-a");
    desk.rt.pointer_move(x, y);
    desk.draw();
    assert!(opacity(&desk) > 0.5, "over the head: {}", opacity(&desk));
    desk.rt.pointer_move(1.0, 800.0);
    desk.draw();
    desk.focus("tags-a-add");
    assert!(opacity(&desk) > 0.5, "from the keyboard: {}", opacity(&desk));
}

#[test]
fn the_commands_of_the_project_are_offered_with_the_tools_and_run_when_pressed() {
    let mut desk = Desk::with(1400.0, &[session("a", json!({}))]);
    desk.press("tools-a");
    assert!(desk.sent("projectCommands").is_empty(), "no terminal, nothing to run in");
    desk.key(Key::Escape);
    desk.hears(json!({ "t": "terminalTabs", "available": true, "tabs": [] }));
    desk.press("tools-a");
    assert_eq!(desk.sent("projectCommands"), [json!({ "t": "projectCommands", "sessionId": "a" })]);
    let dev = json!({ "name": "dev", "command": "npm run dev" });
    desk.hears(json!({ "t": "projectCommands", "sessionId": "a", "commands": [dev] }));
    assert!(desk.says("npm run dev") && desk.says(t().focus.run) && desk.sent("terminalOpen").is_empty());
    desk.press("tools-a-run-dev");
    assert_eq!(desk.sent("terminalOpen")[0]["run"], dev);
    desk.hears(json!({ "t": "terminalTabs", "available": true, "tabs": [{ "id": "t1", "sessionId": "a", "title": "dev", "run": "dev" }] }));
    desk.press("tools-a");
    assert!(desk.says(&format!("dev, {}", t().focus.runs)));
}

#[test]
fn what_always_allows_is_listed_and_taken_back() {
    let rule = "Bash(echo \\(1\\))";
    let mut desk = Desk::with(NARROW, &[session("a", json!({ "alwaysAllowed": [rule] }))]);
    desk.press("more-a-trigger");
    desk.press("allowed");
    assert!(desk.says("Bash(echo (1))"), "without what escapes it");
    desk.press("allowed-off-0");
    assert_eq!(desk.sent("forgetAllowed"), [json!({ "t": "forgetAllowed", "sessionId": "a", "rule": rule })]);
}

#[test]
fn nothing_always_allowed_has_no_line_in_the_menu() {
    let mut desk = Desk::with(NARROW, &[session("a", json!({}))]);
    desk.press("more-a-trigger");
    assert!(!desk.there("allowed"));
}

#[test]
fn the_card_over_the_box_is_one_with_it() {
    let ask = json!({ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": false });
    let queued = json!([{ "id": "q", "text": "And the tests." }]);
    let desk = Desk::with(NARROW, &[session("a", json!({ "state": "perm", "permissions": [ask], "queued": queued }))]);
    let (asked, field) = (desk.rect("dock-asked"), desk.rect("message"));
    assert!(asked[1] + asked[3] <= field[1]);
    assert!(asked[0] <= field[0] && asked[0] + asked[2] >= field[0] + field[2], "as wide as the box: no corner of its own");
}

#[test]
fn the_shortcuts_go_from_a_session_to_the_next_and_to_its_panels() {
    let mut desk = Desk::with(WIDE, &[session("a", json!({})), session("b", json!({}))]);
    let keys = |desk: &mut Desk, letter: char| {
        desk.rt.key(KeyEvent { key: Key::Command(letter), mods: Mods { shift: true, ..Mods::CMD } });
        desk.draw();
    };
    let first = desk.rt.state.state.opened().map(str::to_owned);
    keys(&mut desk, 'j');
    let after = desk.rt.state.state.opened().map(str::to_owned);
    keys(&mut desk, 'l');
    let back = desk.rt.state.state.opened().map(str::to_owned);
    assert!(after != first && back == first, "{first:?} {after:?} {back:?}");
    let id = back.expect("a session");
    keys(&mut desk, 'g');
    assert_eq!(desk.view(&id), PanelView::Changes);
    keys(&mut desk, 'g');
    assert_eq!(desk.view(&id), PanelView::Thread);
}

/// A window in which a session in tabs has two lines.
const TWO_LINE_DESK: f32 = 975.0;

/// In tabs, what is under the bar comes only when the session says something of itself.
fn in_tabs(width: f32, more: Value) -> Desk {
    let mut desk = Desk::new(width);
    desk.hears(json!({ "t": "hello", "sessions": [session("a", more)], "preferences": { "language": "en", "sessionLayout": "tabs" } }));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_tab("a", true)));
    desk.draw();
    desk
}

#[test]
fn in_tabs_a_session_without_a_tag_gets_its_first_from_its_head() {
    let mut desk = in_tabs(WIDE, json!({}));
    let (tabs, add) = (desk.rect("open-tab-a"), desk.rect("tags-a-add"));
    assert!(add[1] >= tabs[1] + tabs[3] && add[1] < 100.0, "in its head, under the tabs: {add:?} {tabs:?}");
    desk.key(Key::Text("t".into()));
    assert!(desk.there("tag-pick-search"), "T opens the picker");
    for letter in "billing".chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    desk.key(Key::Enter);
    assert_eq!(desk.sent("tags"), [json!({ "t": "tags", "sessionId": "a", "tags": ["billing"] })]);
}

#[test]
fn in_tabs_the_tags_are_under_the_bar_and_only_there() {
    let desk = in_tabs(TWO_LINE_DESK, json!({ "tags": ["billing"] }));
    let tabs = desk.rect("open-tab-a");
    assert!(desk.rect("tags-a-0")[1] >= tabs[1] + tabs[3] && desk.rect("tags-a-add")[1] >= tabs[1] + tabs[3]);
    let adds = desk.rt.elements().into_iter().filter(|one| one.key.as_deref() == Some("tags-a-add")).count();
    assert_eq!(adds, 1);
}

#[test]
fn in_tabs_on_one_line_too_narrow_for_tags_a_session_without_one_can_still_get_one() {
    let mut desk = in_tabs(1100.0, json!({}));
    let pane = desk.rect("s-a")[2];
    assert!(pane > 640.0 && pane <= 900.0, "one line, without room for tags: {pane}");
    assert!(desk.there("tags-a-add"));
    desk.key(Key::Text("t".into()));
    assert!(desk.there("tag-pick-search"), "T opens the picker");
}

#[test]
fn the_menu_takes_a_place_while_the_session_works_or_leaves_it() {
    let branch = |more: Value| {
        let mut worktree = json!({ "branch": "os/pay", "base": "main", "root": "/w/os-pay", "mainRoot": "/w", "home": "/w", "canCheck": true });
        for (key, value) in more.as_object().expect("fields") {
            worktree[key] = value.clone();
        }
        session("a", json!({ "state": "work", "busySince": 1, "worktree": worktree }))
    };
    let mut desk = Desk::with(NARROW, &[branch(json!({}))]);
    desk.press("more-a-trigger");
    assert!(desk.says("Merge when ready"));
    desk.press("queue");
    assert_eq!(desk.sent("branch").pop(), Some(json!({ "t": "branch", "sessionId": "a", "action": "queue" })));
    desk.hears(json!({ "t": "session", "session": branch(json!({ "merge": { "step": "queued", "stage": "waiting", "at": 1 } })) }));
    desk.press("more-a-trigger");
    desk.press("queue");
    assert_eq!(desk.sent("branch"), [json!({ "t": "branch", "sessionId": "a", "action": "leaveQueue" })]);
    desk.hears(json!({ "t": "session", "session": branch(json!({ "merge": { "step": "queued", "stage": "landing", "at": 1 } })) }));
    desk.press("more-a-trigger");
    assert!(!desk.there("queue"), "nothing to do while it merges");
}
