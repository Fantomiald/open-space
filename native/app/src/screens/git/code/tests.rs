//! The open file, on news the test gives; what it asks of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{A11yAuditRule, AppSpec, Cx, El, Env, Ime, Key, KeyEvent, Mods, Runtime, col, row};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::protocol::GitRange;
use snowkite_core::state::git::{OpenFile, Source};
use snowkite_core::words::t;

use super::comments::KEPT;
use crate::screens::git::panel::{GitPanel, beside};
use crate::testing::inks;
use crate::{Panel, Snowkite};

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn panels(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let ids = app.state.desk.held().to_vec();
    row().w_full().h_full().children(ids.iter().map(|id| col().key(format!("slot-{id}")).grow(1.0).min_w(0.0).h_full().child(GitPanel::of(app, id, cx))).collect::<Vec<_>>())
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(panels, app, cx)
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, given) in more.as_object().expect("an object") {
        value[key] = given.clone();
    }
    value
}

fn session(id: &str, more: Value) -> Value {
    with(json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": "/w", "turns": 1 }), more)
}

fn hello(sessions: &[Value]) -> Value {
    json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en", "gitSuggest": false } })
}

fn file(path: &str, status: &str, added: u64, removed: u64, patch: &str) -> Value {
    json!({ "path": path, "status": status, "added": added, "removed": removed, "patch": patch, "mine": true })
}

const PATH: &str = "/w/shop/billing.ts";
const BILLING: &str =
    "@@ -2,3 +2,3 @@ export function total\n   let sum = 0;\n-  sum += item.price;\n+  sum += item.price * item.quantity;\n@@ -40 +40 @@ rates\n export const VAT = 0.2;\n";

fn billing() -> Value {
    file("billing.ts", "modified", 1, 1, BILLING)
}

fn small(name: &str) -> Value {
    file(name, "added", 1, 0, "@@ -0,0 +1 @@\n+in here\n")
}

fn state(id: &str, files: &[Value]) -> Value {
    let repo = json!({ "root": "/w/shop", "name": "shop", "branch": "export", "base": "main", "onBase": false, "behind": 0, "unpushed": 0, "published": true,
        "remote": { "host": "github.com", "repo": "acme/shop" }, "files": files, "more": 0, "commits": [] });
    json!({ "t": "git", "sessionId": id, "state": { "repos": [repo] } })
}

const URL: &str = "https://github.com/acme/shop/pull/7";

fn thread(id: &str, side: &str, line: u64, resolved: bool) -> Value {
    json!({ "id": id, "path": "billing.ts", "line": line, "side": side, "resolved": resolved, "trusted": true,
        "comments": [{ "id": line, "author": "nadia", "body": format!("On **{side}** {line}"), "at": 0 }, { "id": line + 100, "author": "checker", "bot": true, "body": "Same here", "at": 0 }] })
}

fn pull_request(more: Value, pilot: Value) -> Value {
    let detail = json!({ "url": URL, "number": 7, "title": "Totals", "state": "open", "mine": true, "author": "alex", "root": "/w/shop", "headSha": "h1", "threads": [thread("T1", "new", 3, false), thread("T2", "old", 3, true)] });
    json!({ "t": "pr", "sessionId": "a", "url": URL, "detail": with(detail, more), "pilot": pilot })
}

impl Bench {
    /// Session "a", whose folder is /w, with these files not committed in /w/shop, the first one open.
    fn on(files: &[Value]) -> Self {
        let mut bench = Self::with(None);
        bench.says(&hello(&[session("a", json!({}))]));
        bench.says(&state("a", files));
        bench.open(files[0]["path"].as_str().unwrap());
        bench
    }

    /// A window on what the last start remembered, before the server speaks.
    fn with(kept: Option<Value>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut app = Snowkite::new(outbox, waiting, None, None);
        if let Some(kept) = kept {
            app.state.restore([(KEPT.to_owned(), kept)].into());
        }
        // with the keys of the window, which the shortcuts have too
        let mut spec = AppSpec::<Snowkite>::without_init("Snowkite", (1000., 800.), view);
        spec.on_key = Some(crate::key);
        let mut rt = spec.with_state(app).headless_runtime((1000., 800.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.set_wheel_glide(false);
        rt.frame(0.0);
        Self { rt, up, sent }
    }

    fn open_from(&mut self, path: &str, source: Source, line: Option<u64>) {
        self.rt.update(|app, _| app.state.git.open_file("a", Some(OpenFile { root: "/w/shop".into(), path: path.into(), source, line })));
        self.draw();
    }

    fn open(&mut self, path: &str) {
        self.open_from(path, Source::Work, None);
    }

    fn opened(&self) -> Option<&str> {
        self.rt.state.state.git.opened("a").map(|open| open.path.as_str())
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

    /// What left of these kinds since the last time.
    fn sent(&self, kinds: &[&str]) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).filter(|message| kinds.contains(&message["t"].as_str().unwrap_or_default())).collect()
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

    fn letter(&mut self, letter: &str) {
        self.press(Key::Text(letter.into()), Mods::default());
    }

    fn enter(&mut self) {
        self.press(Key::Enter, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.letter(&letter.to_string());
        }
    }

    fn pending(&self, id: &str) -> Vec<(u32, String)> {
        self.rt.state.git_code.comments.of(id).iter().map(|comment| (comment.line, comment.text.clone())).collect()
    }

    /// What a start later would find.
    fn kept(&self) -> Value {
        self.rt.state.state.desk.kept(KEPT).cloned().unwrap_or_default()
    }

    /// The first node whose name starts with `name`.
    fn node(&self, name: &str) -> Option<Value> {
        fn walk(node: &Value, name: &str) -> Option<Value> {
            if node["name"].as_str().is_some_and(|said| said.starts_with(name)) {
                return Some(node.clone());
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, name))
        }
        walk(&serde_json::from_str(&self.tree()).expect("a tree"), name)
    }

    /// Where what is named `name` is: left, top, right, bottom.
    #[track_caller]
    fn place(&self, name: &str) -> [f32; 4] {
        let node = self.node(name).unwrap_or_else(|| panic!("{name:?} is nowhere"));
        let at = |i: usize| node["bounds"][i].as_f64().unwrap() as f32;
        [at(0), at(1), at(0) + at(2), at(1) + at(3)]
    }

    fn is_disabled(&self, name: &str) -> bool {
        self.node(name).expect(name)["states"].as_array().is_some_and(|states| states.contains(&json!("disabled")))
    }

    fn toasts(&self) -> Vec<String> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect()
    }
}

#[test]
fn a_file_is_shown_with_its_counts_and_its_lines() {
    let bench = Bench::on(&[billing()]);
    bench.shows("1 lines added, 1 removed");
    bench.shows("  sum += item.price;");
    bench.shows("  sum += item.price * item.quantity;");
    bench.shows("⋯ export function total");
    bench.shows("⋯ rates");
    bench.shows("Comment on old line 3");
    bench.shows("Comment on line 40");
    // alone, it has no place among others
    bench.hides(t().git.code.next);
}

#[test]
fn a_file_read_from_its_first_line_has_no_gap_over_it() {
    let bench = Bench::on(&[small("a.ts")]);
    bench.shows("in here");
    bench.hides("⋯");
}

#[test]
fn no_control_is_without_a_name() {
    let mut bench = Bench::on(&[file("notes.md", "added", 3, 0, "@@ -0,0 +1,3 @@\n+# Notes\n+\n+end\n"), small("b.ts")]);
    bench.says(&pull_request(json!({ "threads": [thread("T1", "new", 1, false)] }), json!({})));
    bench.comment("new:1", "/w/shop/notes.md");
    let unnamed: Vec<_> = bench.rt.a11y_audit().into_iter().filter(|issue| issue.rule == A11yAuditRule::UnnamedControl).collect();
    assert!(unnamed.is_empty(), "{unnamed:#?}");
}

#[test]
fn what_has_no_line_says_why_and_a_cut_diff_that_it_is_cut() {
    snowkite_core::words::follow(Some("en"));
    let marked = |file: Value, key: &str| with(file, json!({ key: true }));
    let words = &t().session.changes;
    let bench = Bench::on(&[marked(file("logo.png", "modified", 0, 0, ""), "binary")]);
    bench.shows("Binary file.");
    let bench = Bench::on(&[marked(file("long.sql", "added", 9000, 0, ""), "truncated")]);
    bench.shows(words.too_long);
    let bench = Bench::on(&[marked(file("cut.txt", "added", 9000, 0, "@@ -0,0 +1,9000 @@\n+one\n"), "truncated")]);
    bench.shows(words.cut);
    bench.shows("9000 lines added, 0 removed");
    // an empty file, a mode changed: what became of it
    let bench = Bench::on(&[file("empty.txt", "deleted", 0, 0, "")]);
    bench.shows(t().git.work.status.get("deleted").unwrap());
}

#[test]
fn a_file_that_is_gone_says_so_and_one_not_read_yet_that_it_is_being_read() {
    let mut bench = Bench::on(&[billing()]);
    bench.says(&state("a", &[small("b.ts")]));
    bench.shows(t().git.code.gone);
    bench.sent(&[]);
    let branch = Source::Range(GitRange::Branch);
    bench.open_from("billing.ts", branch, None);
    bench.shows(t().git.code.reading);
    let asked = json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/shop", "range": { "kind": "branch" } });
    assert_eq!(bench.sent(&["gitFiles"]), std::slice::from_ref(&asked));
    // cut before it answers: asked again once back
    bench.hear(News::Gone);
    bench.says(&hello(&[session("a", json!({}))]));
    assert_eq!(bench.sent(&["gitFiles"]), std::slice::from_ref(&asked));
    bench.says(&json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/shop", "range": { "kind": "branch" }, "files": [billing()] }));
    bench.shows("  sum += item.price;");
    // the repository moved
    bench.says(&json!({ "t": "gitStale", "sessionId": "a" }));
    assert_eq!(bench.sent(&["gitFiles"]), [asked]);
}

fn long(count: usize) -> Value {
    let lines: String = (1..=count).map(|i| format!("+const value{i} = compute({i}, \"a string\") // and a comment\n")).collect();
    file("long.ts", "added", count as u64, 0, &format!("@@ -0,0 +1,{count} @@\n{lines}"))
}

#[test]
fn the_line_asked_for_is_in_sight_and_only_what_is_in_sight_is_built() {
    let mut bench = Bench::on(&[long(3000), billing()]);
    bench.shows("const value1 ");
    bench.hides("const value2000 ");
    bench.open_from("long.ts", Source::Work, Some(2000));
    let [_, top, _, bottom] = bench.place("const value2000 ");
    assert!(top > 200.0 && bottom < 650.0, "in the middle: {top} {bottom}");
    bench.hides("const value1 ");
    // gone to once: the user reads on
    for _ in 0..20 {
        bench.rt.wheel(500.0, 400.0, -700.0);
        bench.draw();
    }
    bench.hides("const value2000 ");
    bench.says(&json!({ "t": "session", "session": session("a", json!({ "turns": 2 })) }));
    bench.hides("const value2000 ");
}

#[test]
fn the_buttons_go_from_one_file_to_the_next_and_back() {
    let mut bench = Bench::on(&[billing(), small("b.ts"), small("c.ts")]);
    let words = &t().git.code;
    bench.shows(&(words.position)(1.0, 3.0));
    assert!(bench.is_disabled(words.previous) && !bench.is_disabled(words.next));
    bench.click("code-next");
    bench.click("code-next");
    assert_eq!(bench.opened(), Some("c.ts"));
    bench.shows(&(words.position)(3.0, 3.0));
    assert!(bench.is_disabled(words.next));
    bench.click("code-previous");
    assert_eq!(bench.opened(), Some("b.ts"));
    bench.click("code-back");
    assert_eq!(bench.opened(), None);
}

#[test]
fn the_keys_j_k_v_and_escape_do_as_the_buttons() {
    let mut bench = Bench::on(&[billing(), small("b.ts"), small("c.ts")]);
    let pressed = |bench: &Bench| bench.node(t().git.code.seen).unwrap()["states"].as_array().is_some_and(|states| states.contains(&json!("checked")));
    bench.letter("k");
    assert_eq!(bench.opened(), Some("billing.ts"), "nothing before the first");
    bench.letter("j");
    assert_eq!(bench.opened(), Some("b.ts"));
    bench.letter("k");
    assert_eq!(bench.opened(), Some("billing.ts"));
    // read: marked so, and on to the next
    assert!(!pressed(&bench));
    bench.letter("v");
    assert_eq!(bench.opened(), Some("b.ts"));
    bench.letter("k");
    assert!(pressed(&bench));
    bench.letter("v");
    assert_eq!(bench.opened(), Some("billing.ts"), "no longer read: it stays");
    assert!(!pressed(&bench));
    // a file changed since is to be read again
    bench.letter("v");
    bench.letter("k");
    assert!(pressed(&bench));
    bench.says(&state("a", &[file("billing.ts", "modified", 2, 1, &format!("{BILLING}+more\n")), small("b.ts")]));
    assert!(!pressed(&bench));
    bench.press(Key::Text("j".into()), Mods { alt: true, ..Mods::default() });
    assert_eq!(bench.opened(), Some("billing.ts"));
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.opened(), None);
    // closed, the letters are nobody's
    bench.letter("j");
    assert_eq!(bench.opened(), None);
}

#[test]
fn the_keys_are_the_fields_while_one_is_typed_in_and_a_dialogs_while_one_is_open() {
    let mut bench = Bench::on(&[billing(), small("b.ts")]);
    bench.comment("new:3", PATH);
    bench.types("jkv");
    assert_eq!(bench.opened(), Some("billing.ts"));
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.opened(), Some("billing.ts"), "Escape gave up the comment alone");
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    bench.draw();
    bench.letter("j");
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.opened(), Some("billing.ts"));
}

#[test]
fn the_keys_are_for_the_session_that_has_the_keyboard() {
    let mut bench = Bench::on(&[billing(), small("b.ts")]);
    bench.says(&hello(&[session("a", json!({})), session("b", json!({}))]));
    bench.rt.update(|app, tx| app.show_beside("b", tx));
    bench.draw();
    bench.letter("j");
    assert_eq!(bench.opened(), Some("billing.ts"));
}

#[test]
fn a_comment_is_kept_changed_and_removed() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("old:3", PATH);
    bench.types("why?");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
    bench.shows("1 comment");
    bench.click("code-edit");
    bench.types(" really");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "why? really".into())]);
    assert_eq!(bench.kept(), json!({ "a": [{ "path": PATH, "side": "old", "line": 3, "code": "  sum += item.price;", "text": "why? really" }] }));
    bench.click("code-remove");
    bench.hides("pending");
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
}

#[test]
fn shift_enter_makes_a_line_escape_and_the_button_give_up_and_an_emptied_field_takes_the_comment_away() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("one");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    bench.types("two");
    bench.click("code-keep");
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.click("code-edit");
    bench.types("three");
    bench.press(Key::Escape, Mods::default());
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.comment("new:2", PATH);
    bench.types("no");
    bench.click("code-cancel");
    assert_eq!(bench.pending("a"), [(3, "one\ntwo".into())]);
    bench.click("code-edit");
    for _ in 0..7 {
        bench.press(Key::Backspace, Mods::default());
    }
    bench.enter();
    assert!(bench.pending("a").is_empty());
}

#[test]
fn a_press_on_a_line_opens_its_field_and_the_keyboard_comes_back_to_the_line() {
    let mut bench = Bench::on(&[billing()]);
    let [left, top, _, bottom] = bench.place("  sum += item.price;");
    bench.rt.pointer_down(left + 20.0, f32::midpoint(top, bottom));
    bench.rt.frame(0.05);
    bench.rt.pointer_up(left + 20.0, f32::midpoint(top, bottom));
    bench.draw();
    bench.types("by hand");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "by hand".into())]);
    // Enter again opens it
    bench.enter();
    bench.types("!");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "by hand!".into())]);
}

#[test]
fn a_drag_across_the_lines_selects_their_code_and_opens_nothing() {
    let mut bench = Bench::on(&[billing()]);
    let (from, to) = (bench.place("  let sum = 0;"), bench.place("  sum += item.price * item.quantity;"));
    let clipboard = rune::clipboard::memory();
    bench.rt.use_clipboard(&clipboard);
    // from the first character of a line, past its sign, to beyond the end of another
    bench.rt.pointer_down(from[0] + 22.0, from[1] + 8.0);
    bench.rt.pointer_move(from[0] + 60.0, to[3] - 6.0);
    bench.rt.pointer_move(to[2] - 20.0, to[3] - 6.0);
    bench.rt.pointer_up(to[2] - 20.0, to[3] - 6.0);
    bench.draw();
    bench.press(Key::Command('c'), Mods::CMD);
    let copied = clipboard.text().expect("something copied").to_string();
    assert_eq!(copied, "  let sum = 0;\n  sum += item.price;\n  sum += item.price * item.quantity;");
    assert!(bench.rt.state.git_code.editing.is_none());
}

/// The words are those `composeReview` of the page gives for the same comments.
#[test]
fn three_comments_leave_as_one_message() {
    let mut bench = Bench::on(&[billing(), small("a.ts")]);
    bench.comment("new:3", PATH);
    bench.types("and tax?");
    bench.enter();
    bench.comment("old:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.click("code-next");
    bench.comment("new:1", "/w/shop/a.ts");
    bench.types("one");
    bench.press(Key::Enter, Mods { shift: true, ..Mods::default() });
    bench.types("two");
    bench.enter();
    bench.shows("3 comments on 2 files");
    bench.sent(&[]);
    bench.click("code-send");
    let text = "3 review comments on your changes, each with its file and line. Take them into account:\n\n1. shop/a.ts:1\n   > in here\n   one\n   two\n\n2. shop/billing.ts:3 (removed line, numbered as in the version before)\n   > sum += item.price;\n   why?\n\n3. shop/billing.ts:3\n   > sum += item.price * item.quantity;\n   and tax?";
    assert_eq!(bench.sent(&["send"]), [json!({ "t": "send", "sessionId": "a", "text": text })]);
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
    bench.hides("comments on");
}

#[test]
fn command_enter_in_the_field_keeps_it_and_sends_them_all() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("old:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.comment("new:3", PATH);
    bench.types("now");
    bench.sent(&[]);
    bench.press(Key::Enter, Mods::CMD);
    let sent = bench.sent(&["send"]);
    assert_eq!(sent.len(), 1);
    assert!(sent[0]["text"].as_str().unwrap().contains("why?") && sent[0]["text"].as_str().unwrap().contains("now"));
    assert!(bench.pending("a").is_empty());
}

#[test]
fn they_can_all_be_cleared() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("one");
    bench.enter();
    bench.comment("new:2", PATH);
    bench.types("two");
    bench.click("code-clear");
    assert!(bench.pending("a").is_empty());
    assert_eq!(bench.kept(), json!({}));
    bench.hides("pending");
}

#[test]
fn the_comments_wait_at_the_foot_of_the_panel_once_the_file_is_closed() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("half");
    bench.rt.update(|app, _| app.state.git.open_file("a", None));
    bench.draw();
    assert_eq!(bench.pending("a"), [(3, "half".into())], "what was typed is kept");
    bench.shows("1 comment");
    bench.sent(&[]);
    bench.click("code-send");
    assert_eq!(bench.sent(&["send"]).len(), 1);
}

#[test]
fn beside_the_file_the_panel_says_nothing_of_the_comments() {
    fn both(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        row().w_full().h_full().child(col().w(500.0).h_full().child(GitPanel::of(app, "a", cx))).child(col().w(400.0).h_full().child(beside(app, "a", cx)))
    }
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("one");
    bench.enter();
    let kept = bench.kept();
    let (outbox, _, _sent) = Outbox::kept();
    let (_, waiting) = unbounded();
    let mut app = Snowkite::new(outbox, waiting, None, None);
    app.state.restore([(KEPT.to_owned(), kept)].into());
    let mut rt = Runtime::new(app, |app: &Snowkite, cx: &mut Cx<Snowkite>| crate::frame(both, app, cx), (1000., 800.), Env::new(true, 1.0));
    for message in [hello(&[session("a", json!({}))]), state("a", &[billing()])] {
        rt.update(|app, tx| news(&message.to_string()).for_each(|one| app.hear(one, tx)));
    }
    rt.update(|app, _| app.state.git.open_file("a", Some(OpenFile { root: "/w/shop".into(), path: "billing.ts".into(), source: Source::Work, line: None })));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(rt.accessibility_json().to_string().matches("\"1 comment\"").count(), 1);
}

#[test]
fn a_file_changed_again_while_a_comment_is_written_keeps_the_field_or_the_comment() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("half");
    bench.says(&state("a", &[billing(), small("b")]));
    bench.types(" done");
    bench.shows("half done");
    // now its line is gone: what was typed waits, and still leaves with the others
    bench.says(&state("a", &[file("billing.ts", "modified", 1, 0, "@@ -90 +90 @@\n+new\n")]));
    assert_eq!(bench.pending("a"), [(3, "half done".into())]);
    bench.shows("1 comment");
    bench.sent(&[]);
    bench.click("code-send");
    assert!(bench.sent(&["send"])[0]["text"].as_str().unwrap().contains("half done"));
}

#[test]
fn another_line_another_file_or_another_session_keeps_what_was_typed() {
    let mut bench = Bench::on(&[billing(), small("b.ts")]);
    bench.says(&hello(&[session("a", json!({})), session("b", json!({}))]));
    bench.comment("old:3", PATH);
    bench.types("half a tho");
    bench.comment("new:3", PATH);
    bench.types("other");
    assert_eq!(bench.pending("a"), [(3, "half a tho".into())]);
    bench.click("code-next");
    assert_eq!(bench.pending("a"), [(3, "half a tho".into()), (3, "other".into())]);
    bench.comment("new:1", "/w/shop/b.ts");
    bench.types("third");
    // side by side the field stays; its window closed, what it says waits with the others
    bench.rt.update(|app, tx| app.show_beside("b", tx));
    bench.draw();
    bench.types("!");
    bench.rt.update(|app, tx| app.close("a", tx));
    bench.draw();
    assert_eq!(bench.pending("a"), [(3, "half a tho".into()), (3, "other".into()), (1, "third!".into())]);
}

#[test]
fn what_is_typed_is_found_at_the_next_start() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("cut sh");
    let mut next = Bench::with(Some(bench.kept()));
    next.says(&hello(&[session("a", json!({}))]));
    next.says(&state("a", &[billing()]));
    next.open("billing.ts");
    next.shows("cut sh");
    assert_eq!(next.pending("a"), [(3, "cut sh".into())]);
    // a session gone takes its comments with it
    next.says(&hello(&[session("b", json!({}))]));
    assert_eq!(next.kept(), json!({}));
}

#[test]
fn what_was_remembered_wrong_is_passed_over() {
    let kept = json!({ "a": [{ "path": PATH }, 3, { "path": PATH, "side": "new", "line": 3, "code": "", "text": "good" }], "b": "?" });
    let mut bench = Bench::with(Some(kept));
    bench.says(&hello(&[session("a", json!({}))]));
    assert_eq!(bench.pending("a"), [(3, "good".into())]);
}

#[test]
fn with_no_server_the_comments_stay_and_can_still_be_written() {
    let mut bench = Bench::on(&[billing()]);
    bench.comment("new:3", PATH);
    bench.types("half");
    bench.hear(News::Gone);
    bench.types(" and");
    bench.sent(&[]);
    bench.press(Key::Enter, Mods::CMD);
    assert_eq!(bench.pending("a"), [(3, "half and".into())]);
    bench.says(&hello(&[session("a", json!({}))]));
    assert_eq!(bench.pending("a"), [(3, "half and".into())]);
    assert!(bench.sent(&["send"]).is_empty(), "nothing goes by itself");
}

/// Sends one comment, and gives back the words it left in.
fn send_one(bench: &mut Bench) -> String {
    bench.comment("new:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.sent(&[]);
    bench.click("code-send");
    bench.sent(&["send"])[0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn comments_sent_as_the_server_goes_come_back_unless_it_had_them() {
    let mut bench = Bench::on(&[billing()]);
    let text = send_one(&mut bench);
    bench.hear(News::Gone);
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
    // it had them after all: the session has them waiting
    bench.says(&hello(&[session("a", json!({ "queued": [{ "id": "q", "text": text }] }))]));
    assert!(bench.pending("a").is_empty());

    // seen in the session first: they do not come back
    send_one(&mut bench);
    bench.says(&json!({ "t": "session", "session": session("a", json!({ "queued": [{ "id": "q", "text": text }] })) }));
    bench.hear(News::Gone);
    assert!(bench.pending("a").is_empty());
}

#[test]
fn a_way_out_closed_before_the_window_knows_it_loses_nothing() {
    let mut bench = Bench::on(&[billing()]);
    bench.up.store(false, Ordering::SeqCst);
    bench.comment("new:3", PATH);
    bench.types("why?");
    bench.enter();
    bench.click("code-send");
    bench.hear(News::Gone);
    assert_eq!(bench.pending("a"), [(3, "why?".into())]);
}

#[test]
fn a_session_not_written_to_from_here_takes_no_comment() {
    let mut bench = Bench::with(None);
    let device = json!({ "id": "p", "name": "Phone", "scope": { "messages": ["git"], "preferences": [] } });
    bench.says(&with(hello(&[session("a", json!({}))]), json!({ "device": device })));
    bench.says(&state("a", &[billing()]));
    bench.open("billing.ts");
    bench.shows("  sum += item.price;");
    bench.hides("Comment on");
}

fn whole_branch(bench: &mut Bench) {
    bench.open_from("billing.ts", Source::Range(GitRange::Branch), None);
    bench.says(&json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/shop", "range": { "kind": "branch" }, "files": [billing()] }));
}

#[test]
fn the_threads_of_the_pull_request_are_at_their_line() {
    let mut bench = Bench::on(&[billing()]);
    bench.says(&pull_request(json!({}), json!({})));
    bench.hides("nadia");
    whole_branch(&mut bench);
    bench.shows("nadia");
    bench.shows("On new 3");
    bench.shows("On old 3");
    bench.shows("Same here");
    bench.shows(t().git.code.settled);
    let below = |bench: &Bench, words: &str| bench.place(words)[1];
    assert!(below(&bench, "On old 3") > below(&bench, "  sum += item.price;") && below(&bench, "On old 3") < below(&bench, "  sum += item.price * item.quantity;"));
    assert!(below(&bench, "On new 3") > below(&bench, "  sum += item.price * item.quantity;"));
    assert!(bench.rt.presented("code-answer-T1").is_some() && bench.rt.presented("code-answer-T2").is_none());
}

#[test]
fn an_answer_leaves_once_and_stays_when_it_failed() {
    let mut bench = Bench::on(&[billing()]);
    bench.says(&pull_request(json!({}), json!({})));
    whole_branch(&mut bench);
    bench.click("code-answer-T1");
    bench.enter();
    assert!(bench.sent(&["prAct"]).is_empty(), "nothing typed");
    bench.rt.ime(Ime::Commit("Done jkv".into()));
    bench.draw();
    assert_eq!(bench.opened(), Some("billing.ts"));
    bench.enter();
    let sent = bench.sent(&["prAct"]);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["action"], json!({ "kind": "reply", "thread": "T1", "text": "Done jkv", "resolve": false }));
    bench.click("code-answer-send-T1");
    assert!(bench.sent(&["prAct"]).is_empty(), "on its way");
    // refused: said, and still there
    bench.says(&json!({ "t": "gitDone", "id": sent[0]["id"], "outcome": { "ok": false, "why": "not allowed" } }));
    assert_eq!(bench.toasts(), ["not allowed"]);
    bench.shows("Done jkv");
    // cut in the middle: nothing is lost, nothing leaves by itself
    bench.click("code-answer-send-T1");
    bench.sent(&[]);
    bench.hear(News::Gone);
    bench.says(&hello(&[session("a", json!({}))]));
    bench.shows("Done jkv");
    assert!(bench.sent(&["prAct"]).is_empty());
    bench.click("code-answer-send-T1");
    let sent = bench.sent(&["prAct"]);
    bench.says(&json!({ "t": "gitDone", "id": sent[0]["id"], "outcome": { "ok": true } }));
    bench.hides("Done jkv");
}

#[test]
fn a_pull_request_that_ended_takes_no_answer_and_one_read_elsewhere_no_comment() {
    let mut bench = Bench::on(&[billing()]);
    let source = Source::Pr(URL.into());
    bench.rt.update(|app, _| app.state.git.open_file("a", Some(OpenFile { root: String::new(), path: "billing.ts".into(), source, line: None })));
    bench.draw();
    assert_eq!(bench.sent(&["prFiles"]), [json!({ "t": "prFiles", "sessionId": "a", "url": URL })]);
    bench.says(&json!({ "t": "prFiles", "sessionId": "a", "url": URL, "files": [billing()] }));
    bench.says(&pull_request(json!({}), json!({})));
    bench.shows("On new 3");
    bench.hides("Comment on");
    assert!(bench.rt.presented("code-answer-T1").is_some());
    bench.says(&pull_request(json!({ "state": "merged" }), json!({})));
    bench.shows("On new 3");
    assert!(bench.rt.presented("code-answer-T1").is_none());
}

#[test]
fn a_fix_is_read_alone_or_with_the_whole_branch() {
    let mut bench = Bench::on(&[billing()]);
    let fix = json!({ "fix": { "status": "ready", "items": ["T1"], "from": "abc", "at": 0, "replies": {} } });
    bench.says(&pull_request(json!({}), fix));
    bench.hides(t().git.fix.only);
    whole_branch(&mut bench);
    bench.shows(t().git.fix.whole);
    let [left, top, right, bottom] = bench.place(t().git.fix.only);
    bench.rt.pointer_down(f32::midpoint(left, right), f32::midpoint(top, bottom));
    bench.rt.pointer_up(f32::midpoint(left, right), f32::midpoint(top, bottom));
    bench.draw();
    assert_eq!(bench.rt.state.state.git.opened("a").map(|open| open.source.clone()), Some(Source::Range(GitRange::Since { sha: "abc".into() })));
    assert!(bench.sent(&["gitFiles"]).iter().any(|asked| asked["range"] == json!({ "kind": "since", "sha": "abc" })));
}

/// Beside the conversation the file takes its place, and leaves it as it was.
#[test]
fn the_file_takes_the_place_of_the_conversation_and_gives_it_back_where_it_was() {
    let (outbox, _, _sent) = Outbox::kept();
    let mut window = crate::testing::Window::new(outbox);
    let said = |window: &mut crate::testing::Window, message: Value| {
        window.rt.update(|app, tx| news(&message.to_string()).for_each(|one| app.hear(one, tx)));
        (0..4).for_each(|_| window.frame());
    };
    said(&mut window, hello(&[session("a", json!({}))]));
    let events: Vec<Value> = (1..=80).map(|i| json!({ "seq": i, "at": i, "ev": { "k": "say", "who": "chef", "text": format!("## Part {i}\n\n- one\n- two") } })).collect();
    said(&mut window, json!({ "t": "log", "sessionId": "a", "events": events }));
    said(&mut window, state("a", &[billing()]));
    window.rt.click("head-git-a");
    (0..4).for_each(|_| window.frame());
    let [x, y, w, h] = window.rt.presented("conversation").expect("the conversation").0;
    window.rt.set_wheel_glide(false);
    window.rt.wheel(x + w / 2.0, y + h / 2.0, 900.0);
    for _ in 0..90 {
        window.rt.frame(1.0 / 60.0);
    }
    assert_eq!(window.rt.scroll_at_bottom("feed-a"), Some(false), "{:?} {x} {y} {w} {h}", window.rt.presented("feed-a"));
    (0..4).for_each(|_| window.frame());
    let tree = |window: &crate::testing::Window| window.rt.accessibility_json().to_string();
    // the rows drawn, and where
    let at = |window: &crate::testing::Window| (0..80).filter_map(|i| window.rt.presented(&format!("row-{i}")).map(|shown| (i, shown.0))).collect::<Vec<_>>();
    let read = at(&window);
    assert!(!read.is_empty());
    window.rt.click("git-open-billing.ts");
    (0..4).for_each(|_| window.frame());
    assert!(tree(&window).contains("sum += item.price;") && !tree(&window).contains("Part 7"));
    assert!(window.rt.presented("git-open-billing.ts").is_some(), "the panel stays beside");
    window.key(Key::Escape, false);
    (0..4).for_each(|_| window.frame());
    assert!(window.rt.state.state.git.opened("a").is_none());
    assert_eq!(at(&window), read, "where it was read");
    assert!(!tree(&window).contains("sum += item.price;"));
}

/// Run in release: `cargo test --release -p snowkite-rune`.
#[test]
#[cfg_attr(debug_assertions, ignore = "timed in a release build")]
fn five_thousand_lines_open_and_scroll_without_waiting() {
    let mut bench = Bench::on(&[small("a.ts"), long(5000)]);
    bench.rt.update(|app, _| app.state.git.open_file("a", Some(OpenFile { root: "/w/shop".into(), path: "long.ts".into(), source: Source::Work, line: None })));
    let start = Instant::now();
    bench.rt.frame(1.0 / 60.0);
    let opened = start.elapsed();
    bench.shows("const value1 ");
    let mut slowest = Duration::ZERO;
    for step in 0..600 {
        bench.rt.wheel(500.0, 400.0, if step < 300 { -700.0 } else { 700.0 });
        let start = Instant::now();
        bench.rt.update(|app, tx| {
            crate::poll(app, 1.0, tx);
        });
        bench.rt.frame(1.0 / 60.0);
        slowest = slowest.max(start.elapsed());
    }
    println!("opened in {opened:?}, slowest frame {slowest:?}");
    assert!(opened.as_millis() <= 50, "opened in {opened:?}");
    assert!(slowest.as_millis() <= 50, "a frame of {slowest:?}");
}

/// What was said in it is muted, whatever it says; what is still open is not.
#[test]
fn a_settled_thread_is_written_in_the_muted_colour() {
    let mut bench = Bench::on(&[billing()]);
    bench.says(&pull_request(json!({}), json!({})));
    whole_branch(&mut bench);
    let c = bench.rt.state.look.theme.colors;
    let mut names = inks(&bench.rt, "nadia");
    names.sort_by(|a, b| a.0.r.total_cmp(&b.0.r));
    assert_eq!(names, [(c.text_muted, 1.0), (c.text_secondary, 1.0)], "one settled, one open");
    assert_eq!(inks(&bench.rt, t().git.code.settled), [(c.text_muted, 1.0)]);
    let mut said = inks(&bench.rt, "Same here");
    said.sort_by(|a, b| a.0.r.total_cmp(&b.0.r));
    assert_eq!(said, [(c.text_muted, 1.0), (c.text, 1.0)]);
}

fn keep(bench: &mut Bench, key: &str) {
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.keep(key, json!(true))));
    bench.draw();
}

#[test]
fn two_columns_put_the_line_before_in_front_of_the_line_after_and_take_comments_on_both_sides() {
    let mut bench = Bench::on(&[billing()]);
    let drawn = |bench: &Bench, key: &str| bench.rt.elements().iter().any(|one| one.key.as_deref() == Some(key));
    assert!(!drawn(&bench, "before"));
    bench.click("code-view-a-trigger");
    bench.click("diffSplit");
    bench.press(Key::Escape, Mods::default());
    assert!(drawn(&bench, "before") && drawn(&bench, "after"));
    bench.comment("old:3", PATH);
    bench.types("why");
    bench.enter();
    bench.comment("new:3", PATH);
    bench.types("ok");
    bench.enter();
    assert_eq!(bench.pending("a"), [(3, "why".to_owned()), (3, "ok".to_owned())]);
}

#[test]
fn a_change_of_spaces_alone_is_left_out_when_asked() {
    let mut bench = Bench::on(&[file("billing.ts", "modified", 1, 1, "@@ -1 +1 @@\n-if (a) {\n+if (a)   {\n")]);
    bench.hides(t().git.code.only_blanks);
    keep(&mut bench, "diffBlanks");
    bench.shows(t().git.code.only_blanks);
}

#[test]
fn a_file_opens_in_an_editor_at_its_first_change() {
    let mut bench = Bench::with(None);
    bench.says(&with(hello(&[session("a", json!({}))]), json!({ "editors": [{ "id": "zed", "name": "Zed" }] })));
    bench.says(&state("a", &[billing()]));
    bench.open("billing.ts");
    bench.click("code-view-a-trigger");
    bench.click("open-zed");
    let wanted = json!({ "t": "openIn", "sessionId": "a", "target": "zed", "file": { "root": "/w/shop", "path": "billing.ts", "line": 3 } });
    assert_eq!(bench.sent(&["openIn"]), [wanted]);
}
