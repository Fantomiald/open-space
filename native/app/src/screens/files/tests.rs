//! The files of a session, on news the test gives; what is asked of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, News, Outbox, news};

use super::{Files, unsaved_files};
use crate::screens::shared::media::testing::Server;
use crate::{Panel, Snowkite};

const NONE: Mods = Mods::NONE;
/// The key of the shortcuts as the window gives it: Ctrl off macOS, which is both.
const CMD: Mods = Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE };
const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };
const ALT: Mods = Mods { alt: true, ..Mods::NONE };

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    col().w_full().h_full().child(Files::of(app, "a", cx))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn session(turns: u64) -> Value {
    json!({ "id": "a", "name": "Lina", "title": null, "state": "wait", "cwd": "/w/garden", "turns": turns })
}

fn file(path: &str, text: &str, version: &str) -> Value {
    json!({ "path": path, "text": text, "version": version, "size": text.len() })
}

impl Bench {
    /// The panel of a session whose folder has a few files, `more` in its hello.
    fn with(width: f32, more: Value) -> Self {
        Self::linked(width, more, None)
    }

    fn linked(width: f32, more: Value, link: Option<Link>) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, waiting, link, None), view, (width, 700.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        let mut hello = json!({ "t": "hello", "sessions": [session(1)], "preferences": { "language": "en" } });
        for (key, value) in more.as_object().expect("an object") {
            hello[key] = value.clone();
        }
        bench.says(hello);
        bench.lists("", &[("src", true), ("été 1.txt", false), ("main.rs", false), ("other.rs", false)]);
        bench
    }

    fn new() -> Self {
        Self::with(1000.0, json!({}))
    }

    /// `main.rs` open, with this text.
    fn editing(text: &str) -> Self {
        let mut bench = Self::new();
        bench.opens("main.rs", text, "v1");
        bench.click("input");
        bench.key(Key::Home, CMD);
        bench.sent();
        bench
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn lists(&mut self, folder: &str, entries: &[(&str, bool)]) {
        let entries: Vec<Value> = entries.iter().map(|(name, folder)| json!({ "name": name, "folder": folder })).collect();
        self.says(json!({ "t": "folder", "sessionId": "a", "folder": folder, "entries": entries }));
    }

    fn gives(&mut self, file: Value, outcome: &str) {
        self.says(json!({ "t": "file", "sessionId": "a", "file": file, "outcome": outcome }));
    }

    fn opens(&mut self, path: &str, text: &str, version: &str) {
        self.click(&row(path));
        self.gives(file(path, text, version), "read");
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    fn focus(&mut self, key: &str) {
        self.rt.update(|_, tx| tx.focus(key, true));
        self.draw();
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()), NONE);
        }
    }

    /// What was asked since the last time, but what other places ask by themselves.
    fn sent(&self) -> Vec<Value> {
        let own = ["listFolder", "readFile", "writeFile", "fileAction", "revealFile"];
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("JSON")).filter(|message| own.iter().any(|kind| message["t"] == *kind)).collect()
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    fn all(&self, role: &str) -> Vec<Value> {
        fn walk(node: &Value, role: &str, found: &mut Vec<Value>) {
            if node["role"] == role {
                found.push(node.clone());
            }
            for child in node["children"].as_array().into_iter().flatten() {
                walk(child, role, found);
            }
        }
        let mut found = vec![];
        walk(&self.tree(), role, &mut found);
        found
    }

    fn names(&self, role: &str) -> Vec<String> {
        self.all(role).iter().map(|node| node["name"].as_str().unwrap_or_default().to_owned()).collect()
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().to_string().contains(words)
    }

    /// Opens a file at a line, as an error of an app does.
    fn goes(&mut self, path: &str, line: u64) -> bool {
        let mut opened = false;
        self.rt.update(|app, tx| super::act(app, tx, |files, store, effects| opened = files.open_at("a", path, line, store, effects)));
        self.draw();
        opened
    }

    /// The line the caret is on, from 1, and whether it is in sight, under the space above the text.
    fn line(&self) -> (usize, bool) {
        let editor = self.rt.state.files.views["a"].editor.as_ref().expect("an editor");
        let top = editor.layout.scroll_offset()[1];
        let seen = editor.layout.position_for_byte(editor.edit.focus).is_some_and(|[_, y]| y + 8.0 >= top && y < top + editor.size.1);
        (editor.edit.line_of_byte(editor.edit.focus) + 1, seen)
    }

    fn text(&self) -> &str {
        &self.rt.state.files.views["a"].editor.as_ref().expect("an editor").edit.text
    }

    fn selected(&self) -> &str {
        self.rt.state.files.views["a"].editor.as_ref().expect("an editor").edit.selected()
    }

    fn draft(&self) -> Option<&str> {
        self.rt.state.state.workspace.files.explorer("a").file.as_ref().and_then(|file| file.draft.as_deref())
    }
}

fn row(path: &str) -> String {
    super::tree::key_of("a", path)
}

#[test]
fn the_tree_unfolds_and_is_walked_with_the_arrows() {
    let mut bench = Bench::new();
    assert_eq!(bench.sent()[0], json!({ "t": "listFolder", "sessionId": "a", "folder": "" }));
    assert_eq!(bench.names("tree-item"), ["src", "été 1.txt", "main.rs", "other.rs"]);
    bench.focus("files-a-tree");
    bench.key(Key::Down, NONE);
    bench.key(Key::Home, NONE);
    bench.key(Key::Right, NONE);
    assert_eq!(bench.sent(), [json!({ "t": "listFolder", "sessionId": "a", "folder": "src" })]);
    bench.lists("src", &[("lib.rs", false)]);
    assert_eq!(bench.names("tree-item"), ["src", "lib.rs", "été 1.txt", "main.rs", "other.rs"]);
    bench.key(Key::Right, NONE);
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.sent(), [json!({ "t": "readFile", "sessionId": "a", "path": "src/lib.rs" })]);
    bench.key(Key::Left, NONE);
    bench.key(Key::Left, NONE);
    assert_eq!(bench.names("tree-item").len(), 4, "folded from its line");
}

#[test]
fn a_line_has_its_buttons_when_it_is_pointed_at() {
    let mut bench = Bench::new();
    let there = |bench: &Bench, path: &str| bench.rt.find(&format!("{}-remove", row(path))).is_some();
    assert!(!there(&bench, "main.rs"));
    let (x, y) = bench.rt.find(&row("main.rs")).unwrap();
    bench.rt.pointer_move(x, y);
    bench.draw();
    assert!(there(&bench, "main.rs") && !there(&bench, "other.rs"));
    bench.click(&format!("{}-rename", row("main.rs")));
    assert_eq!(bench.names("text-input"), ["Name"]);
}

#[test]
fn a_file_is_made_renamed_and_thrown_away_from_its_line() {
    let mut bench = Bench::new();
    bench.sent();
    bench.click("files-a-new-file");
    bench.types("note é.md");
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.sent(), [json!({ "t": "fileAction", "sessionId": "a", "action": { "kind": "newFile", "folder": "", "name": "note é.md" } })]);

    bench.click(&row("main.rs"));
    bench.sent();
    bench.key(Key::Function(2), NONE);
    bench.types("lib");
    bench.key(Key::Enter, NONE);
    let renamed = json!({ "t": "fileAction", "sessionId": "a", "action": { "kind": "rename", "path": "main.rs", "name": "lib.rs" } });
    assert_eq!(bench.sent(), [renamed], "the name without its end was selected");

    bench.lists("", &[("lib.rs", false)]);

    // given up, and the same name
    for last in [Key::Escape, Key::Enter] {
        bench.focus("files-a-tree");
        bench.key(Key::Function(2), NONE);
        assert_eq!(bench.names("text-input").len(), 1, "{:?}", bench.names("text-input"));
        bench.key(last, NONE);
        assert!(bench.names("text-input").is_empty());
    }
    assert!(bench.sent().is_empty());

    bench.focus("files-a-tree");
    bench.key(Key::Delete, NONE);
    assert!(bench.reads("Move lib.rs to the Trash?"), "{}", bench.tree());
    assert!(bench.sent().is_empty(), "nothing goes before the yes");
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.sent(), [json!({ "t": "fileAction", "sessionId": "a", "action": { "kind": "delete", "path": "lib.rs" } })]);
}

#[test]
fn a_text_is_saved_with_its_version_and_undone_after() {
    let mut bench = Bench::editing("one\n");
    bench.types("x");
    assert_eq!(bench.draft(), Some("xone\n"));
    assert!(bench.names("button").iter().any(|name| name == "Save"));
    bench.key(Key::Command('s'), CMD);
    assert_eq!(bench.sent(), [json!({ "t": "writeFile", "sessionId": "a", "path": "main.rs", "text": "xone\n", "version": "v1" })]);
    bench.types("y");
    bench.gives(file("main.rs", "xone\n", "v2"), "saved");
    assert_eq!(bench.draft(), Some("xyone\n"), "typed while it saved");
    bench.key(Key::Command('z'), CMD);
    bench.key(Key::Command('z'), CMD);
    assert_eq!(bench.text(), "one\n", "undone past the save");
    assert_eq!(bench.draft(), Some("one\n"));
}

#[test]
fn a_file_changed_meanwhile_asks_whose_text_stays() {
    for mine in [true, false] {
        let mut bench = Bench::editing("one");
        bench.types("x");
        bench.click("files-a-save");
        bench.gives(file("main.rs", "theirs", "v9"), "conflict");
        assert_eq!(bench.all("alert").len(), 1);
        bench.sent();
        bench.key(Key::Command('s'), CMD);
        assert!(bench.sent().is_empty(), "not saved over before the choice");
        bench.click(if mine { "files-a-mine" } else { "files-a-disk" });
        assert!(bench.all("alert").is_empty());
        if mine {
            assert_eq!(bench.sent(), [json!({ "t": "writeFile", "sessionId": "a", "path": "main.rs", "text": "xone", "version": "v9" })]);
        } else {
            assert_eq!((bench.text(), bench.draft()), ("theirs", None));
            assert!(bench.sent().is_empty());
        }
    }
}

#[test]
fn what_was_typed_is_kept_when_another_file_is_opened() {
    let mut bench = Bench::editing("one");
    bench.types("x");
    bench.opens("other.rs", "two", "w1");
    assert_eq!(bench.text(), "two");
    assert_eq!(bench.names("image"), ["Changed, not saved yet"], "its dot stays in the tree");
    bench.opens("main.rs", "one", "v1");
    assert_eq!((bench.text(), bench.draft()), ("xone", Some("xone")));
    assert!(bench.all("alert").is_empty());
    // and when the session wrote it meanwhile, it is asked
    bench.opens("other.rs", "two", "w1");
    bench.opens("main.rs", "theirs", "v2");
    assert_eq!(bench.draft(), Some("xone"));
    assert_eq!(bench.all("alert").len(), 1);
}

#[test]
fn what_is_not_saved_is_named_until_it_is() {
    let mut bench = Bench::editing("one");
    assert!(unsaved_files(&bench.rt.state).is_empty());
    bench.types("x");
    assert_eq!(unsaved_files(&bench.rt.state), ["main.rs"]);
    bench.opens("other.rs", "two", "w1");
    bench.click("input");
    bench.key(Key::Home, CMD);
    bench.types("y");
    assert_eq!(unsaved_files(&bench.rt.state), ["main.rs", "other.rs"]);
    bench.key(Key::Command('s'), CMD);
    bench.gives(file("other.rs", "ytwo", "w2"), "saved");
    assert_eq!(unsaved_files(&bench.rt.state), ["main.rs"]);
}

#[test]
fn a_file_not_in_utf8_is_shown_and_never_written() {
    let mut bench = Bench::new();
    bench.click(&row("main.rs"));
    let mut legacy = file("main.rs", "caf\u{fffd}", "v1");
    legacy["notUtf8"] = true.into();
    bench.gives(legacy, "read");
    assert!(bench.reads("Read only"), "{}", bench.tree());
    bench.sent();
    bench.types("x");
    bench.key(Key::Command('s'), CMD);
    assert_eq!(bench.draft(), None);
    assert!(bench.sent().iter().all(|message| message["t"] != "writeFile"));
}

#[test]
fn it_reads_again_at_the_end_of_a_turn_but_never_over_what_is_typed() {
    let mut bench = Bench::editing("one");
    bench.says(json!({ "t": "session", "session": session(2) }));
    let asked: Vec<Value> = bench.sent().iter().map(|message| message["t"].clone()).collect();
    assert_eq!(asked, ["listFolder", "readFile"]);
    bench.gives(file("main.rs", "after", "v2"), "read");
    assert_eq!(bench.text(), "after");
    bench.click("input");
    bench.types("x");
    bench.says(json!({ "t": "session", "session": session(3) }));
    let asked: Vec<Value> = bench.sent().iter().map(|message| message["t"].clone()).collect();
    assert_eq!(asked, ["listFolder"]);
}

#[test]
fn a_file_opened_while_the_server_is_gone_leaves_what_is_typed_alone() {
    let mut bench = Bench::editing("one");
    bench.types("x");
    bench.up.store(false, Ordering::SeqCst);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.click(&row("other.rs"));
    assert_eq!(bench.draft(), Some("xone"), "it stays open");
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": [session(1)], "preferences": { "language": "en" } }));
    bench.click("input");
    bench.types("y");
    let text = bench.text().to_owned();
    bench.key(Key::Command('s'), CMD);
    bench.gives(file("main.rs", &text, "v2"), "saved");
    assert_eq!((bench.text(), bench.draft()), (text.as_str(), None), "what was typed before is not put back over the save");
}

#[test]
fn a_file_on_its_way_is_asked_again_once_the_server_is_back() {
    let mut bench = Bench::new();
    bench.click(&row("main.rs"));
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    bench.sent();
    bench.says(json!({ "t": "hello", "sessions": [session(1)], "preferences": { "language": "en" } }));
    assert!(bench.sent().contains(&json!({ "t": "readFile", "sessionId": "a", "path": "main.rs" })));
}

#[test]
fn a_linked_phone_reads_and_writes_nothing() {
    let mut bench = Bench::new();
    bench.says(json!({ "t": "deviceScope", "scope": { "messages": ["listFolder", "readFile"], "preferences": [], "full": false } }));
    bench.opens("main.rs", "one", "v1");
    bench.click("input");
    bench.types("x");
    bench.key(Key::Tab, NONE);
    assert_eq!((bench.text(), bench.draft()), ("one", None));
    assert_eq!(bench.names("button"), ["Refresh"]);
    bench.sent();
    bench.focus("files-a-tree");
    bench.key(Key::Delete, NONE);
    bench.key(Key::Function(2), NONE);
    assert!(bench.sent().is_empty() && bench.all("dialog").is_empty() && bench.names("text-input").is_empty());
}

#[test]
fn a_save_cut_short_can_be_made_again() {
    let mut bench = Bench::editing("one");
    bench.types("x");
    bench.key(Key::Command('s'), CMD);
    bench.up.store(false, Ordering::SeqCst);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    assert_eq!(bench.draft(), Some("xone"));
    assert!(bench.names("button").iter().any(|name| name == "Save"));
}

#[test]
fn what_is_no_text_says_why() {
    for (why, words) in [("tooBig", "too long"), ("binary", "No preview"), ("missing", "not there any more")] {
        let mut bench = Bench::new();
        bench.click(&row("main.rs"));
        bench.gives(json!({ "path": "main.rs", "text": null, "unreadable": why, "version": "", "size": 5_000_000 }), "read");
        assert!(bench.reads(words), "{why}: {}", bench.tree());
        assert_eq!(bench.names("button").iter().filter(|name| name.contains("Finder") || name.contains("Explorer")).count(), if why == "missing" { 0 } else { 2 });
    }
}

#[test]
fn a_file_the_server_refuses_does_not_stay_on_its_way() {
    let mut bench = Bench::new();
    bench.click(&row("main.rs"));
    assert!(bench.names("status").iter().any(|name| name == "Loading…"), "{:?}", bench.names("status"));
    bench.says(json!({ "t": "toast", "kind": "error", "text": "This path leaves the folder." }));
    assert!(!bench.names("status").iter().any(|name| name == "Loading…"));
    assert!(bench.rt.find("files-a-file").is_none(), "{}", bench.tree());
}

#[test]
fn a_narrow_window_shows_the_tree_or_the_file() {
    let mut bench = Bench::with(500.0, json!({}));
    bench.opens("main.rs", "one", "v1");
    assert!(bench.all("tree-item").is_empty() && bench.reads("Contents of main.rs"), "{}", bench.tree());
    bench.click("files-a-back");
    assert_eq!(bench.all("tree-item").len(), 4);
}

#[test]
fn it_is_searched_and_replaced() {
    let mut bench = Bench::editing("cat dog cat\nCat");
    bench.key(Key::Command('f'), CMD);
    bench.types("cat");
    assert_eq!(bench.rt.state.files.views["a"].editor.as_ref().unwrap().found, [0..3, 8..11, 12..15]);
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.selected(), "cat");
    bench.key(Key::Enter, SHIFT);
    assert_eq!(bench.selected(), "Cat", "it goes round");
    bench.click("files-a-case");
    assert_eq!(bench.rt.state.files.views["a"].editor.as_ref().unwrap().found.len(), 2);
    bench.click("files-a-replace");
    bench.types("cow");
    bench.key(Key::Enter, NONE);
    assert_eq!((bench.text(), bench.selected()), ("cat dog cat\nCat", "cat"), "found first");
    bench.key(Key::Enter, NONE);
    assert_eq!((bench.text(), bench.selected()), ("cow dog cat\nCat", "cat"));
    bench.click("files-a-case");
    bench.click("files-a-replace-all");
    assert_eq!(bench.text(), "cow dog cow\ncow");
    assert_eq!(bench.draft(), Some("cow dog cow\ncow"));
    bench.click("input");
    bench.key(Key::Command('z'), CMD);
    assert_eq!(bench.text(), "cow dog cat\nCat", "all at once");
    bench.key(Key::Escape, NONE);
    assert!(!bench.names("text-input").iter().any(|name| name == "Find"));
}

#[test]
fn what_is_typed_before_the_search_has_the_keyboard_is_for_it() {
    let mut bench = Bench::editing("a cat");
    // no frame between them
    bench.rt.key(KeyEvent { key: Key::Command('f'), mods: CMD });
    bench.rt.key(KeyEvent { key: Key::Text("c".into()), mods: NONE });
    bench.draw();
    bench.types("at");
    assert_eq!((bench.text(), bench.draft()), ("a cat", None));
    assert_eq!(bench.rt.state.files.views["a"].editor.as_ref().unwrap().found.first(), Some(&(2..5)));
}

#[test]
fn a_line_is_gone_to() {
    let mut bench = Bench::editing("one\ntwo\nthree");
    bench.key(Key::Command('g'), Mods { alt: true, ..CMD });
    bench.types("3");
    bench.key(Key::Enter, NONE);
    bench.types("x");
    assert_eq!(bench.text(), "one\ntwo\nxthree");
}

#[test]
fn the_keys_of_the_editor_work_on_lines() {
    let mut bench = Bench::editing("a\nb\n");
    bench.key(Key::Down, ALT);
    assert_eq!(bench.text(), "b\na\n");
    bench.key(Key::Tab, NONE);
    assert_eq!(bench.text(), "b\n  a\n");
    bench.key(Key::Tab, SHIFT);
    bench.key(Key::Command('/'), CMD);
    assert_eq!(bench.text(), "b\n// a\n");
    bench.key(Key::Command('k'), Mods { shift: true, ..CMD });
    assert_eq!(bench.text(), "b\n");
    bench.key(Key::Command('z'), CMD);
    assert_eq!(bench.text(), "b\n// a\n", "one step each");
}

#[test]
fn brackets_close_and_code_goes_further_in() {
    let mut bench = Bench::editing("");
    bench.types("fn a() {");
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.text(), "fn a() {\n  \n}");
    bench.types("(");
    assert_eq!(bench.text(), "fn a() {\n  ()\n}");
    bench.key(Key::Backspace, NONE);
    assert_eq!(bench.text(), "fn a() {\n  \n}");
}

#[test]
fn a_word_of_the_text_is_proposed_and_taken() {
    let mut bench = Bench::new();
    bench.lists("", &[("app.ts", false)]);
    bench.opens("app.ts", "const session = 1;\n", "v1");
    bench.click("input");
    bench.key(Key::End, CMD);
    bench.types("ses");
    assert_eq!(bench.names("list-box-option"), ["session"]);
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.text(), "const session = 1;\nsession");
    assert!(bench.names("list-box-option").is_empty());
    bench.types(" // con");
    assert!(bench.names("list-box-option").is_empty(), "not in a comment");
}

#[test]
fn a_block_folds_and_opens_again_when_something_is_found_in_it() {
    let mut bench = Bench::editing("fn a() {\n  one\n}\n");
    let folded = |bench: &Bench| bench.rt.state.files.views["a"].editor.as_ref().unwrap().folds.iter().filter(|fold| fold.collapsed).count();
    bench.key(Key::Command('['), Mods { alt: true, ..CMD });
    assert_eq!(folded(&bench), 1);
    bench.key(Key::Command('f'), CMD);
    bench.types("one");
    bench.key(Key::Enter, NONE);
    assert_eq!((folded(&bench), bench.selected()), (0, "one"));
}

#[test]
fn the_width_of_the_tree_is_kept() {
    let mut bench = Bench::new();
    bench.opens("main.rs", "one", "v1");
    bench.focus("files-a-split");
    bench.key(Key::Right, NONE);
    assert_eq!(bench.rt.state.state.desk.kept("filesTree"), Some(&json!(256.0)));
}

/// 2 × 1: a red pixel, a blue one.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 207, 0,
    4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn a_picture_and_a_pdf_are_shown_in_place_and_a_lost_one_says_so() {
    let server = Server::start(&[("/files/a/photo%20%C3%A9.png?v=2", PNG), ("/files/a/doc.pdf?v=4", b"%PDF-1.4")]);
    let mut bench = Bench::linked(1000.0, json!({}), Some(server.link()));
    bench.lists("", &[("photo é.png", false), ("doc.pdf", false), ("gone.png", false)]);
    let waits = |bench: &mut Bench, what: &str, there: &dyn Fn(&Bench) -> bool| {
        let end = Instant::now() + Duration::from_secs(10);
        while !there(bench) {
            assert!(Instant::now() < end, "{what} never came: {:?} {:?}", bench.names("label"), server.heard.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
            bench.draw();
        }
    };
    let binary = |path: &str| json!({ "path": path, "text": null, "unreadable": "binary", "version": "", "size": 60 });
    bench.click(&row("photo é.png"));
    bench.gives(binary("photo é.png"), "read");
    waits(&mut bench, "the picture", &|bench| bench.reads("2 × 1 · 0.1 kB"));
    assert!(bench.names("image").contains(&"photo é.png".to_owned()));
    bench.click(&row("doc.pdf"));
    bench.gives(binary("doc.pdf"), "read");
    waits(&mut bench, "the PDF", &|bench| bench.names("document").contains(&"doc.pdf".to_owned()));
    bench.click(&row("gone.png"));
    bench.gives(binary("gone.png"), "read");
    waits(&mut bench, "the reason", &|bench| bench.reads("No preview"));
}

fn long() -> String {
    (1..=400).map(|line| format!("line {line}")).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_file_opens_at_the_line_asked_for_with_the_keyboard_there() {
    for (asked, line) in [(1, 1), (240, 240), (400, 400), (9000, 400)] {
        let mut bench = Bench::new();
        assert!(bench.goes("main.rs", asked));
        assert_eq!(bench.sent().last(), Some(&json!({ "t": "readFile", "sessionId": "a", "path": "main.rs" })));
        bench.gives(file("main.rs", &long(), "v1"), "read");
        assert_eq!(bench.line(), (line, true), "line {asked}");
        bench.types("x");
        assert!(bench.text().contains(&format!("xline {line}")), "the keys go there");
    }
}

#[test]
fn the_same_line_asked_twice_is_shown_twice_and_a_new_reading_does_not_go_back_to_it() {
    let mut bench = Bench::new();
    bench.opens("main.rs", &long(), "v1");
    assert!(bench.goes("main.rs", 240));
    assert_eq!(bench.line(), (240, true));
    bench.focus("files-a-tree");
    bench.click("input");
    bench.key(Key::Home, CMD);
    assert_eq!(bench.line(), (1, true));
    assert!(bench.goes("main.rs", 240));
    assert_eq!(bench.line(), (240, true));
    bench.key(Key::Home, CMD);
    bench.gives(file("main.rs", &format!("new\n{}", long()), "v2"), "read");
    assert_eq!(bench.line().0, 1);
}

#[test]
fn a_line_asked_from_a_narrow_window_or_before_the_panel_shows_waits_for_it() {
    let mut bench = Bench::with(500.0, json!({}));
    bench.opens("main.rs", &long(), "v1");
    bench.click("files-a-back");
    bench.goes("main.rs", 240);
    assert!(bench.all("tree-item").is_empty(), "the file, not the tree");
    assert_eq!(bench.line(), (240, true));
}

#[test]
fn a_line_of_an_svg_waits_for_its_code_to_show() {
    let mut bench = Bench::new();
    bench.lists("", &[("logo.svg", false)]);
    bench.goes("logo.svg", 240);
    bench.gives(file("logo.svg", &long(), "v1"), "read");
    assert_eq!(bench.line().0, 1);
    bench.click("files-a-code");
    assert_eq!(bench.line(), (240, true));
}

#[test]
fn without_a_file_the_tree_has_the_whole_width() {
    let mut bench = Bench::new();
    let width = |bench: &Bench| bench.rt.presented("files-a-tree").expect("the tree").0[2];
    assert!(width(&bench) > 900.0 && bench.rt.find("files-a-split").is_none());
    bench.opens("main.rs", "one", "v1");
    assert!(width(&bench) < 300.0 && bench.rt.find("files-a-split").is_some());
}

/// Through the keys of the editor, on a file that mixes both endings, then on a Windows one.
#[test]
fn the_line_keys_keep_every_line_whole_whatever_ends_it() {
    let mut bench = Bench::editing("one\r\ntwo\né\nz");
    bench.key(Key::Down, NONE);
    bench.key(Key::Down, ALT);
    assert_eq!(bench.text(), "one\r\né\ntwo\nz");
    bench.key(Key::Command('k'), Mods { shift: true, ..CMD });
    assert_eq!(bench.text(), "one\r\né\nz");

    let mut bench = Bench::new();
    bench.lists("", &[("notes.md", false)]);
    bench.opens("notes.md", "- a\r\nb", "v1");
    bench.click("input");
    bench.key(Key::Home, CMD);
    bench.key(Key::End, NONE);
    bench.key(Key::Enter, NONE);
    assert_eq!(bench.text(), "- a\r\n- \r\nb");
}
