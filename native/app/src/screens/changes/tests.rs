//! The short diff, headless.

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Runtime, col};
use serde_json::json;
use snowkite_core::Part;
use snowkite_core::net::link::{Outbox, news};
use snowkite_core::protocol::{DiffHunk, FileDiff};

use crate::Snowkite;

fn edited(lines: usize) -> FileDiff {
    let lines = (0..lines).map(|i| format!("+const v{i} = 1;")).collect::<Vec<_>>();
    FileDiff { path: "src/a.ts".into(), created: false, added: lines.len() as u64, removed: 0, hunks: vec![DiffHunk { old_start: 1, new_start: 1, lines }], truncated: true }
}

#[test]
fn a_short_diff_shows_forty_lines_then_the_rest() {
    fn shorts(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        col().w_full().child(super::edit(app, "one", &edited(50))).child(super::short(app, "b.ts", "a\nb\n", "a\nc\n", cx))
    }
    let (outbox, _, _sent) = Outbox::kept();
    let (_, waiting) = unbounded();
    let mut rt = Runtime::new(Snowkite::new(outbox, waiting, None, Some(Part::Diff)), shorts, (800., 2400.), Env::new(true, 1.0));
    rt.frame(0.0);
    for one in news(&json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" } }).to_string()) {
        rt.update(|app, tx| app.hear(one, tx));
    }
    let draw = |rt: &mut Runtime<Snowkite>| {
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
