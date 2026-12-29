//! server/shell-writes.test.ts: the commands read from a transcript, and the files they changed.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::*;
use crate::base::now_ms;
use crate::git::changes::shell_runs::{OpenRuns, ShellRun, read_shell_runs};
use crate::git::worktrees::testing::{scratch, sh, write};

pub(crate) fn run(root: &Path, from: i64, to: i64) -> ShellRun {
    ShellRun { folders: vec![root.to_string_lossy().into_owned()], from: from as f64, to: to as f64, commits: false }
}

#[test]
fn a_command_is_read_from_its_call_to_its_result_with_the_folders_it_works_in() {
    let (mut open, mut runs) = (OpenRuns::default(), Vec::new());
    let line = |kind: &str, timestamp: &str, block: serde_json::Value| {
        serde_json::json!({ "type": kind, "timestamp": timestamp, "cwd": "/home", "message": { "content": [block] } }).to_string()
    };
    let bash = serde_json::json!({ "type": "tool_use", "id": "one", "name": "Bash", "input": { "command": "cd /repo && git commit -m x" } });
    read_shell_runs(&line("assistant", "2026-12-23T10:00:00.000Z", bash), "/Users/me", &mut open, &mut runs);
    let read = serde_json::json!({ "type": "tool_use", "id": "two", "name": "Read", "input": { "file_path": "/repo/a" } });
    read_shell_runs(&line("assistant", "2026-12-23T10:00:00.000Z", read), "/Users/me", &mut open, &mut runs);
    assert!(runs.is_empty());
    let result = serde_json::json!({ "type": "tool_result", "tool_use_id": "one", "content": "" });
    read_shell_runs(&line("user", "2026-12-23T10:00:02.000Z", result), "/Users/me", &mut open, &mut runs);
    let at = |text: &str| text.parse::<jiff::Timestamp>().unwrap().as_millisecond() as f64;
    let expected = ShellRun { folders: vec!["/home".to_owned(), "/repo".to_owned()], from: at("2026-12-23T10:00:00Z"), to: at("2026-12-23T10:00:02Z"), commits: true };
    assert_eq!(runs, [expected]);
    assert!(open.is_empty());
}

#[tokio::test]
async fn a_file_changed_renamed_or_deleted_while_a_command_ran_is_its_own_one_from_before_or_from_two_at_once_is_not() {
    let folder = scratch();
    let root = folder.path.join("repo");
    fs::create_dir(&root).unwrap();
    sh(&root, &["init", "-q", "--initial-branch=main"]);
    for file in ["a.txt", "b.txt", "old.txt"] {
        write(&root.join(file), "one\n");
    }
    sh(&root, &["add", "-A"]);
    sh(&root, &["commit", "-qm", "first"]);
    write(&root.join("a.txt"), "by hand\n");
    tokio::time::sleep(Duration::from_millis(700)).await;
    let from = now_ms();
    write(&root.join("b.txt"), "two\n");
    fs::rename(root.join("old.txt"), root.join("new.txt")).unwrap();
    let to = now_ms();
    let text = root.to_string_lossy().into_owned();
    let names = |theirs: Vec<ShellRun>| {
        let (text, mine) = (text.clone(), [run(&root, from, to)]);
        async move {
            let mut names: Vec<String> = shell_writes(&text, &mine.iter().collect::<Vec<_>>(), &theirs.iter().collect::<Vec<_>>())
                .await
                .iter()
                .map(|file| Path::new(file).file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    };
    assert_eq!(names(Vec::new()).await, ["b.txt", "new.txt", "old.txt"]);
    assert!(names(vec![run(&root, from, to)]).await.is_empty());
}
