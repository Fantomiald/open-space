//! The panel on news the test gives; what it asks of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use atrium_core::Part;
use atrium_core::net::link::{News, Outbox, news};
use atrium_core::protocol::{DiffHunk, FileDiff};
use futures::channel::mpsc::unbounded;
use rune::{A11yAuditRule, Cx, El, Env, Key, KeyEvent, Mods, Runtime, WheelEvent, col, row};
use serde_json::{Value, json};

use super::{Changes, KEPT};
use crate::{Atrium, Panel};

struct Bench {
    rt: Runtime<Atrium>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn panels(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let ids = app.state.desk.held().to_vec();
    row().w_full().h_full().children(ids.iter().map(|id| col().key(format!("slot-{id}")).grow(1.0).min_w(0.0).h_full().child(Changes::of(app, id, cx))).collect::<Vec<_>>())
}

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    crate::frame(panels, app, cx)
}

fn session(id: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": "/w", "turns": 1 });
    for (key, value) in more.as_object().expect("an object") {
        session[key] = value.clone();
    }
    session
}

fn hello(sessions: &[Value], language: &str) -> Value {
    json!({ "t": "hello", "sessions": sessions, "preferences": { "language": language } })
}

impl Bench {
    /// Session "a", whose folder is /w, shown alone.
    fn new() -> Self {
        let mut bench = Self::with(None);
        bench.says(&hello(&[session("a", json!({}))], "en"));
        bench
    }

    /// A window on what the last start remembered, before the server speaks.
    fn with(kept: Option<Value>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut app = Atrium::new(outbox, waiting, None, Some(Part::Diff));
        if let Some(kept) = kept {
            app.state.restore([(KEPT.to_owned(), kept)].into());
        }
        let mut rt = Runtime::new(app, view, (1000., 800.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.set_wheel_glide(false);
        rt.frame(0.0);
        Self { rt, up, sent }
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn hear(&mut self, one: News) {
        self.rt.update(|app, tx| app.hear(one, tx));
        self.draw();
    }

    fn says(&mut self, message: &Value) {
        for one in news(&message.to_string()) {
            self.rt.update(|app, tx| app.hear(one, tx));
        }
        self.draw();
    }

    /// The server's answer: these files, `more` others having nothing left to show.
    fn answers(&mut self, id: &str, files: &[Value], more: usize) {
        let sum = |key: &str| files.iter().map(|file| file[key].as_u64().unwrap()).sum::<u64>();
        self.says(&json!({ "t": "changes", "sessionId": id, "changes": { "files": files, "added": sum("added"), "removed": sum("removed"), "touched": files.len() + more } }));
    }

    fn sent(&self) -> Vec<Value> {
        // the conversation asks for its own too
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).filter(|message| message["t"] != "log").collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    #[track_caller]
    fn shows(&self, words: &str) {
        let tree = self.tree();
        assert!(tree.contains(words), "{words:?} is not shown: {tree}");
    }

    #[track_caller]
    fn hides(&self, words: &str) {
        let tree = self.tree();
        assert!(!tree.contains(words), "{words:?} is shown: {tree}");
    }

    #[track_caller]
    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    /// The button of a line: "old:3" or "new:3".
    #[track_caller]
    fn comment(&mut self, line: &str, path: &str) {
        self.click(&format!("comment-{line}:{path}"));
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn enter(&mut self) {
        self.press(Key::Enter, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.press(Key::Text(letter.to_string()), Mods::default());
        }
    }

    fn pending(&self, id: &str) -> Vec<(u32, String)> {
        self.rt.state.changes.comments.of(id).iter().map(|comment| (comment.line, comment.text.clone())).collect()
    }

    /// What a start later would find.
    fn kept(&self) -> Value {
        self.rt.state.state.desk.kept(KEPT).cloned().unwrap_or_default()
    }

    /// Where what is named `name` is: left, top, right, bottom.
    #[track_caller]
    fn place(&self, name: &str) -> [f32; 4] {
        fn walk(node: &Value, name: &str) -> Option<[f32; 4]> {
            if node["name"].as_str().is_some_and(|said| said.starts_with(name)) {
                let at = |i: usize| node["bounds"][i].as_f64().unwrap() as f32;
                return Some([at(0), at(1), at(0) + at(2), at(1) + at(3)]);
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, name))
        }
        walk(&serde_json::from_str(&self.tree()).expect("a tree"), name).unwrap_or_else(|| panic!("{name:?} is nowhere"))
    }
}

fn file(path: &str, status: &str, added: u64, removed: u64, patch: &str) -> Value {
    json!({ "path": path, "status": status, "added": added, "removed": removed, "patch": patch })
}

const PATH: &str = "/w/shop/billing.ts";
const BILLING: &str =
    "@@ -2,3 +2,3 @@ export function total\n   let sum = 0;\n-  sum += item.price;\n+  sum += item.price * item.quantity;\n@@ -40 +40 @@\n export const VAT = 0.2;\n";

fn billing() -> Value {
    file(PATH, "modified", 1, 1, BILLING)
}

fn small(name: &str) -> Value {
    file(&format!("/w/{name}"), "added", 1, 0, "@@ -0,0 +1 @@\n+in here\n")
}

#[test]
fn a_file_is_shown_with_its_counts_and_its_lines() {
    let mut bench = Bench::new();
    assert_eq!(bench.sent(), [json!({ "t": "changes", "sessionId": "a" })], "asked as the window opens");
    bench.shows("Working out the changes…");
    bench.answers("a", &[billing()], 0);
    bench.hides("Working out the changes…");
    bench.shows("1 file · ");
    bench.shows("modified, shop/billing.ts, 1 lines added, 1 removed");
    bench.shows("  sum += item.price;");
    bench.shows("  sum += item.price * item.quantity;");
    bench.shows("⋯ export function total");
    bench.shows("Comment on old line 3");
    bench.shows("Only files written with its edit tools are tracked, not those changed by a command.");
}

#[test]
fn no_part_of_a_diff_is_a_button_without_a_name() {
    let mut bench = Bench::new();
    bench.answers("a", &[file("/w/notes.md", "added", 3, 0, "@@ -0,0 +1,3 @@\n+# Notes\n+\n+end\n")], 0);
    // a press on a line's code writes a comment, as on its button: only that one is announced
    let unnamed: Vec<_> = bench.rt.a11y_audit().into_iter().filter(|issue| issue.rule == A11yAuditRule::UnnamedControl).collect();
    assert!(unnamed.is_empty(), "{unnamed:#?}");
}

#[test]
fn it_is_asked_again_after_a_turn_when_the_server_is_back_and_by_the_button() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.sent();
    let asked = [json!({ "t": "changes", "sessionId": "a" })];
    bench.says(&json!({ "t": "session", "session": session("a", json!({ "state": "work" })) }));
    assert!(bench.sent().is_empty(), "nothing new to know");
    bench.says(&json!({ "t": "session", "session": session("a", json!({ "turns": 2 })) }));
    assert_eq!(bench.sent(), asked);
    bench.hear(News::Gone);
    bench.says(&hello(&[session("a", json!({ "turns": 2 }))], "en"));
    assert_eq!(bench.sent(), asked);
    bench.click("changes-refresh");
    assert_eq!(bench.sent(), asked);
}

#[test]
fn a_session_with_no_change_says_why() {
    let mut bench = Bench::new();
    bench.answers("a", &[], 0);
    bench.shows("No changes");
    bench.shows("No file written yet. Only files written with its edit tools are tracked.");
    bench.answers("a", &[], 2);
    bench.shows("All settled");
    bench.shows("Everything it wrote is already committed, or back as it was.");
    bench.sent();
    bench.click("changes-again");
    assert_eq!(bench.sent(), [json!({ "t": "changes", "sessionId": "a" })]);
}

#[test]
fn what_has_no_line_says_why_and_a_cut_diff_that_it_is_cut() {
    let mut bench = Bench::new();
    let with = |mut file: Value, key: &str| {
        file[key] = json!(true);
        file
    };
    bench.answers("a", &[file("/elsewhere/notes.txt", "outside", 0, 0, ""), with(file("/w/logo.png", "modified", 0, 0, ""), "binary")], 1);
    bench.shows("Not in a git repository: no diff to show.");
    bench.shows("Binary file.");
    bench.shows("outside git, /elsewhere/notes.txt");
    bench.hides("logo.png, 0 lines");
    bench.shows("One more file it wrote is already committed or unchanged.");
    bench.answers("a", &[with(file("/w/long.sql", "added", 9000, 0, ""), "truncated"), with(file("/w/cut.txt", "added", 9000, 0, "@@ -0,0 +1,9000 @@\n+one\n"), "truncated")], 0);
    bench.shows("Diff too long to show here.");
    bench.shows("The rest of the diff is cut: too long.");
    // the server's count, not that of the lines sent
    bench.shows("new, cut.txt, 9000 lines added, 0 removed");
}

#[test]
fn more_than_three_files_start_closed_and_one_stays_as_it_was_left() {
    let mut bench = Bench::new();
    let files = |names: &[&str]| names.iter().map(|name| small(name)).collect::<Vec<_>>();
    bench.answers("a", &files(&["a", "b", "c"]), 0);
    bench.shows("in here");
    bench.answers("a", &files(&["d", "e", "f", "g"]), 0);
    bench.hides("in here");
    bench.click("file-/w/d");
    bench.shows("in here");
    bench.answers("a", &files(&["d", "e", "f", "g"]), 0);
    bench.shows("in here");
    bench.click("file-/w/d");
    bench.hides("in here");
}

#[test]
fn three_hundred_files_are_a_list_of_which_only_what_is_in_sight_is_built() {
    let mut bench = Bench::new();
    let files: Vec<Value> = (0..300).map(|i| small(&format!("src/file{i}.ts"))).collect();
    bench.answers("a", &files, 0);
    bench.shows("300 files · ");
    bench.shows("new, src/file0.ts, 1 lines added, 0 removed");
    bench.hides("file299.ts");
    for _ in 0..40 {
        bench.rt.wheel(500.0, 400.0, -700.0);
        bench.draw();
    }
    bench.shows("file299.ts");
    bench.click("file-/w/src/file299.ts");
    bench.shows("in here");
}

#[test]
fn a_comment_is_kept_changed_and_removed() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("old:3", PATH);
    bench.types("why?");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
    bench.shows("old line 3 · pending");
    bench.shows("modified, shop/billing.ts, 1 comment, 1 lines added, 1 removed");
    bench.click("changes-edit");
    bench.types(" really");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "why? really".into())]);
    assert_eq!(bench.kept(), json!({ "a": [{ "path": PATH, "side": "old", "line": 3, "code": "  sum += item.price;", "text": "why? really" }] }));
    bench.click("changes-remove");
    bench.hides("pending");
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
}

#[test]
fn shift_enter_makes_a_line_escape_and_the_button_give_up_and_an_emptied_field_takes_the_comment_away() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("one");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    bench.types("two");
    bench.click("changes-keep");
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.click("changes-edit");
    bench.types("three");
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.comment("new:2", PATH);
    bench.types("no");
    bench.click("changes-cancel");
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.click("changes-edit");
    for _ in 0..7 {
        bench.press(Key::Backspace, Mods::default());
    }
    bench.enter();
    assert!(bench.pending("a").is_empty());
}

#[test]
fn a_press_on_a_line_opens_its_field_and_the_keyboard_comes_back_to_the_line() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    let [left, top, _, bottom] = bench.place("  sum += item.price;");
    bench.rt.pointer_down(left + 20.0, (top + bottom) / 2.0);
    bench.rt.frame(0.05);
    bench.rt.pointer_up(left + 20.0, (top + bottom) / 2.0);
    bench.draw();
    bench.types("by hand");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "by hand".into())]);
    // Enter again opens it, then Tab goes to the next line's button
    bench.enter();
    bench.types("!");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "by hand!".into())]);
}

#[test]
fn a_drag_across_the_lines_selects_their_code_and_opens_nothing() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    let (from, to) = (bench.place("  let sum = 0;"), bench.place("  sum += item.price * item.quantity;"));
    let clipboard = rune::clipboard::memory();
    bench.rt.use_clipboard(&clipboard);
    // from the first character of a line, past its sign, to beyond the end of another
    bench.rt.pointer_down(from[0] + 17.0, from[1] + 8.0);
    bench.rt.pointer_move(from[0] + 60.0, to[3] - 6.0);
    bench.rt.pointer_move(to[2] - 20.0, to[3] - 6.0);
    bench.rt.pointer_up(to[2] - 20.0, to[3] - 6.0);
    bench.draw();
    bench.press(Key::Command('c'), Mods::CMD);
    let copied = clipboard.text().expect("something copied").to_string();
    assert_eq!(copied, "  let sum = 0;\n  sum += item.price;\n  sum += item.price * item.quantity;");
    assert!(bench.rt.state.changes.editing.is_none());
}

/// The words are those `composeReview` of the page gives for the same comments.
#[test]
fn three_comments_leave_as_one_message() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing(), small("a.ts")], 0);
    bench.comment("new:3", PATH);
    bench.types("and tax?");
    bench.enter();
    bench.comment("old:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.comment("new:1", "/w/a.ts");
    bench.types("one");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    bench.types("two");
    bench.enter();
    bench.shows("3 comments on 2 files");
    bench.sent();
    bench.click("changes-send");
    let text = "3 review comments on your changes, each with its file and line. Take them into account:\n\n1. a.ts:1\n   > in here\n   one\n   two\n\n2. shop/billing.ts:3 (removed line, numbered as in the version before)\n   > sum += item.price;\n   why?\n\n3. shop/billing.ts:3\n   > sum += item.price * item.quantity;\n   and tax?";
    assert_eq!(bench.sent(), [json!({ "t": "send", "sessionId": "a", "text": text })]);
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
    bench.hides("Clear");
}

#[test]
fn command_enter_sends_from_the_field_and_from_the_panel() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.sent();
    bench.comment("new:3", PATH);
    bench.types("now");
    bench.press(Key::Enter, Mods::CMD);
    assert_eq!(bench.sent().len(), 1);
    assert!(bench.pending("a").is_empty());
    bench.comment("new:3", PATH);
    bench.types("later");
    bench.enter();
    assert!(bench.sent().is_empty());
    bench.press(Key::Enter, Mods::CMD);
    assert_eq!(bench.sent().len(), 1);
    bench.press(Key::Enter, Mods::CMD);
    assert!(bench.sent().is_empty(), "nothing left to send");
}

#[test]
fn they_can_all_be_cleared() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("one");
    bench.enter();
    bench.comment("new:2", PATH);
    bench.types("two");
    bench.click("changes-clear");
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
    bench.hides("pending");
}

#[test]
fn a_file_changed_again_while_a_comment_is_written_keeps_the_field_or_the_comment() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("half");
    // its line is still there, among more files than start open
    bench.answers("a", &[billing(), small("b"), small("c"), small("d")], 0);
    bench.types(" done");
    bench.shows("half done");
    // now it is gone
    bench.answers("a", &[file(PATH, "modified", 1, 0, "@@ -90 +90 @@\n+new\n")], 0);
    assert_eq!(bench.pending("a"), [(3, "half done".into())]);
    bench.shows("Comments on lines no longer in the diff");
    bench.shows("shop/billing.ts · line 3 · no longer in the diff · pending");
    // and it can still be changed there, whatever comes meanwhile
    bench.click("changes-edit");
    bench.types("!");
    bench.answers("a", &[], 1);
    bench.types("!");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "half done!!".into())]);
}

#[test]
fn another_line_or_another_session_keeps_what_was_typed() {
    let mut bench = Bench::new();
    bench.says(&hello(&[session("a", json!({})), session("b", json!({}))], "en"));
    bench.answers("a", &[billing()], 0);
    bench.comment("old:3", PATH);
    bench.types("half a tho");
    bench.comment("new:3", PATH);
    bench.types("other");
    assert_eq!(bench.pending("a"), [(3, "half a tho".into())]);
    // side by side the field stays; its window closed, what it says waits with the others
    bench.rt.update(|app, tx| app.show_beside("b", tx));
    bench.draw();
    bench.types("!");
    bench.rt.update(|app, tx| app.close("a", tx));
    bench.draw();
    assert_eq!(bench.pending("a"), [(3, "half a tho".into()), (3, "other!".into())]);
    bench.hides("half a tho");
    bench.rt.update(|app, tx| app.show("a", tx));
    bench.draw();
    bench.shows("half a tho");
}

#[test]
fn what_is_typed_is_found_at_the_next_start() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("cut sh");
    let mut next = Bench::with(Some(bench.kept()));
    next.says(&hello(&[session("a", json!({}))], "en"));
    next.answers("a", &[billing()], 0);
    next.shows("cut sh");
    assert_eq!(next.pending("a"), [(3, "cut sh".into())]);
    // a session gone takes its comments with it
    next.says(&hello(&[session("b", json!({}))], "en"));
    assert_eq!(next.kept(), json!({}));
}

#[test]
fn what_was_remembered_wrong_is_passed_over() {
    let kept = json!({ "a": [{ "path": PATH }, 3, { "path": PATH, "side": "new", "line": 3, "code": "", "text": "good" }], "b": "?" });
    let mut bench = Bench::with(Some(kept));
    bench.says(&hello(&[session("a", json!({}))], "en"));
    assert_eq!(bench.pending("a"), [(3, "good".into())]);
}

#[test]
fn with_no_server_the_comments_stay_and_can_still_be_written() {
    let mut bench = Bench::new();
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("half");
    bench.hear(News::Gone);
    bench.types(" and");
    bench.sent();
    bench.press(Key::Enter, Mods::CMD);
    assert!(bench.sent().is_empty());
    assert_eq!(bench.pending("a"), [(3, "half and".into())]);
    bench.says(&hello(&[session("a", json!({}))], "en"));
    assert_eq!(bench.pending("a"), [(3, "half and".into())]);
    assert!(bench.sent().iter().all(|message| message["t"] == "changes"), "nothing goes by itself");
}

/// Sends one comment, and gives back the words it left in.
fn send_one(bench: &mut Bench) -> String {
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.sent();
    bench.click("changes-send");
    bench.sent()[0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn comments_sent_as_the_server_goes_come_back_unless_it_had_them() {
    let mut bench = Bench::new();
    let text = send_one(&mut bench);
    bench.hear(News::Gone);
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
    // it had them after all: the session has them waiting
    bench.says(&hello(&[session("a", json!({ "queued": [{ "id": "q", "text": text }] }))], "en"));
    assert!(bench.pending("a").is_empty());

    // seen in the session first: they do not come back
    send_one(&mut bench);
    bench.says(&json!({ "t": "session", "session": session("a", json!({ "queued": [{ "id": "q", "text": text }] })) }));
    bench.hear(News::Gone);
    assert!(bench.pending("a").is_empty());
}

#[test]
fn a_way_out_closed_before_the_window_knows_it_loses_nothing() {
    let mut bench = Bench::new();
    bench.up.store(false, Ordering::SeqCst);
    bench.answers("a", &[billing()], 0);
    bench.comment("new:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.click("changes-send");
    bench.hear(News::Gone);
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
}

#[test]
fn a_session_not_written_to_from_here_takes_no_comment() {
    let mut bench = Bench::with(None);
    let device = json!({ "id": "p", "name": "Phone", "scope": { "messages": ["changes"], "preferences": [] } });
    let mut told = hello(&[session("a", json!({}))], "en");
    told["device"] = device;
    bench.says(&told);
    bench.answers("a", &[billing()], 0);
    bench.shows("  sum += item.price;");
    bench.hides("Comment on");
}

#[test]
fn a_long_line_goes_sideways_with_the_others_of_its_file() {
    let mut bench = Bench::new();
    let long = format!("@@ -0,0 +1,2 @@\n+short\n+{}end\n", "wide ".repeat(100));
    bench.answers("a", &[file("/w/long.txt", "added", 2, 0, &long), small("a")], 0);
    let before = bench.place("short");
    let sideways = |bench: &mut Bench, dx: f32| {
        let mut wheel = WheelEvent::default();
        (wheel.x, wheel.y, wheel.dx, wheel.precise) = (500.0, before[1] + 5.0, dx, true);
        bench.rt.wheel_event(wheel);
        bench.draw();
    };
    sideways(&mut bench, -200.0);
    assert_eq!(bench.rt.state.changes.views["a"].across["/w/long.txt"], 200.0);
    sideways(&mut bench, -9000.0);
    let end = bench.rt.state.changes.views["a"].across["/w/long.txt"];
    assert!((2600.0..2900.0).contains(&end), "past its end: {end}");
    sideways(&mut bench, 9000.0);
    assert_eq!(bench.place("short"), before);
}

#[test]
fn the_pull_request_and_what_is_left_to_finish_are_said() {
    let mut bench = Bench::with(None);
    let more = json!({
        "pullRequests": [{ "forge": "github", "host": "github.com", "repo": "acme/shop", "number": 12, "url": "https://example.com/12", "title": "Totals", "state": "open", "checks": "failure", "review": "approved", "watched": true }],
        "pending": [{ "id": "p1", "text": "Choose the colour", "since": 1 }],
        "git": { "dirty": 2, "unpushed": 0, "noUpstream": false, "branch": "main" },
    });
    bench.says(&hello(&[session("a", more)], "en"));
    bench.answers("a", &[billing()], 0);
    for words in ["#12 Totals", "CI red", "Approved", "To finish", "Choose the colour"] {
        bench.shows(words);
    }
    bench.click("changes-later");
    let state = &bench.rt.state.state;
    assert!(state.list.is_put_off(&state.sessions()[0]));
}

fn edited(lines: usize) -> FileDiff {
    let lines = (0..lines).map(|i| format!("+const v{i} = 1;")).collect::<Vec<_>>();
    FileDiff { path: "src/a.ts".into(), created: false, added: lines.len() as u64, removed: 0, hunks: vec![DiffHunk { old_start: 1, new_start: 1, lines }], truncated: true }
}

#[test]
fn a_short_diff_shows_forty_lines_then_the_rest() {
    fn shorts(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        col().w_full().child(super::edit(app, "one", &edited(50))).child(super::short(app, "b.ts", "a\nb\n", "a\nc\n", cx))
    }
    let (outbox, _, _sent) = Outbox::kept();
    let (_, waiting) = unbounded();
    let mut rt = Runtime::new(Atrium::new(outbox, waiting, None, Some(Part::Diff)), shorts, (800., 2400.), Env::new(true, 1.0));
    rt.frame(0.0);
    for one in news(&hello(&[], "en").to_string()) {
        rt.update(|app, tx| app.hear(one, tx));
    }
    let draw = |rt: &mut Runtime<Atrium>| {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.accessibility_json().to_string()
    };
    let tree = draw(&mut rt);
    for words in
        ["Update(src/a.ts)", "Added 50 lines", "const v39 = 1;", "… +10 lines (show all)", "The rest of this diff is not kept.", "Update(b.ts)", "Added 1 line, removed 1 line"]
    {
        assert!(tree.contains(words), "{words:?}: {tree}");
    }
    assert!(!tree.contains("const v40 = 1;"));
    rt.click("one-more");
    let tree = draw(&mut rt);
    assert!(tree.contains("const v49 = 1;") && tree.contains("Fold"));
}

/// Run in release: `cargo test --release -p atrium-rune`.
#[test]
#[cfg_attr(debug_assertions, ignore = "timed in a release build")]
fn five_thousand_lines_open_and_scroll_without_waiting() {
    let lines: String = (0..5000).map(|i| format!("{}const value{i} = compute({i}, \"a string\") // and a comment\n", ['+', '-', ' '][i % 3])).collect();
    let patch = format!("@@ -1,3333 +1,3334 @@\n{lines}");
    let mut bench = Bench::new();
    let said =
        json!({ "t": "changes", "sessionId": "a", "changes": { "files": [file("/w/big.ts", "modified", 1667, 1667, &patch)], "added": 1667, "removed": 1667, "touched": 1 } })
            .to_string();
    let start = Instant::now();
    bench.rt.update(|app, tx| app.hear(News::Other(said), tx));
    bench.rt.frame(1.0 / 60.0);
    let opened = start.elapsed();
    bench.shows("const value0 ");
    let mut slowest = std::time::Duration::ZERO;
    for step in 0..600 {
        bench.rt.wheel(500.0, 400.0, if step < 300 { -700.0 } else { 700.0 });
        let start = Instant::now();
        bench.rt.frame(1.0 / 60.0);
        slowest = slowest.max(start.elapsed());
    }
    println!("opened in {opened:?}, slowest frame {slowest:?}");
    assert!(opened.as_millis() < 100, "opened in {opened:?}");
    assert!(slowest.as_millis() <= 50, "a frame of {slowest:?}");
}
