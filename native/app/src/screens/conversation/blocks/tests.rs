//! The four of them in a window of their own, headless: what is shown, what a click asks of the server.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::{self, t};

use super::*;
use crate::theme::{Theme, sizes};

thread_local! {
    static SIZE: Cell<(f32, f32)> = const { Cell::new((800.0, 900.0)) };
}

/// The session "a" as its window shows it, without what the other parts draw.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let rows = (0..app.state.items("a").len()).map(|at| action(app, "a", at)).collect::<Vec<_>>();
    let above = col().w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec::default()).child(col().w_full().gap(12.0).children(rows));
    col().w_full().h_full().child(tasks(app, "a", cx)).child(servers(app, "a")).child(above).child(aside(app, "a", cx)).child(pending(app, "a", cx))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

fn session(more: Value) -> Value {
    with(json!({ "id": "a", "name": "Ada", "title": "Work", "cwd": "/work", "state": "wait" }), more)
}

fn act(id: &str, tool: &str, detail: &str) -> Value {
    json!({ "k": "act", "who": "chef", "id": id, "tool": tool, "detail": detail })
}

fn done(id: &str, ok: bool, more: Value) -> Value {
    with(json!({ "k": "act_done", "who": "chef", "id": id, "ok": ok }), more)
}

fn output(lines: usize, total: usize) -> Value {
    json!({ "output": { "lines": (1..=lines).map(|n| format!("line {n}")).collect::<Vec<_>>(), "total": total } })
}

impl Desk {
    fn new(more: Value) -> Self {
        Self::told(&[session(more)], json!({}))
    }

    fn told(sessions: &[Value], preferences: Value) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let size = SIZE.get();
        let mut spec = AppSpec::<Snowkite>::without_init("Blocks", size, view);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        let rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        let mut desk = Self { rt, sent, up };
        desk.rt.window_focus(true);
        let preferences = with(json!({ "language": "en", "permissionMode": "auto", "detailedActions": true }), preferences);
        desk.hears(json!({ "t": "hello", "sessions": sessions, "roots": ["/work"], "preferences": preferences }));
        desk.asked();
        desk
    }

    /// With these events as its conversation.
    fn log(events: &[Value]) -> Self {
        let mut desk = Self::new(json!({}));
        desk.logged(events);
        desk
    }

    fn logged(&mut self, events: &[Value]) {
        let events: Vec<Value> = events.iter().enumerate().map(|(at, ev)| json!({ "seq": at + 1, "at": 1, "ev": ev })).collect();
        self.hears(json!({ "t": "log", "sessionId": "a", "events": events }));
    }

    fn hears(&mut self, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.frames();
    }

    fn lost(&mut self) {
        self.up.store(false, Ordering::Relaxed);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frames();
    }

    fn frames(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn asked(&self) -> Vec<Value> {
        self.sent
            .try_iter()
            .map(|text| serde_json::from_str(&text).unwrap())
            .filter(|message: &Value| !matches!(message["t"].as_str(), Some("log" | "seen" | "presence")))
            .collect()
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn: {}", self.tree())).0;
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.frame(1.0 / 60.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frames();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frames();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.frames();
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn says(&self, words: &str) -> bool {
        self.tree().contains(words)
    }

    fn there(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn node(&self, name: &str) -> Value {
        fn find(node: &Value, name: &str) -> Option<Value> {
            if node["name"] == name {
                return Some(node.clone());
            }
            node["children"].as_array()?.iter().find_map(|child| find(child, name))
        }
        find(&serde_json::from_str(&self.tree()).unwrap(), name).unwrap_or_else(|| panic!("{name}: {}", self.tree()))
    }
}

#[test]
fn a_long_output_shows_its_first_lines_then_all_of_them() {
    let mut desk = Desk::log(&[act("one", "Bash", "npm test"), done("one", true, output(5000, 5000))]);
    assert!(desk.says("Bash(npm test)"));
    assert!(desk.says("line 3") && !desk.says("line 4"), "{}", desk.tree());
    let more = (t().session.feed.diff.more)(4997.0);
    assert!(desk.says(&more));
    desk.click("action-a-1-more");
    assert!(desk.says("line 5000") && desk.says(t().session.feed.diff.less) && !desk.says(&more));
    // by the keyboard: the button is now far below
    desk.key(Key::Enter);
    assert!(!desk.says("line 4"), "folded again");
}

#[test]
fn what_the_server_did_not_keep_is_counted() {
    let mut desk = Desk::log(&[act("one", "Bash", "npm test"), done("one", true, output(60, 5000))]);
    let cut = (t().session.feed.action.cut)(4940.0);
    assert!(!desk.says(&cut));
    desk.click("action-a-1-more");
    assert!(desk.says("line 60") && desk.says(&cut));
}

#[test]
fn an_output_that_fits_has_nothing_to_open() {
    let desk = Desk::log(&[act("one", "Bash", "ls"), done("one", true, output(3, 3))]);
    assert!(desk.says("line 3") && !desk.there("action-a-1-more"));
}

#[test]
fn an_open_output_stays_open_while_the_conversation_goes_on() {
    let mut desk = Desk::log(&[act("one", "Bash", "ls"), done("one", true, output(9, 9))]);
    desk.click("action-a-1-more");
    desk.hears(json!({ "t": "ev", "sessionId": "a", "seq": 3, "ev": act("two", "Bash", "pwd") }));
    assert!(desk.says("line 9") && desk.says("Bash(pwd)"));
}

#[test]
fn each_call_says_how_it_stands() {
    snowkite_core::words::follow(Some("en"));
    let words = &t().session.feed.action;
    assert!(Desk::log(&[act("one", "Bash", "sleep 9")]).says(words.running));
    for (end, said) in [
        (done("one", false, json!({})), words.failed.to_owned()),
        (done("one", true, json!({})), words.empty.to_owned()),
        (done("one", true, json!({ "output": { "lines": [], "total": 128, "read": true } })), (words.read)(128.0)),
    ] {
        let desk = Desk::log(&[act("one", "Bash", "sleep 9"), end]);
        assert!(desk.says(&said) && !desk.says(words.running), "{said}: {}", desk.tree());
    }
    let desk = Desk::log(&[act("one", "Bash", "sleep 9"), done("one", true, json!({ "quiet": true }))]);
    assert!(!desk.says(words.empty), "nothing to say of one that is quiet");
}

#[test]
fn a_tool_of_a_server_is_named_as_claude_code_does() {
    let desk = Desk::log(&[act("one", "mcp__demo__look", "")]);
    assert!(desk.says("demo - look (MCP)") && !desk.says("(MCP)("));
}

#[test]
fn what_a_command_wrote_is_quiet_and_red_when_it_failed() {
    let c = Theme::default().colors;
    assert_eq!(action::ink(Some(true), &c), c.text_muted);
    assert_eq!(action::ink(None, &c), c.text_muted);
    assert_eq!(action::ink(Some(false), &c), c.error);
}

#[test]
fn a_line_too_long_is_reached_sideways_and_moves_nothing_else() {
    let long = "x".repeat(300);
    let desk = Desk::log(&[act("one", "Bash", "ls"), done("one", true, json!({ "output": { "lines": [long], "total": 1 } }))]);
    let [_, _, width, height] = desk.rt.presented("action-a-1").unwrap().0;
    assert!(width <= 800.0 && height < 100.0, "{width} × {height}");
}

#[test]
fn a_picture_read_is_a_button_that_opens_it() {
    let mut desk = Desk::log(&[act("one", "Read", "charts/week.png"), done("one", true, json!({ "output": { "lines": [], "total": 0, "image": "ab.png" } }))]);
    let [_, _, width, height] = desk.rt.presented("action-a-1-picture").unwrap().0;
    assert_eq!((width, height), (384.0, 256.0), "its room is there before it comes, and does not move once it has");
    desk.click("action-a-1-picture");
    assert!(desk.says("charts/week.png") && desk.there("viewer-note"), "{}", desk.tree());
}

#[test]
fn in_a_terminal_conversation_a_call_has_its_dot() {
    let events = [act("one", "Bash", "ls"), done("one", true, output(1, 1))];
    let mut bubbles = Desk::log(&events);
    assert!(!bubbles.there("action-a-1-dot"));
    bubbles = Desk::told(&[session(json!({}))], json!({ "terminalThread": true }));
    bubbles.logged(&events);
    assert!(bubbles.there("action-a-1-dot"));
}

fn working() -> Value {
    json!({ "state": "work", "background": [{ "id": "one", "description": "npm run dev", "kind": "shell" }, { "id": "two", "description": "A long one" }] })
}

#[test]
fn a_task_is_stopped_from_the_list() {
    let mut desk = Desk::new(working());
    let words = &t().session.background;
    assert_eq!(desk.node(&(words.tasks)(2.0))["role"], "button");
    assert!(!desk.says("npm run dev"));
    desk.click("tasks-a");
    assert!(desk.says("npm run dev") && desk.says(words.kinds.get("other").unwrap()), "{}", desk.tree());
    desk.click("tasks-a-stop-one");
    assert_eq!(desk.asked(), [json!({ "t": "stopTask", "sessionId": "a", "taskId": "one" })]);
    desk.click("tasks-a-stop-one");
    assert!(desk.asked().is_empty(), "asked once");
    desk.hears(json!({ "t": "session", "session": session(json!({ "state": "work", "background": [{ "id": "two", "description": "A long one" }] })) }));
    assert!(!desk.says("npm run dev") && desk.there("tasks-a-stop-two"));
    desk.hears(json!({ "t": "session", "session": session(json!({})) }));
    assert!(!desk.there("tasks-a") && !desk.there("tasks-a-stop-two"), "none is left");
    desk.hears(json!({ "t": "session", "session": session(working()) }));
    assert!(!desk.there("tasks-a-stop-one"), "it does not open by itself for the next ones");
}

#[test]
fn a_task_that_serves_is_shown_as_its_server_only() {
    let mut desk = Desk::new(working());
    let words = &t().session.background;
    let listening = |servers: Value| json!({ "t": "devServers", "servers": servers });
    desk.hears(listening(json!([{ "sessionId": "a", "port": 5173, "name": "node", "taskId": "one" }])));
    assert_eq!(desk.node(&(words.tasks)(1.0))["role"], "button");
    desk.click("tasks-a");
    assert!(desk.there("tasks-a-stop-two") && !desk.there("tasks-a-stop-one"));
    desk.hears(json!({ "t": "session", "session": session(json!({ "state": "work", "background": [{ "id": "one", "description": "npm run dev", "kind": "shell" }] })) }));
    assert!(desk.there("servers-a") && !desk.there("tasks-a"));
    desk.hears(listening(json!([])));
    assert!(!desk.there("servers-a") && desk.there("tasks-a"), "it still runs, and serves no more");
}

#[test]
fn the_list_of_tasks_closes_with_escape_and_outside() {
    let mut desk = Desk::new(working());
    desk.click("tasks-a");
    assert!(desk.there("tasks-a-stop-one"));
    desk.key(Key::Escape);
    assert!(!desk.there("tasks-a-stop-one"));
    desk.click("tasks-a");
    assert!(desk.there("tasks-a-stop-one"));
    desk.rt.pointer_down(400.0, 700.0);
    desk.rt.pointer_up(400.0, 700.0);
    desk.frames();
    assert!(!desk.there("tasks-a-stop-one"));
}

#[test]
fn a_task_not_stopped_can_be_asked_again() {
    let mut desk = Desk::new(working());
    desk.click("tasks-a");
    desk.click("tasks-a-stop-one");
    // the server goes before it answers
    desk.lost();
    assert!(desk.there("tasks-a-stop-one"));
    desk.asked();
    desk.click("tasks-a-stop-one");
    assert!(desk.asked().is_empty() && desk.rt.state.state.desk.ui().toasts.len() == 1, "said, not sent");
    desk.up.store(true, Ordering::Relaxed);
    desk.hears(json!({ "t": "hello", "sessions": [session(working())], "roots": ["/work"], "preferences": { "language": "en" } }));
    desk.asked();
    desk.click("tasks-a-stop-one");
    assert_eq!(desk.asked().len(), 1);
}

fn asked(state: &str, answer: &str) -> Value {
    json!({ "t": "aside", "sessionId": "a", "aside": { "question": "Which file?", "answer": answer, "state": state } })
}

#[test]
fn a_question_is_asked_aside_answered_and_closed_while_the_session_works() {
    let mut desk = Desk::new(json!({ "state": "work" }));
    let words = &t().session.aside;
    assert!(!desk.there("aside-a"));
    desk.hears(asked("asking", ""));
    assert!(desk.says("Which file?") && desk.says(&(t().session.feed.thinking)("Work")) && !desk.there("aside-a-reply"), "{}", desk.tree());
    desk.hears(asked("asking", "The one"));
    assert!(desk.says("The one") && !desk.says(&(t().session.feed.thinking)("Work")));
    desk.hears(asked("answered", "The one in **src**."));
    assert!(desk.there("aside-a-reply"));
    assert_eq!(desk.node(words.close)["role"], "button");
    desk.click("aside-a-close");
    assert_eq!(desk.asked(), [json!({ "t": "asideClose", "sessionId": "a" })]);
    desk.hears(json!({ "t": "aside", "sessionId": "a", "aside": null }));
    assert!(!desk.there("aside-a"));
}

#[test]
fn an_aside_that_failed_says_why_and_takes_no_reply() {
    let mut desk = Desk::new(json!({}));
    desk.hears(asked("failed", "It stopped without answering."));
    assert!(desk.there("aside-a-failed") && desk.says("It stopped without answering.") && !desk.there("aside-a-reply"));
}

#[test]
fn an_aside_goes_on_with_a_reply() {
    let mut desk = Desk::new(json!({}));
    desk.hears(asked("answered", "The first."));
    desk.click("aside-a-reply");
    desk.key(Key::Enter);
    assert!(desk.asked().is_empty(), "nothing was typed");
    desk.types(" And then? ");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "aside", "sessionId": "a", "question": "And then?", "follow": true })]);
    assert_eq!(desk.rt.state.blocks.replies["a"].text, "");
    desk.hears(json!({ "t": "aside", "sessionId": "a", "aside": { "question": "And then?", "answer": "", "state": "asking", "earlier": [{ "question": "Which file?", "answer": "The first." }] } }));
    assert!(desk.says("Which file?") && desk.says("The first.") && desk.says("And then?"));
}

#[test]
fn a_reply_that_cannot_leave_stays_typed() {
    let mut desk = Desk::new(json!({}));
    desk.hears(asked("answered", "The first."));
    desk.click("aside-a-reply");
    desk.types("And then?");
    desk.lost();
    desk.asked();
    desk.key(Key::Enter);
    assert!(desk.asked().is_empty());
    assert_eq!(desk.rt.state.blocks.replies["a"].text, "And then?");
}

#[test]
fn a_long_aside_scrolls_in_less_than_half_of_the_window() {
    let mut desk = Desk::new(json!({}));
    desk.hears(asked("answered", &"A line.\n\n".repeat(200)));
    let height = desk.rt.presented("aside-a").unwrap().0[3];
    assert!((300.0..=362.0).contains(&height), "{height}");
    assert!(desk.there("aside-a-reply"));
}

fn leftovers(ids: &[&str]) -> Value {
    json!({ "pending": ids.iter().map(|id| json!({ "id": id, "text": format!("Do {id}"), "since": 1 })).collect::<Vec<_>>(), "git": { "dirty": 2, "unpushed": 0, "noUpstream": false } })
}

#[test]
fn what_is_left_is_listed_once_the_turn_is_over() {
    let mut desk = Desk::new(leftovers(&["one", "two"]));
    let words = &t().session.pending;
    assert!(desk.says("Do one") && desk.says("Do two") && desk.says(&(words.dirty)(2.0)));
    assert_eq!(desk.node(words.dismiss)["role"], "button");
    desk.click("pending-a-dismiss-one");
    assert_eq!(desk.asked(), [json!({ "t": "dismissPending", "sessionId": "a", "id": "one" })]);
    desk.click("pending-a-title");
    assert!(!desk.says("Do two") && desk.there("pending-a-title"), "folded");
    desk.click("pending-a-title");
    assert!(desk.says("Do two"));
    desk.hears(json!({ "t": "session", "session": session(with(leftovers(&["one"]), json!({ "state": "work" }))) }));
    assert!(!desk.there("pending-a"), "not during a turn");
}

#[test]
fn what_git_says_alone_leaves_while_its_panel_says_it() {
    let shows = |more: Value, view: PanelView| {
        let mut desk = Desk::new(more);
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", view)));
        desk.rt.frame(1.0 / 60.0);
        desk.there("pending-a")
    };
    let git_only = || json!({ "git": { "dirty": 2, "unpushed": 0, "noUpstream": false } });
    assert!(shows(git_only(), PanelView::Thread) && shows(git_only(), PanelView::Files));
    assert!(!shows(git_only(), PanelView::Changes));
    assert!(shows(leftovers(&["one"]), PanelView::Changes), "its own lines stay");
}

#[test]
fn a_leftover_put_off_comes_back_on_the_next_turn() {
    let mut desk = Desk::new(leftovers(&["one"]));
    let words = &t().session.pending;
    desk.click("pending-a-later");
    assert!(desk.says(words.put_away) && !desk.there("pending-a-later") && !desk.says("Do one"), "{}", desk.tree());
    desk.hears(json!({ "t": "session", "session": session(with(leftovers(&["one"]), json!({ "state": "work" }))) }));
    desk.hears(json!({ "t": "session", "session": session(leftovers(&["one"])) }));
    assert!(desk.says(words.put_away), "nothing new: still put off");
    desk.hears(json!({ "t": "session", "session": session(leftovers(&["one", "two"])) }));
    assert!(!desk.says(words.put_away) && desk.there("pending-a-later"));
    desk.click("pending-a-title");
    assert!(desk.says("Do two"));
}

#[test]
fn beside_other_sessions_the_leftovers_start_folded() {
    let other = json!({ "id": "b", "name": "Bob", "cwd": "/work", "state": "wait" });
    let mut desk = Desk::told(&[session(leftovers(&["one"])), other.clone()], json!({}));
    assert!(desk.says("Do one"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.arrange(vec![vec!["b".to_owned()]], None)));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.arrange(vec![vec!["b".to_owned()], vec!["a".to_owned()]], None)));
    desk.frames();
    assert!(desk.there("pending-a-title") && !desk.says("Do one"), "opened beside another");
    desk.click("pending-a-title");
    assert!(desk.says("Do one"), "and opens on a click");
}

fn edited(id: &str, path: &str, created: bool, lines: &[String]) -> Value {
    let count = |sign: char| lines.iter().filter(|line| line.starts_with(sign)).count();
    let from = u8::from(!created);
    json!({ "k": "diff", "who": "chef", "id": id, "diff": { "path": path, "created": created, "added": count('+'), "removed": count('-'), "hunks": [{ "oldStart": from, "newStart": 1, "lines": lines }] } })
}

fn numbered(lines: usize) -> Vec<String> {
    (0..lines).map(|n| format!("+const v{n} = {n};")).collect()
}

#[test]
fn an_edit_shows_its_short_diff_in_place_of_what_it_gave_back() {
    let lines = [" fn total() {", "-    old();", "+    new();", " }"].map(str::to_owned);
    let desk = Desk::log(&[act("one", "Edit", "src/bill.rs"), edited("one", "src/bill.rs", false, &lines), done("one", true, output(2, 2))]);
    let said = &t().session.feed.diff;
    for words in [format!("{}(src/bill.rs)", said.update), (said.changed)(1.0, 1.0), "    old();".into(), "    new();".into(), "fn total() {".into()] {
        assert!(desk.says(&words), "{words}: {}", desk.tree());
    }
    assert!(!desk.says("line 1"), "its output says it again");
}

#[test]
fn a_new_file_is_written_and_a_long_one_opens_on_the_rest() {
    let mut desk = Desk::log(&[act("one", "Write", "src/v.ts"), edited("one", "src/v.ts", true, &numbered(50)), done("one", true, json!({}))]);
    let said = &t().session.feed.diff;
    assert!(desk.says(&format!("{}(src/v.ts)", said.write)) && desk.says(&(said.wrote)(50.0)), "{}", desk.tree());
    assert!(desk.says("const v39 = 39;") && !desk.says("const v40 = 40;") && desk.says(&(said.more)(10.0)));
    desk.click("diff-a-1-more");
    assert!(desk.says("const v49 = 49;") && desk.says(said.less));
    // another event does not fold it
    desk.hears(json!({ "t": "ev", "sessionId": "a", "seq": 4, "ev": act("two", "Bash", "pwd") }));
    assert!(desk.says("const v49 = 49;"));
    // by the keyboard: the button is now far below
    desk.key(Key::Enter);
    assert!(!desk.says("const v40 = 40;"));
}

#[test]
fn two_edits_of_one_file_open_each_on_their_own() {
    let events = ["one", "two"].map(|id| [act(id, "Write", "src/v.ts"), edited(id, "src/v.ts", true, &numbered(50)), done(id, true, json!({}))]).concat();
    let mut desk = Desk::log(&events);
    desk.click("diff-a-1-more");
    let said = &t().session.feed.diff;
    assert!(desk.says(said.less) && desk.says(&(said.more)(10.0)), "the other is still folded");
}

#[test]
fn in_a_terminal_conversation_an_edit_has_its_dot_too() {
    let events = [act("one", "Edit", "a.rs"), edited("one", "a.rs", false, &["+x".to_owned()])];
    assert!(!Desk::log(&events).there("diff-a-1-dot"));
    let mut desk = Desk::told(&[session(json!({}))], json!({ "terminalThread": true }));
    desk.logged(&events);
    assert!(desk.there("diff-a-1-dot"));
}

#[test]
fn a_server_is_opened_or_stopped_from_the_list() {
    let mut desk = Desk::new(json!({}));
    let listening = |servers: Value| json!({ "t": "devServers", "servers": servers });
    let (dev, api) = (json!({ "sessionId": "a", "port": 5173, "name": "dev" }), json!({ "sessionId": "a", "port": 8000, "name": "python3" }));
    assert!(!desk.there("servers-a"));
    desk.hears(listening(json!([dev, api, { "sessionId": "b", "port": 9000, "name": "node" }])));
    assert_eq!(desk.node(&(t().session.servers.label)(2.0))["role"], "button");
    desk.click("servers-a");
    assert!(desk.there("servers-a-stop-5173") && desk.there("servers-a-outside-8000") && !desk.there("servers-a-stop-9000"));
    assert!(!desk.there("servers-a-open-5173"), "no browser on this computer");
    desk.click("servers-a-stop-5173");
    assert_eq!(desk.asked(), [json!({ "t": "stopServer", "sessionId": "a", "port": 5173 })]);
    desk.click("servers-a-stop-5173");
    assert!(desk.asked().is_empty(), "asked once");
    desk.hears(listening(json!([api])));
    assert!(!desk.there("servers-a-stop-5173") && desk.there("servers-a-stop-8000"));
    desk.hears(listening(json!([])));
    assert!(!desk.there("servers-a") && !desk.there("servers-a-stop-8000"));
    desk.hears(listening(json!([dev])));
    assert!(!desk.there("servers-a-stop-5173"), "it does not open by itself for the next one");
}
