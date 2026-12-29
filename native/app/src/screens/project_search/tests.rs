//! The search in the files of a session in a whole window, on news the test gives.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{Outbox, news};
use snowkite_core::state::desk::{PanelView, ProjectSearch};
use snowkite_core::words::t;

use crate::Snowkite;

const CMD: Mods = Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE };

struct Bench {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

impl Bench {
    fn new() -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = crate::app(Snowkite::new(outbox, waiting, None, None)).headless_runtime((1100.0, 800.0), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, sent };
        bench.says(&json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Lina", "state": "wait", "cwd": "/w/garden", "turns": 1 }], "preferences": { "language": "en" } }));
        bench.rt.update(|app, tx| app.show("a", tx));
        bench.wait(0.1);
        bench
    }

    fn says(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.wait(0.02);
    }

    fn wait(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        for _ in 0..3 {
            self.rt.update(|app, tx| {
                let now = tx.clock();
                crate::poll(app, now, tx);
            });
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.wait(0.02);
    }

    fn types(&mut self, text: &str) {
        for letter in text.chars() {
            self.press(Key::Text(letter.to_string()), Mods::NONE);
        }
        self.wait(0.3);
    }

    fn asked(&self, kind: &str) -> Value {
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).filter(|value| value["t"] == kind).last().unwrap_or_default()
    }

    fn mode(&self) -> Option<ProjectSearch> {
        self.rt.state.state.desk.ui().project_search
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }
}

#[test]
fn a_file_is_opened_by_its_name() {
    let mut bench = Bench::new();
    bench.press(Key::Command('p'), CMD);
    assert_eq!(bench.mode(), Some(ProjectSearch::Files));
    bench.types("main");
    let asked = bench.asked("findPaths");
    assert_eq!((&asked["query"], &asked["filesOnly"], &asked["sessionId"]), (&json!("main"), &json!(true), &json!("a")));
    bench.says(&json!({ "t": "paths", "id": asked["id"], "query": "main", "paths": [{ "path": "src/main.rs", "folder": false }, { "path": "src/lib/main.ts", "folder": false }] }));
    assert!(bench.tree().contains("src/lib/main.ts"));
    bench.press(Key::Down, Mods::NONE);
    bench.press(Key::Enter, Mods::NONE);
    assert_eq!(bench.mode(), None);
    assert_eq!(bench.asked("readFile"), json!({ "t": "readFile", "sessionId": "a", "path": "src/lib/main.ts" }));
    assert_eq!(bench.rt.state.state.desk.ui().panel("a"), PanelView::Files);
}

#[test]
fn a_text_is_found_and_opened_at_its_line() {
    let mut bench = Bench::new();
    bench.press(Key::Command('f'), Mods { shift: true, ..CMD });
    assert_eq!(bench.mode(), Some(ProjectSearch::Text));
    bench.types("t");
    assert_eq!(bench.asked("searchText"), Value::Null);
    assert!(bench.tree().contains(t().search.project.too_short));
    bench.types("otal");
    let asked = bench.asked("searchText");
    assert_eq!((&asked["query"], &asked["sessionId"]), (&json!("total"), &json!("a")));
    let place = |path: &str, line: u64| json!({ "path": path, "line": line, "text": "const total = 1;", "start": 6, "length": 5 });
    bench.says(&json!({ "t": "textFound", "id": asked["id"], "sessionId": "a", "query": "total", "matches": [place("a.ts", 3), place("b.ts", 12)], "more": false }));
    assert!(bench.tree().contains(&(t().search.project.count)(2.0, 2.0, false)), "{}", bench.tree());
    bench.press(Key::Down, Mods::NONE);
    bench.press(Key::Enter, Mods::NONE);
    let asked = bench.rt.state.state.workspace.files.explorer("a").go_to.clone().unwrap();
    assert_eq!((asked.path.as_str(), asked.line, bench.mode()), ("b.ts", 12, None));
}

#[test]
fn tab_goes_from_one_way_to_the_other_and_keeps_what_was_typed() {
    let mut bench = Bench::new();
    bench.press(Key::Command('p'), CMD);
    bench.types("total");
    bench.press(Key::Tab, Mods::NONE);
    bench.wait(0.3);
    assert_eq!((bench.mode(), bench.asked("searchText")["query"].clone()), (Some(ProjectSearch::Text), json!("total")));
    bench.press(Key::Escape, Mods::NONE);
    assert_eq!(bench.mode(), None);
}

#[test]
fn what_is_typed_in_another_file_is_not_lost() {
    let mut bench = Bench::new();
    bench.rt.update(|app, tx| {
        let ((), effects) = app.state.edit(|state, effects| state.workspace.files.open("a", "a.ts", &state.store, effects));
        app.apply(effects, tx);
    });
    bench.says(&json!({ "t": "file", "sessionId": "a", "outcome": "read", "file": { "path": "a.ts", "text": "one", "version": "v1", "size": 3 } }));
    bench.rt.update(|app, tx| {
        let ((), effects) = app.state.edit(|state, effects| state.workspace.files.edit("a", "two", effects));
        app.apply(effects, tx);
    });
    bench.press(Key::Command('p'), CMD);
    bench.types("b");
    let asked = bench.asked("findPaths");
    bench.says(&json!({ "t": "paths", "id": asked["id"], "query": "b", "paths": [{ "path": "b.ts", "folder": false }] }));
    bench.press(Key::Enter, Mods::NONE);
    assert_eq!(bench.rt.state.state.workspace.files.explorer("a").file.as_ref().unwrap().draft.as_deref(), Some("two"));
    assert!(bench.mode().is_some());
}
