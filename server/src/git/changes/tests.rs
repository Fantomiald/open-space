//! The old `changes.test.ts`, with a few checks of what JavaScript did without saying.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use shared::types::{FileStatus, LoggedEvent, SessionChanges};

use super::*;
use crate::files::guard::paths::real_path;
use crate::sessions::store::conversations::project_folder;

fn temporary() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let base = real_path(folder.path()).unwrap();
    (folder, base)
}

fn git(repo: &Path, args: &[&str]) {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"]).args(args).current_dir(repo).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

/// A repository of its own under `base`, with these files.
fn repository(base: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let repo = base.join(name);
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    for (file, content) in files {
        put(&repo.join(file), content);
    }
    repo
}

fn put(file: &Path, content: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn tool_use(name: &str, input: Value) -> String {
    json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "t", "name": name, "input": input }] } }).to_string()
}

fn written(name: &str, file: &Path) -> String {
    tool_use(name, json!({ "file_path": text(file) }))
}

async fn changes(cwd: &Path, session: &str, home: &Path) -> SessionChanges {
    session_changes(&SessionFiles { cwd: &text(cwd), session_id: session, home, base: None, logged: &[] }, |_| true).await
}

fn names(found: &SessionChanges) -> Vec<String> {
    found.files.iter().map(|file| Path::new(&file.path).file_name().unwrap().to_string_lossy().into_owned()).collect()
}

/// finds the files written by the editing tools, the last written last
#[test]
fn finds_the_files_written_by_the_editing_tools() {
    let root = if cfg!(windows) { "C:\\repo\\" } else { "/repo/" };
    let file = |name: &str| format!("{root}{name}");
    let transcript = [
        tool_use("Edit", json!({ "file_path": file("a.ts") })),
        tool_use("Read", json!({ "file_path": file("b.ts") })),
        tool_use("Write", json!({ "file_path": file("c.ts") })),
        tool_use("NotebookEdit", json!({ "notebook_path": file("n.ipynb") })),
        tool_use("Edit", json!({ "file_path": "relative.ts" })),
        "not json \"tool_use\"".to_owned(),
        tool_use("MultiEdit", json!({ "file_path": file("a.ts") })),
    ]
    .join("\n");
    assert_eq!(edited_files(&transcript), [file("c.ts"), file("n.ipynb"), file("a.ts")]);
}

/// finds the files an agent wrote in Open Space’s own log, then shows the same git diff
#[tokio::test]
async fn finds_the_files_of_an_agent_in_the_log() {
    let (_folder, base) = temporary();
    let repo = repository(&base, "repo-agent", &[("a.txt", "x\n"), ("b.txt", "y\n")]);
    let act = |tool: &str, detail: &str| -> LoggedEvent {
        serde_json::from_value(json!({ "seq": 1, "at": 1, "ev": { "k": "act", "who": "chef", "id": "i", "tool": tool, "detail": detail } })).unwrap()
    };
    let events = [act("Edit", &text(&repo.join("a.txt"))), act("Read", &text(&repo.join("b.txt"))), act("Bash", "ls"), act("Edit", "b.txt")];
    let logged = logged_files(&events, &text(&repo));
    assert_eq!(logged, [text(&repo.join("a.txt")), text(&repo.join("b.txt"))]);
    let home = base.join("home-agent");
    let found = session_changes(&SessionFiles { cwd: &text(&repo), session_id: "no-transcript", home: &home, base: None, logged: &logged }, |_| true).await;
    let mut said: Vec<(String, FileStatus, f64)> = names(&found).into_iter().zip(&found.files).map(|(name, file)| (name, file.status.clone(), file.added.0)).collect();
    said.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(said, [("a.txt".to_owned(), FileStatus::Added, 1.0), ("b.txt".to_owned(), FileStatus::Added, 1.0)]);
}

/// reads again only what a transcript added since the last look
#[tokio::test]
async fn reads_again_only_what_a_transcript_added() {
    let (_folder, base) = temporary();
    let home = base.join("home-growing");
    let repo = repository(&base, "repo-growing", &[("a.txt", "x\n"), ("b.txt", "x\n"), ("c.txt", "x\n")]);
    let transcript = project_folder(&text(&repo), &home).join("growing.jsonl");
    let (a, b, c) = (written("Write", &repo.join("a.txt")), written("Write", &repo.join("b.txt")), written("Write", &repo.join("c.txt")));
    put(&transcript, &format!("{a}\n{}", &b[..30]));
    assert_eq!(names(&changes(&repo, "growing", &home).await), ["a.txt"]);
    let append = |more: String| {
        let mut all = fs::read_to_string(&transcript).unwrap();
        all.push_str(&more);
        fs::write(&transcript, all).unwrap();
    };
    append(format!("{}\n{}", &b[30..], written("Edit", &repo.join("a.txt"))));
    assert_eq!(names(&changes(&repo, "growing", &home).await), ["a.txt", "b.txt"]);
    append(format!("\n{c}\n"));
    assert_eq!(names(&changes(&repo, "growing", &home).await), ["c.txt", "a.txt", "b.txt"]);
    // cut to less than what was read: read again from its start
    fs::write(&transcript, format!("{c}\n")).unwrap();
    assert_eq!(names(&changes(&repo, "growing", &home).await), ["c.txt"]);
}

/// reads git numstat and cuts a patch per file
#[test]
fn reads_git_numstat_and_cuts_a_patch_per_file() {
    let counts = parse_numstat("3\t1\tsrc/a.ts\n-\t-\tlogo.png\n");
    assert_eq!(counts.len(), 2);
    assert_eq!(counts["src/a.ts"], Count { added: 3.0, removed: 1.0, binary: false });
    assert_eq!(counts["logo.png"], Count { added: 0.0, removed: 0.0, binary: true });
    let patch = "diff --git a/a.ts b/a.ts\nindex 1..2 100644\n--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/gone.ts b/gone.ts\ndeleted file mode 100644\n--- a/gone.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-z\n";
    let parts = split_patch(patch);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts["a.ts"], "@@ -1 +1 @@\n-x\n+y\n");
    assert_eq!(parts["gone.ts"], "@@ -1 +0,0 @@\n-z\n");
}

/// shows what is not committed yet of the files a session and its sub-agents wrote
#[tokio::test]
async fn shows_what_is_not_committed_yet() {
    let (_folder, base) = temporary();
    let home = base.join("home");
    let repo = repository(&base, "repo", &[("kept.txt", "one\ntwo\n"), ("committed.txt", "same\n"), ("gone.txt", "bye\n")]);
    let (loose, hidden) = (base.join("loose"), base.join("hidden"));
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "start"]);
    put(&repo.join("kept.txt"), "one\nTWO\nthree\n");
    put(&repo.join("new.txt"), "a\nb\n");
    fs::remove_file(repo.join("gone.txt")).unwrap();
    put(&loose.join("note.txt"), "x\n");
    put(&hidden.join("secret.txt"), "x\n");

    let folder = project_folder(&text(&repo), &home);
    let calls = [
        written("Edit", &repo.join("kept.txt")),
        written("Edit", &repo.join("committed.txt")),
        written("Write", &loose.join("note.txt")),
        written("Write", &hidden.join("secret.txt")),
        written("Edit", &repo.join("gone.txt")),
    ];
    put(&folder.join("session.jsonl"), &calls.join("\n"));
    put(&folder.join("session").join("subagents").join("agent-1.jsonl"), &written("Write", &repo.join("new.txt")));

    let asked = SessionFiles { cwd: &text(&repo), session_id: "session", home: &home, base: None, logged: &[] };
    let found = session_changes(&asked, |directory| directory != hidden).await;
    let said: Vec<(String, FileStatus, f64, f64)> = found
        .files
        .iter()
        .map(|file| (Path::new(&file.path).strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/"), file.status.clone(), file.added.0, file.removed.0))
        .collect();
    let expected = [
        ("repo/new.txt", FileStatus::Added, 2.0, 0.0),
        ("repo/gone.txt", FileStatus::Deleted, 0.0, 1.0),
        ("loose/note.txt", FileStatus::Outside, 0.0, 0.0),
        ("repo/kept.txt", FileStatus::Modified, 2.0, 1.0),
    ];
    assert_eq!(
        said,
        expected.map(|(file, status, added, removed)| (file.to_owned(), status, added, removed)),
        "the committed file is left out, the hidden folder is not read, the latest first"
    );
    assert_eq!(found.files[0].patch, "@@ -0,0 +1,2 @@\n+a\n+b\n");
    let kept = &found.files[3].patch;
    assert!(kept.starts_with("@@ ") && kept.ends_with(" @@\n one\n-two\n+TWO\n+three\n"), "{kept}");
    assert_eq!((found.added.0, found.removed.0, found.touched.0), (4.0, 2.0, 6.0));
}

/// counts every line of a long new file but sends only its start, and does not read a very large one
#[tokio::test]
async fn counts_every_line_of_a_long_new_file() {
    let (_folder, base) = temporary();
    let home = base.join("home-long");
    let repo = repository(&base, "repo-long", &[]);
    let long: String = (0..30_000).map(|index| format!("line {index}\n")).collect();
    put(&repo.join("long.txt"), &long);
    put(&repo.join("huge.log"), &"a".repeat(5 * 1024 * 1024));
    put(&project_folder(&text(&repo), &home).join("session.jsonl"), &[written("Write", &repo.join("long.txt")), written("Write", &repo.join("huge.log"))].join("\n"));
    let found = changes(&repo, "session", &home).await;
    let file = |name: &str| found.files.iter().find(|file| file.path.ends_with(name)).unwrap();
    let long = file("long.txt");
    assert_eq!((long.added.0, long.truncated), (30_000.0, true));
    assert!(long.patch.starts_with("@@ -0,0 +1,30000 @@\n+line 0\n") && long.patch.len() <= 80 * 1024 && long.patch.ends_with('\n'));
    let huge = file("huge.log");
    assert_eq!((huge.status.clone(), huge.added.0, huge.patch.as_str(), huge.truncated), (FileStatus::Added, 0.0, "", true));
}

/// git names a file with "/" on Windows too: with node's "\\" the files of a subfolder were not found in its answers.
#[test]
fn names_a_file_as_git_does() {
    let (top, file) = if cfg!(windows) { ("C:/work/repo", r"c:\work\repo\src\a.ts") } else { ("/work/repo", "/work/repo/src/a.ts") };
    assert_eq!(relative(top, file), "src/a.ts");
}

#[tokio::test]
async fn shows_the_whole_work_of_a_branch_commits_included() {
    let (_folder, base) = temporary();
    let repo = repository(&base, "repo-branch", &[("src/kept.txt", "one\n")]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "start"]);
    git(&repo, &["branch", "start"]);
    put(&repo.join("src/kept.txt"), "one\ntwo\n");
    git(&repo, &["commit", "-q", "-am", "work"]);
    put(&repo.join("src/deeper/new.txt"), "n\n");
    let home = base.join("home");
    let asked = SessionFiles { cwd: &text(&repo.join("src")), session_id: "none", home: &home, base: Some("start"), logged: &[] };
    let found = session_changes(&asked, |_| true).await;
    let mut said: Vec<(String, FileStatus, f64)> = found.files.iter().map(|file| (file.path.clone(), file.status.clone(), file.added.0)).collect();
    said.sort_by(|a, b| a.0.cmp(&b.0));
    let expected = [(text(&repo.join("src").join("deeper").join("new.txt")), FileStatus::Added, 1.0), (text(&repo.join("src").join("kept.txt")), FileStatus::Modified, 1.0)];
    assert_eq!(said, expected);
    assert_eq!(found.touched.0, 0.0, "nothing was written by an editing tool");
}

#[tokio::test]
async fn counts_the_limits_of_a_patch_as_javascript_does() {
    let (_folder, base) = temporary();
    let home = base.join("home");
    let repo = repository(&base, "repo-units", &[("wide.txt", "a\n")]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "start"]);
    // 40,000 units in 120,000 bytes: under the limit of 81,920 units, over it in bytes
    put(&repo.join("wide.txt"), &format!("{}\n", "\u{20ac}".repeat(40_000)));
    let files: Vec<String> = (0..12).map(|index| format!("{index}.txt")).collect();
    for file in &files {
        put(&repo.join(file), &"x\n".repeat(40_000));
    }
    let logged: Vec<String> = files.iter().map(String::as_str).chain(["wide.txt"]).map(|file| text(&repo.join(file))).collect();
    let found = session_changes(&SessionFiles { cwd: &text(&repo), session_id: "none", home: &home, base: None, logged: &logged }, |_| true).await;
    let of = |name: &str| found.files.iter().find(|file| file.path == text(&repo.join(name))).unwrap();
    assert!(!of("wide.txt").truncated && of("wide.txt").patch.ends_with("\u{20ac}\n"));
    let sent: usize = found.files.iter().map(|file| file.patch.encode_utf16().count()).sum();
    assert!(sent <= 800 * 1024, "{sent}");
    let oldest = of("0.txt");
    assert_eq!((oldest.patch.as_str(), oldest.truncated, oldest.added.0), ("", true, 40_000.0), "the oldest gives its text up first");
}
