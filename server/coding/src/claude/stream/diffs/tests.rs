use serde_json::json;
use shared::types::{DiffHunk, FileDiff, Num};

use super::*;
use crate::base::fixture;
use crate::base::json::{Value, parse};

/// The tool results of edit-turn.jsonl (claude -p 2.1.318: a Read, an Edit of cart.js, then a Write creating notes.md).
fn results() -> Vec<Value> {
    std::fs::read_to_string(fixture("edit-turn.jsonl"))
        .unwrap()
        .lines()
        .filter_map(parse)
        .filter(|event| event["type"] == "user")
        .map(|event| event["tool_use_result"].clone())
        .collect()
}

fn hunk(old_start: f64, new_start: f64, lines: &[&str]) -> DiffHunk {
    DiffHunk { old_start: Num(old_start), new_start: Num(new_start), lines: lines.iter().map(|line| (*line).to_owned()).collect() }
}

fn counts(diff: &FileDiff) -> (bool, f64, f64) {
    (diff.created, diff.added.0, diff.removed.0)
}

/// takes an Edit’s own patch, its path from the session’s folder
#[test]
fn takes_an_edits_own_patch() {
    let diff = file_diff("Edit", &results()[1], Some("/Users/me/shop")).unwrap();
    assert_eq!((diff.path.as_str(), counts(&diff), diff.truncated), ("cart.js", (false, 1.0, 1.0), false));
    let lines = [
        " export function total(items) {",
        "   let sum = 0;",
        "-  for (const item of items) sum += item.price;",
        "+  for (const item of items) sum += item.price * item.quantity;",
        "   return sum;",
        " }",
        " ",
    ];
    assert_eq!(diff.hunks, [hunk(1.0, 1.0, &lines)]);
}

/// shows a file a Write created as all added, and keeps a path outside the folder whole
#[test]
fn shows_a_created_file_as_all_added() {
    let created = file_diff("Write", &results()[2], Some("/Users/me/elsewhere")).unwrap();
    assert_eq!((created.path.as_str(), counts(&created)), ("/Users/me/shop/notes.md", (true, 3.0, 0.0)));
    let lines = [
        "+Le panier calcule le total en multipliant le prix par la quantité.",
        "+La TVA est fixée à 20 % (VAT = 0.2).",
        "+La fonction total() parcourt les articles et additionne leurs montants.",
    ];
    assert_eq!(created.hunks, [hunk(0.0, 1.0, &lines)]);
}

/// keeps a long diff short, counting all its lines
#[test]
fn keeps_a_long_diff_short() {
    let lines: Vec<String> = (0..2000).map(|at| format!("+line {at}")).collect();
    let long = file_diff("Edit", &json!({ "filePath": "/a/b.ts", "structuredPatch": [{ "oldStart": 1, "newStart": 1, "lines": lines }] }), Some("/a")).unwrap();
    assert_eq!((long.added.0, long.truncated), (2000.0, true));
    assert_eq!(long.hunks.iter().map(|hunk| hunk.lines.len()).sum::<usize>(), MAX_DIFF_LINES);
}

/// says nothing of another tool, nor of a result without a patch
#[test]
fn says_nothing_without_a_patch() {
    assert_eq!(file_diff("Read", &results()[0], Some("/Users/me/shop")), None);
    assert_eq!(file_diff("Edit", &json!({ "filePath": "/a/b.ts" }), Some("/a")), None);
    assert_eq!(file_diff("Edit", &json!({ "filePath": "/a/b.ts", "structuredPatch": [] }), Some("/a")), None);
}

/// A folder of its own holding notes.md, seven numbered lines.
fn notes() -> (tempfile::TempDir, String, String) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("notes.md");
    std::fs::write(&file, "one\ntwo\nthree\nfour\nfive\nsix\nseven\n").unwrap();
    let (path, file) = (folder.path().to_str().unwrap().to_owned(), file.to_str().unwrap().to_owned());
    (folder, path, file)
}

/// shows an Edit at its line in the file, its unchanged lines as context
#[test]
fn shows_an_edit_at_its_line() {
    let (_keep, folder, file) = notes();
    let diff = request_diff("Edit", &json!({ "file_path": file, "old_string": "five\nsix", "new_string": "five\nSIX" }), Some(&folder), false).unwrap();
    assert_eq!((diff.path.as_str(), counts(&diff)), ("notes.md", (false, 1.0, 1.0)));
    assert_eq!(diff.hunks, [hunk(5.0, 5.0, &[" five", "-six", "+SIX"])]);
}

/// shows each edit of a MultiEdit
#[test]
fn shows_each_edit_of_a_multi_edit() {
    let (_keep, folder, file) = notes();
    let edits = json!([{ "old_string": "one", "new_string": "1" }, { "old_string": "seven", "new_string": "7" }]);
    let diff = request_diff("MultiEdit", &json!({ "file_path": file, "edits": edits }), Some(&folder), false).unwrap();
    assert_eq!(diff.hunks, [hunk(1.0, 1.0, &["-one", "+1"]), hunk(7.0, 7.0, &["-seven", "+7"])]);
}

/// shows a Write over a file as the lines it changes, and a new file as all added
#[test]
fn shows_a_write_as_the_lines_it_changes() {
    let (keep, folder, file) = notes();
    let over = request_diff("Write", &json!({ "file_path": file, "content": "one\ntwo\nthree\nfour\nFIVE\nsix\nseven\n" }), Some(&folder), false).unwrap();
    assert_eq!(over.hunks, [hunk(2.0, 2.0, &[" two", " three", " four", "-five", "+FIVE", " six", " seven"])]);
    let new = keep.path().join("new.md");
    let created = request_diff("Write", &json!({ "file_path": new.to_str(), "content": "hello\n" }), Some(&folder), false).unwrap();
    assert!(created.created);
    assert_eq!(created.hunks, [hunk(0.0, 1.0, &["+hello"])]);
}

/// keeps every line, however long, when the whole diff is asked for
#[test]
fn keeps_every_line_of_a_whole_diff() {
    let (keep, folder, _) = notes();
    let lines: Vec<String> = (0..MAX_DIFF_LINES + 600).map(|at| if at == 500 { "y".repeat(900) } else { format!("line {at}") }).collect();
    let long = keep.path().join("long.txt");
    let input = json!({ "file_path": long.to_str(), "content": lines.join("\n") });
    let whole = request_diff("Write", &input, Some(&folder), true).unwrap();
    assert_eq!(whole.hunks[0].lines, lines.iter().map(|line| format!("+{line}")).collect::<Vec<_>>());
    assert!(!whole.truncated);
    assert!(request_diff("Write", &input, Some(&folder), false).unwrap().truncated);
}

/// says nothing of a change that changes nothing, nor of another tool
#[test]
fn says_nothing_of_no_change() {
    let (_keep, folder, file) = notes();
    assert_eq!(request_diff("Edit", &json!({ "file_path": file, "old_string": "one", "new_string": "one" }), Some(&folder), false), None);
    assert_eq!(request_diff("Bash", &json!({ "command": "ls" }), Some(&folder), false), None);
    // nor of what cannot be read: a folder, or a file too big to compare
    assert_eq!(request_diff("Write", &json!({ "file_path": folder, "content": "x" }), None, false), None);
    std::fs::write(&file, "a".repeat(2_000_001)).unwrap();
    assert_eq!(request_diff("Write", &json!({ "file_path": file, "content": "x" }), None, false), None);
}

// the two tests of server/coding/src/claude/stream/diffs.rs's `wholeChange` that live in other test files of the old server are not here: these
// hold what it does
#[test]
fn gives_all_a_change_asks_for() {
    let (_keep, folder, file) = notes();
    let edit = json!({ "file_path": file, "old_string": "two", "new_string": "2", "replace_all": true });
    let whole = whole_change("Edit", &edit, &folder);
    assert_eq!((whole.text, whole.whole), (format!("{file}\n\nreplace_all: true\n-two\n+2"), true));
    // nothing but the file's name: not the whole of what is asked
    assert!(!whole_change("Edit", &json!({ "file_path": "/nowhere/a" }), &folder).whole);
    // no diff (nothing to compare with): the rest of the input, as JSON
    let other = whole_change("Edit", &json!({ "file_path": folder, "old_string": "a", "new_string": "b" }), "/x");
    assert_eq!(other.text, format!("{folder}\n\n{{\n  \"old_string\": \"a\",\n  \"new_string\": \"b\"\n}}"));
    // several files, those after the first in `others`
    let second = json!({ "file_path": format!("{folder}/new.md"), "content": "hi" });
    let several = whole_change("Edit", &json!({ "file_path": file, "old_string": "one", "new_string": "1", "others": [second] }), &folder);
    assert_eq!((several.text, several.whole), (format!("{file}\n\n-one\n+1\n\n{folder}/new.md\n\n+hi"), true));
}

// opening a pipe waits for a writer: nothing else of the server would run until one came
#[cfg(unix)]
#[test]
fn says_nothing_of_a_pipe_rather_than_wait_on_it() {
    let folder = tempfile::tempdir().unwrap();
    let pipe = folder.path().join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    assert_eq!(request_diff("Write", &json!({ "file_path": pipe.to_str(), "content": "x" }), None, false), None);
}
