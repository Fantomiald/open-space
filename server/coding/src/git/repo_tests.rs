//! server/git.test.ts, and what Rust adds to it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use shared::types::{GitFileStatus, GitOperation, GitRange, RefusedStep};

use super::*;
use crate::git::worktrees::testing::{Scratch, read, scratch, sh, write};

/// A repository on `main` with a remote, and a second checkout of it.
struct SetUp {
    _top: Scratch,
    work: PathBuf,
    other: PathBuf,
}

fn identity(folder: &Path) {
    for pair in [["user.name", "T"], ["user.email", "t@localhost"], ["core.autocrlf", "false"]] {
        sh(folder, &["config", pair[0], pair[1]]);
    }
}

fn set_up() -> SetUp {
    let top = scratch();
    let [remote, work, other] = ["remote.git", "work", "other"].map(|name| top.path.join(name));
    fs::create_dir(&remote).unwrap();
    fs::create_dir(&work).unwrap();
    sh(&remote, &["init", "--quiet", "--bare", "--initial-branch=main"]);
    sh(&work, &["init", "--quiet", "--initial-branch=main"]);
    identity(&work);
    sh(&work, &["remote", "add", "origin", &remote.to_string_lossy()]);
    write(&work.join("a.txt"), "one\ntwo\nthree\n");
    sh(&work, &["add", "-A"]);
    sh(&work, &["commit", "-qm", "first"]);
    sh(&work, &["push", "-q", "-u", "origin", "main"]);
    sh(&top.path, &["clone", "--quiet", "--config", "core.autocrlf=false", &remote.to_string_lossy(), &other.to_string_lossy()]);
    identity(&other);
    SetUp { _top: top, work, other }
}

fn names(files: &[shared::types::GitFile]) -> Vec<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

fn files(list: &[&str]) -> Vec<String> {
    list.iter().map(|&file| file.to_owned()).collect()
}

fn all() -> Whose<'static> {
    Whose { mine: None, others: None }
}

#[test]
fn a_status_with_a_rename_a_conflict_and_odd_names() {
    let found = parse_status("R  new name.txt\0old.txt\0UU both.txt\0?? é.txt\0");
    let found: Vec<(&str, &str)> = found.iter().map(|entry| (entry.code.as_str(), entry.path.as_str())).collect();
    assert_eq!(found, [("R ", "new name.txt"), ("D ", "old.txt"), ("UU", "both.txt"), ("??", "é.txt")]);
}

#[tokio::test]
async fn a_repository_s_root_is_written_as_the_computer_writes_its_paths() {
    let repo = set_up();
    fs::create_dir(repo.work.join("src")).unwrap();
    assert_eq!(root_of(&repo.work.join("src")).await, Some(repo.work.to_string_lossy().into_owned()));
    assert_eq!(root_of(repo._top.path.as_path()).await, None);
}

#[tokio::test]
async fn a_repository_tells_the_session_s_files_from_the_others_then_commits_only_the_ones_ticked() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    let file = |name: &str| work.join(name).to_string_lossy().into_owned();
    sh(work, &["switch", "-qc", "export"]);
    write(&work.join("a.txt"), "one\n2\nthree\n");
    write(&work.join("new [x].txt"), "hello\n");
    write(&work.join("theirs.txt"), "not mine\n");
    sh(work, &["add", "theirs.txt"]);
    let mine = HashSet::from([file("a.txt"), file("new [x].txt")]);
    let others = HashMap::from([(file("theirs.txt"), "Léa".to_owned())]);
    let before = read_repo(&root, Whose { mine: Some(&mine), others: Some(&others) }, None).await;
    let listed: Vec<_> = before.files.iter().map(|each| (each.path.as_str(), each.status.clone(), each.added.0, each.removed.0, each.mine, each.by.as_deref())).collect();
    assert_eq!(
        listed,
        [
            ("a.txt", GitFileStatus::Modified, 1.0, 1.0, true, None),
            ("new [x].txt", GitFileStatus::Added, 1.0, 0.0, true, None),
            ("theirs.txt", GitFileStatus::Added, 1.0, 0.0, false, Some("Léa")),
        ]
    );
    assert_eq!((before.branch.as_deref(), before.base.as_deref(), before.on_base, before.published), (Some("export"), Some("main"), false, false));
    assert!(commit_files(&root, "export", &files(&["a.txt", "new [x].txt"]), None).await.ok);
    let next = read_repo(&root, Whose { mine: Some(&mine), others: None }, None).await;
    assert_eq!(names(&next.files), ["theirs.txt"]);
    assert_eq!(next.commits.iter().map(|commit| (commit.subject.as_str(), commit.pushed)).collect::<Vec<_>>(), [("export", false)]);
    let sha = next.commits[0].sha.clone();
    assert_eq!(names(&range_files(&root, &GitRange::Commit { sha }, None, None).await), ["a.txt", "new [x].txt"]);
    assert_eq!(names(&range_files(&root, &GitRange::Branch, None, None).await), ["a.txt", "new [x].txt", "theirs.txt"]);
    // another session's uncommitted work is not this one's, whatever the range
    assert_eq!(names(&range_files(&root, &GitRange::Branch, None, Some(&mine)).await), ["a.txt", "new [x].txt"]);
    assert!(push_branch(&root, None).await.ok);
    assert_eq!(read_repo(&root, all(), None).await.unpushed.0, 0.0);
}

#[tokio::test]
async fn a_refused_commit_says_so_and_keeps_everything_and_a_new_branch_is_made_first_when_asked() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    let nothing = commit_files(&root, "nothing changed", &files(&["a.txt"]), None).await;
    assert_eq!((nothing.ok, nothing.refused), (false, Some(RefusedStep::Commit)));
    assert_eq!(read(&work.join("a.txt")), "one\ntwo\nthree\n");
    assert!(!commit_files(&root, "x", &files(&["a.txt"]), Some("bad..name")).await.ok);
    assert!(!commit_files(&root, " ", &files(&["a.txt"]), None).await.ok);
    assert!(!commit_files(&root, "x", &[], None).await.ok);
    write(&work.join("a.txt"), "x\n");
    assert!(commit_files(&root, "try", &files(&["a.txt"]), Some("try")).await.ok);
    assert_eq!(read_repo(&root, all(), None).await.branch.as_deref(), Some("try"));
    assert_eq!(last_words("\u{1b}[31mlint\u{1b}[0m\n\n", "a.txt line 2\n"), "lint\na.txt line 2");
}

/// A hook that refuses every commit until it is taken away.
fn refusing_hook(work: &Path) -> PathBuf {
    let hook = work.join(".git/hooks/pre-commit");
    write(&hook, "#!/bin/sh\necho 'lint says no' >&2\nexit 1\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    hook
}

#[tokio::test]
async fn a_commit_a_hook_refused_goes_through_at_the_next_try_with_the_files_as_they_are_then() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    write(&work.join("gone.txt"), "gone\n");
    write(&work.join(".gitignore"), "*.log\n");
    sh(work, &["add", "-A"]);
    sh(work, &["commit", "-qm", "second"]);
    write(&work.join("a.txt"), "first try\n");
    write(&work.join("new [x].txt"), "new\n");
    fs::remove_file(work.join("gone.txt")).unwrap();
    write(&work.join("staged.txt"), "kept for later\n");
    sh(work, &["add", "staged.txt"]);
    let ticked = files(&["a.txt", "new [x].txt", "gone.txt"]);
    let hook = refusing_hook(work);
    let first = commit_files(&root, "work", &ticked, None).await;
    assert_eq!((first.ok, first.refused), (false, Some(RefusedStep::Commit)));
    fs::remove_file(hook).unwrap();
    write(&work.join("a.txt"), "second try\n");
    let second = commit_files(&root, "work", &ticked, None).await;
    assert!(second.ok, "{:?}", second.why);
    assert_eq!(sh(work, &["show", "--name-status", "--format=", "HEAD"]).trim(), "M\ta.txt\nD\tgone.txt\nA\tnew [x].txt");
    assert_eq!(sh(work, &["show", "HEAD:a.txt"]), "second try\n");
    assert_eq!(sh(work, &["status", "--porcelain"]).trim(), "A  staged.txt");
    write(&work.join("debug.log"), "log\n");
    assert!(!commit_files(&root, "log", &files(&["debug.log"]), None).await.ok);
}

#[tokio::test]
async fn a_deletion_alone_goes_through_at_the_next_try_and_takes_nothing_else_along() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    fs::remove_file(work.join("a.txt")).unwrap();
    write(&work.join("other.txt"), "not ticked\n");
    let hook = refusing_hook(work);
    assert!(!commit_files(&root, "drop a", &files(&["a.txt"]), None).await.ok);
    fs::remove_file(hook).unwrap();
    let second = commit_files(&root, "drop a", &files(&["a.txt"]), None).await;
    assert!(second.ok, "{:?}", second.why);
    assert_eq!(sh(work, &["show", "--name-status", "--format=", "HEAD"]).trim(), "D\ta.txt");
    assert_eq!(sh(work, &["status", "--porcelain"]).trim(), "?? other.txt");
}

#[tokio::test]
async fn a_merge_with_a_deletion_goes_through_at_the_next_try() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    sh(work, &["switch", "-qc", "side"]);
    write(&work.join("side.txt"), "side\n");
    sh(work, &["add", "-A"]);
    sh(work, &["commit", "-qm", "side"]);
    sh(work, &["switch", "-q", "main"]);
    sh(work, &["merge", "-q", "--no-commit", "--no-ff", "side"]);
    fs::remove_file(work.join("a.txt")).unwrap();
    let ticked = files(&["a.txt", "side.txt"]);
    let hook = refusing_hook(work);
    assert!(!commit_files(&root, "merge", &ticked, None).await.ok);
    fs::remove_file(hook).unwrap();
    let second = commit_files(&root, "merge", &ticked, None).await;
    assert!(second.ok, "{:?}", second.why);
    assert_eq!(sh(work, &["status", "--porcelain"]).trim(), "");
}

#[tokio::test]
async fn the_base_is_taken_in_a_conflict_is_called_off_and_named_and_a_branch_that_moved_is_never_overwritten() {
    let repo = set_up();
    let (work, other) = (&repo.work, &repo.other);
    let root = work.to_string_lossy().into_owned();
    sh(work, &["switch", "-qc", "mine"]);
    write(&work.join("b.txt"), "b\n");
    commit_files(&root, "b", &files(&["b.txt"]), None).await;
    write(&other.join("c.txt"), "c\n");
    sh(other, &["add", "-A"]);
    sh(other, &["commit", "-qm", "c"]);
    sh(other, &["push", "-q"]);
    assert!(update_branch(&root, "main").await.ok);
    assert!(work.join("c.txt").exists());
    write(&work.join("a.txt"), "mine\n");
    commit_files(&root, "a", &files(&["a.txt"]), None).await;
    write(&other.join("a.txt"), "theirs\n");
    sh(other, &["commit", "-qam", "a"]);
    sh(other, &["push", "-q"]);
    let clash = update_branch(&root, "main").await;
    assert_eq!((clash.ok, clash.conflict), (false, Some(files(&["a.txt"]))));
    assert_eq!(read(&work.join("a.txt")), "mine\n");
    let after = read_repo(&root, all(), None).await;
    assert_eq!((after.behind.0, after.operation), (1.0, None));
    push_branch(&root, None).await;
    sh(other, &["fetch", "-q"]);
    sh(other, &["switch", "-q", "mine"]);
    write(&other.join("d.txt"), "d\n");
    sh(other, &["add", "-A"]);
    sh(other, &["commit", "-qm", "d"]);
    sh(other, &["push", "-q"]);
    write(&work.join("e.txt"), "e\n");
    commit_files(&root, "e", &files(&["e.txt"]), None).await;
    let moved = push_branch(&root, None).await;
    assert_eq!((moved.ok, moved.refused), (false, Some(RefusedStep::Push)));
    assert!(moved.why.unwrap().contains("mine"));
}

#[tokio::test]
async fn an_update_never_calls_off_a_merge_that_was_already_under_way() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    sh(work, &["switch", "-qc", "side"]);
    write(&work.join("a.txt"), "side\n");
    sh(work, &["commit", "-qam", "side"]);
    sh(work, &["switch", "-qc", "mine", "main"]);
    write(&work.join("a.txt"), "mine\n");
    sh(work, &["commit", "-qam", "mine"]);
    assert!(crate::git::worktrees::testing::try_sh(work, &["merge", "side"]).is_err());
    write(&work.join("a.txt"), "settled by hand\n");
    let refused = update_branch(&root, "main").await;
    assert!(!refused.ok);
    assert_eq!(read(&work.join("a.txt")), "settled by hand\n");
    assert_eq!(read_repo(&root, all(), None).await.operation, Some(GitOperation::Merge));
}

#[tokio::test]
async fn a_file_is_put_back_and_given_back_never_one_outside_the_repository() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    let undo = Undo::default();
    write(&work.join("a.txt"), "changed\n");
    write(&work.join("new.txt"), "new\n");
    let back = undo.discard(&root, "a.txt").await;
    let gone = undo.discard(&root, "new.txt").await;
    assert_eq!(read(&work.join("a.txt")), "one\ntwo\nthree\n");
    assert!(!work.join("new.txt").exists());
    assert!(back.ok && gone.ok);
    assert!(undo.restore(&root, back.undo.as_deref().unwrap()).await.ok);
    assert!(undo.restore(&root, gone.undo.as_deref().unwrap()).await.ok);
    assert_eq!(read(&work.join("a.txt")), "changed\n");
    assert_eq!(read(&work.join("new.txt")), "new\n");
    assert!(!undo.restore(&root, gone.undo.as_deref().unwrap()).await.ok);
    let outside = repo.other.join("a.txt").to_string_lossy().into_owned();
    for name in ["../other/a.txt", outside.as_str(), ".git/config"] {
        assert!(!undo.discard(&root, name).await.ok, "{name}");
    }
    assert_eq!(read(&repo.other.join("a.txt")), "one\ntwo\nthree\n");
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_is_never_followed_to_put_a_file_back() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    let away = repo._top.path.join("away.txt");
    write(&away, "kept\n");
    std::os::unix::fs::symlink(&away, work.join("link")).unwrap();
    std::os::unix::fs::symlink(repo._top.path.join("remote.git"), work.join("folder")).unwrap();
    let undo = Undo::default();
    assert!(!undo.discard(&root, "link").await.ok);
    assert!(!undo.discard(&root, "folder/HEAD").await.ok);
    // the file becomes a link between the click and its undo
    write(&work.join("b.txt"), "b\n");
    let gone = undo.discard(&root, "b.txt").await;
    std::os::unix::fs::symlink(&away, work.join("b.txt")).unwrap();
    assert!(!undo.restore(&root, gone.undo.as_deref().unwrap()).await.ok);
    assert_eq!(read(&away), "kept\n");
}

#[tokio::test]
async fn a_fix_is_taken_off_the_branch_without_losing_what_is_not_committed() {
    let repo = set_up();
    let work = &repo.work;
    let root = work.to_string_lossy().into_owned();
    let from = head_of(&root).await;
    write(&work.join("fix.txt"), "fix\n");
    commit_files(&root, "fix it", &files(&["fix.txt"]), None).await;
    write(&work.join("a.txt"), "still here\n");
    assert_eq!(commits_since(&root, &from).await, ["fix it"]);
    assert!(drop_commits(&root, &from).await.ok);
    assert_eq!(head_of(&root).await, from);
    assert!(!work.join("fix.txt").exists());
    assert_eq!(read(&work.join("a.txt")), "still here\n");
    assert!(sh(work, &["for-each-ref", "refs/atrium/undone"]).contains("commit"));
}

#[tokio::test]
async fn writes_in_one_repository_take_their_turn() {
    let order = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let work = |name: &'static str, wait: u64| {
        let order = order.clone();
        async move {
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
            order.borrow_mut().push(name);
        }
    };
    tokio::join!(in_turn("/a", work("first", 50)), in_turn("/a", work("second", 0)), in_turn("/b", work("elsewhere", 0)));
    assert_eq!(*order.borrow(), ["elsewhere", "first", "second"]);
}
