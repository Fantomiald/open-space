//! Checkpoints per turn, on real throwaway repositories.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use super::*;
use crate::files::guard::paths::real_path;

pub(crate) struct Scratch {
    pub(crate) path: PathBuf,
    _folder: tempfile::TempDir,
}

/// A temporary folder under its real name (a Mac's is behind a link), removed when dropped.
pub(crate) fn scratch() -> Scratch {
    let folder = tempfile::tempdir().unwrap();
    Scratch { path: real_path(folder.path()).unwrap(), _folder: folder }
}

pub(crate) fn sh(cwd: &Path, args: &[&str]) -> String {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(cwd).output().unwrap();
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8_lossy(&done.stdout).into_owned()
}

pub(crate) fn write(file: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

pub(crate) fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}

pub(crate) fn repository_in(folder: &Path, name: &str) -> PathBuf {
    let root = folder.join(name);
    fs::create_dir(&root).unwrap();
    sh(&root, &["init", "-q", "-b", "main"]);
    sh(&root, &["config", "core.autocrlf", "false"]);
    write(&root.join(".gitignore"), "node_modules/\n.env\n");
    write(&root.join("app.ts"), "one\n");
    write(&root.join("lib/util.ts"), "util\n");
    sh(&root, &["add", "."]);
    sh(&root, &["commit", "-q", "-m", "init"]);
    root
}

fn repository(folder: &Scratch) -> PathBuf {
    repository_in(&folder.path, "repo")
}

/// HEAD, what is staged, the stashes and the branch: nothing of this may move.
fn git_state(root: &Path) -> [String; 4] {
    [sh(root, &["rev-parse", "HEAD"]), sh(root, &["diff", "--cached", "--name-status"]), sh(root, &["stash", "list"]), sh(root, &["branch", "--show-current"])]
}

async fn take(root: &Path, id: &str) -> Option<Checkpoint> {
    take_checkpoint(root, id, CHECKPOINT_LIMIT, &Guard::default(), async { 0 }).await.unwrap()
}

async fn restore(root: &Path, id: &str, number: u64) -> Result<Restored, Failure> {
    restore_checkpoint(root, id, number, CHECKPOINT_LIMIT, &Guard::default()).await
}

fn point(number: u64, files: u64, oldest: u64) -> Option<Checkpoint> {
    Some(Checkpoint { number, files, oldest })
}

fn names(root: &Path, reference: &str) -> Vec<String> {
    let mut files: Vec<String> = sh(root, &["ls-tree", "-r", "--name-only", reference]).lines().map(str::to_owned).collect();
    files.sort();
    files
}

/// a checkpoint keeps the working tree, untracked files included, without touching HEAD, the index, the branch or the stashes
#[tokio::test]
async fn keeps_the_working_tree_without_moving_git() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join("staged.ts"), "staged\n");
    sh(&root, &["add", "staged.ts"]);
    let before = git_state(&root);
    write(&root.join("app.ts"), "two\n");
    write(&root.join("new/fresh.ts"), "fresh\n");
    write(&root.join(".env"), "SECRET=1\n");
    assert_eq!(take(&root.join("lib"), "session-a").await, point(1, 3, 1));
    assert_eq!(git_state(&root), before);
    assert_eq!(names(&root, "refs/atrium/session-a/1"), [".gitignore", "app.ts", "lib/util.ts", "new/fresh.ts", "staged.ts"]);
    assert_eq!(sh(&root, &["show", "refs/atrium/session-a/1:app.ts"]), "two\n");
    assert_eq!(take(&root, "session-a").await, point(2, 0, 1));
}

/// a folder outside git has no checkpoint
#[tokio::test]
async fn a_folder_outside_git_has_no_checkpoint() {
    let folder = scratch();
    assert_eq!(take(&folder.path, "session-b").await, None);
    assert_eq!(restore(&folder.path, "session-b", 1).await.unwrap_err(), Failure::NotRepository);
}

/// restoring brings the files back to a turn, removes what came after, keeps the state before as a checkpoint, and never moves HEAD
#[tokio::test]
async fn restoring_brings_the_files_back_to_a_turn() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join("app.ts"), "turn one\n");
    take(&root, "s").await;
    write(&root.join("app.ts"), "turn two\n");
    write(&root.join("later/deep/added.ts"), "added\n");
    fs::remove_file(root.join("lib/util.ts")).unwrap();
    write(&root.join("node_modules/kept.js"), "ignored\n");
    sh(&root, &["add", "app.ts"]);
    sh(&root, &["commit", "-q", "-m", "turn two"]);
    assert_eq!(take(&root, "s").await.unwrap().files, 3);
    let before = git_state(&root);
    let restored = restore(&root, "s", 1).await.unwrap();
    assert_eq!((restored.files, restored.before.number), (3, 3));
    assert_eq!(read(&root.join("app.ts")), "turn one\n");
    assert_eq!(read(&root.join("lib/util.ts")), "util\n");
    assert!(!root.join("later").exists());
    assert_eq!(read(&root.join("node_modules/kept.js")), "ignored\n");
    assert_eq!(git_state(&root), before);
    assert_eq!(restore(&root, "s", restored.before.number).await.unwrap().files, 3);
    assert_eq!(read(&root.join("app.ts")), "turn two\n");
    assert_eq!(read(&root.join("later/deep/added.ts")), "added\n");
    assert!(!root.join("lib/util.ts").exists());
    write(&root.join("app.ts"), "turn five\n");
    assert_eq!(take(&root, "s").await.unwrap().files, 1);
}

/// a checkpoint that is gone cannot be restored, and nothing changes
#[tokio::test]
async fn a_checkpoint_that_is_gone_changes_nothing() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join("app.ts"), "mine\n");
    assert_eq!(restore(&root, "gone", 4).await.unwrap_err(), Failure::Gone);
    assert_eq!(read(&root.join("app.ts")), "mine\n");
    assert_eq!(checkpoint_numbers(&root, "gone").await, Vec::<u64>::new());
}

/// old checkpoints are pruned past the limit, and all of a session go when it is dropped
#[tokio::test]
async fn old_checkpoints_are_pruned_and_dropped_with_their_session() {
    let folder = scratch();
    let root = repository(&folder);
    for turn in 1..=5u64 {
        write(&root.join("app.ts"), format!("turn {turn}\n"));
        let taken = take_checkpoint(&root, "p", 3, &Guard::default(), async { 0 }).await.unwrap().unwrap();
        assert_eq!(taken.oldest, turn.saturating_sub(2).max(1));
    }
    assert_eq!(checkpoint_numbers(&root, "p").await, [3, 4, 5]);
    take(&root, "other").await;
    assert_eq!(prune_checkpoints(&root, "p", 1).await.unwrap(), 5);
    assert_eq!(checkpoint_numbers(&root, "p").await, [5]);
    drop_checkpoints(&root, "p").await.unwrap();
    assert_eq!(sh(&root, &["for-each-ref", "refs/atrium/p/"]), "");
    assert_eq!(checkpoint_numbers(&root, "other").await, [1]);
}

/// a session id that cannot name a ref is refused
#[tokio::test]
async fn a_session_id_that_cannot_name_a_ref_is_refused() {
    assert!(valid_session_id("a1b2-c3"));
    assert!(!valid_session_id("../x"));
    assert!(!valid_session_id("a b"));
    let folder = scratch();
    assert_eq!(take(&repository(&folder), "../x").await, None);
}

/// the repository’s hooks never run
#[cfg(unix)]
#[tokio::test]
async fn the_repositorys_hooks_never_run() {
    use std::os::unix::fs::PermissionsExt;
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("hook-ran");
    for hook in ["post-index-change", "pre-commit", "post-commit", "post-checkout"] {
        let file = root.join(".git/hooks").join(hook);
        write(&file, format!("#!/bin/sh\ntouch '{}'\n", marker.display()));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    write(&root.join("app.ts"), "two\n");
    take(&root, "h").await;
    write(&root.join("app.ts"), "three\n");
    take(&root, "h").await;
    restore(&root, "h", 1).await.unwrap();
    assert_eq!(read(&root.join("app.ts")), "two\n");
    assert!(!marker.exists());
}

/// no checkpoint in a repository whose config names a filter, and none restored there
#[tokio::test]
async fn no_checkpoint_where_the_config_names_a_filter() {
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("filter-ran");
    take(&root, "f").await;
    sh(&root, &["config", "filter.evil.clean", &format!("touch '{}'; cat", marker.display())]);
    write(&root.join(".gitattributes"), "* filter=evil\n");
    write(&root.join("app.ts"), "two\n");
    assert_eq!(take(&root, "f").await, None);
    assert_eq!(restore(&root, "f", 1).await.unwrap_err(), Failure::Off);
    assert!(!marker.exists());
    assert_eq!(read(&root.join("app.ts")), "two\n");
}

/// a filter the repository's config includes from another file counts as its own
#[tokio::test]
async fn an_included_filter_counts_as_the_repositorys() {
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("included-filter-ran");
    write(&root.join("extra.config"), format!("[filter \"evil\"]\n\tclean = touch '{}'; cat\n", marker.display()));
    sh(&root, &["config", "include.path", "../extra.config"]);
    write(&root.join(".gitattributes"), "* filter=evil\n");
    write(&root.join("app.ts"), "two\n");
    assert_eq!(take(&root, "i").await, None);
    assert!(!marker.exists());
}

/// a filter in the worktree's own config counts as the repository's
#[tokio::test]
async fn a_filter_of_the_worktrees_config_counts() {
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("worktree-filter-ran");
    sh(&root, &["config", "extensions.worktreeConfig", "true"]);
    sh(&root, &["config", "--worktree", "filter.evil.clean", &format!("touch '{}'; cat", marker.display())]);
    write(&root.join(".gitattributes"), "* filter=evil\n");
    write(&root.join("app.ts"), "two\n");
    assert_eq!(take(&root, "w").await, None);
    assert!(!marker.exists());
}

/// no checkpoint of the home folder, nor of a repository that holds the data folder
#[tokio::test]
async fn no_checkpoint_of_the_home_folder_nor_around_the_data_folder() {
    let folder = scratch();
    let root = repository(&folder);
    let guarded = async |cwd: PathBuf, guard: Guard| take_checkpoint(&cwd, "g", CHECKPOINT_LIMIT, &guard, async { 0 }).await.unwrap();
    assert_eq!(guarded(root.clone(), Guard { home: Some(root.clone()), data_dir: None }).await, None);
    assert_eq!(guarded(root.join("lib"), Guard { home: None, data_dir: Some(root.join(".snowkite")) }).await, None);
    assert_eq!(guarded(root.clone(), Guard { home: None, data_dir: Some(root.clone()) }).await, None);
    let home = Guard { home: Some(root.clone()), data_dir: None };
    assert_eq!(restore_checkpoint(&root, "g", 1, CHECKPOINT_LIMIT, &home).await.unwrap_err(), Failure::Off);
    let elsewhere = Guard { home: Some(folder.path.clone()), data_dir: Some(folder.path.join("elsewhere")) };
    assert_eq!(guarded(root.clone(), elsewhere).await.unwrap().number, 1);
}

/// untracked files are kept up to a total size
#[tokio::test]
async fn untracked_files_are_kept_up_to_a_total_size() {
    let folder = scratch();
    let root = repository(&folder);
    let files = UNTRACKED_TOTAL_LIMIT / UNTRACKED_SIZE_LIMIT + 1;
    for index in 0..files {
        write(&root.join(format!("blobs/{index}.bin")), vec![index as u8; UNTRACKED_SIZE_LIMIT as usize]);
    }
    take(&root, "t").await;
    assert_eq!(names(&root, "refs/atrium/t/1").iter().filter(|file| file.starts_with("blobs/")).count() as u64, files - 1);
}

/// a restore that would overwrite or remove a file the state before does not keep is refused, and nothing changes
#[tokio::test]
async fn a_restore_over_a_file_not_kept_is_refused() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join("data.bin"), "small\n");
    take(&root, "b").await;
    fs::remove_file(root.join("data.bin")).unwrap();
    write(&root.join("app.ts"), "two\n");
    take(&root, "b").await;
    let big = "x".repeat(UNTRACKED_SIZE_LIMIT as usize + 1);
    write(&root.join("data.bin"), &big);
    assert_eq!(restore(&root, "b", 1).await.unwrap_err(), Failure::Blocked(vec!["data.bin".to_owned()]));
    assert_eq!(read(&root.join("data.bin")), big);
    assert_eq!(read(&root.join("app.ts")), "two\n");
}

/// a checkpoint made in a worktree is never restored in the main checkout, and goes with the next one made there
#[tokio::test]
async fn a_worktrees_checkpoint_is_never_restored_in_the_main_checkout() {
    let folder = scratch();
    let root = repository(&folder);
    let worktree = folder.path.join("worktree");
    sh(&root, &["worktree", "add", "-q", "-b", "side", worktree.to_str().unwrap()]);
    write(&worktree.join("app.ts"), "side\n");
    take(&worktree, "m").await;
    write(&root.join("later.ts"), "mine\n");
    assert_eq!(restore(&root, "m", 1).await.unwrap_err(), Failure::Elsewhere);
    assert_eq!(read(&root.join("app.ts")), "one\n");
    assert_eq!(read(&root.join("later.ts")), "mine\n");
    assert_eq!(take(&root, "m").await, point(2, 1, 2));
    assert_eq!(sh(&root, &["for-each-ref", "--format=%(refname)", "refs/atrium/m/1"]), "");
}

/// a file hidden from git with --skip-worktree / --assume-unchanged is never overwritten nor removed: the restore is refused, and nothing changes
#[tokio::test]
async fn a_hidden_file_is_never_overwritten_nor_removed() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        let folder = scratch();
        let root = repository(&folder);
        take(&root, "k").await;
        write(&root.join("app.ts"), "two\n");
        write(&root.join("conf"), "shared\n");
        sh(&root, &["add", "."]);
        sh(&root, &["commit", "-q", "-m", "two"]);
        sh(&root, &["update-index", flag, "app.ts", "conf"]);
        write(&root.join("app.ts"), "my own\n");
        write(&root.join("conf"), "my own too\n");
        let Err(Failure::Blocked(mut paths)) = restore(&root, "k", 1).await else { panic!("not refused with {flag}") };
        paths.sort();
        assert_eq!(paths, ["app.ts", "conf"]);
        assert_eq!(read(&root.join("app.ts")), "my own\n");
        assert_eq!(read(&root.join("conf")), "my own too\n");
        assert_eq!(checkpoint_numbers(&root, "k").await, [1], "a refused restore keeps no checkpoint");
        write(&root.join("other.ts"), "other\n");
        take(&root, "k").await;
        fs::remove_file(root.join("other.ts")).unwrap();
        restore(&root, "k", 2).await.unwrap();
        assert_eq!(read(&root.join("other.ts")), "other\n", "a restore that leaves them alone goes through");
        assert_eq!(read(&root.join("app.ts")), "my own\n");
    }
}

/// a submodule added since is left alone, and the rest of the restore goes through
#[tokio::test]
async fn a_submodule_added_since_is_left_alone() {
    let folder = scratch();
    let library = repository_in(&folder.path, "library");
    let root = repository(&folder);
    take(&root, "u").await;
    sh(&root, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", library.to_str().unwrap(), "vendor"]);
    let vendored = read(&root.join("vendor/app.ts"));
    write(&root.join("app.ts"), "two\n");
    write(&root.join("zed.ts"), "zed\n");
    take(&root, "u").await;
    restore(&root, "u", 1).await.unwrap();
    assert_eq!(read(&root.join("app.ts")), "one\n");
    assert!(!root.join("zed.ts").exists());
    assert_eq!(read(&root.join("vendor/app.ts")), vendored);
}

/// a restore that fails once begun says which checkpoint holds the files as they were
#[cfg(unix)]
#[tokio::test]
async fn a_restore_that_fails_once_begun_says_where_the_files_are() {
    use std::os::unix::fs::PermissionsExt;
    // SAFETY: takes nothing and touches no memory
    if unsafe { libc::getuid() } == 0 {
        return;
    }
    let folder = scratch();
    let root = repository(&folder);
    take(&root, "x").await;
    write(&root.join("added.ts"), "added\n");
    write(&root.join("locked/file.ts"), "locked\n");
    take(&root, "x").await;
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o555)).unwrap();
    let failed = restore(&root, "x", 1).await;
    fs::set_permissions(root.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    let Err(Failure::Interrupted { restored, .. }) = failed else { panic!("not interrupted: {failed:?}") };
    assert!(!root.join("added.ts").exists());
    restore(&root, "x", restored.before.number).await.unwrap();
    assert_eq!(read(&root.join("added.ts")), "added\n");
}

/// a file that was there without being kept, ignored then or too big, is not removed
#[tokio::test]
async fn a_file_that_was_there_without_being_kept_is_not_removed() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join(".env"), "KEY=1\n");
    write(&root.join("big.log"), "x".repeat(UNTRACKED_SIZE_LIMIT as usize + 1));
    take(&root, "n").await;
    write(&root.join(".gitignore"), "node_modules/\n");
    write(&root.join("big.log"), "small now\n");
    write(&root.join("new.ts"), "new\n");
    take(&root, "n").await;
    let restored = restore(&root, "n", 1).await.unwrap();
    assert_eq!(read(&root.join(".env")), "KEY=1\n");
    assert_eq!(read(&root.join("big.log")), "small now\n");
    assert!(!root.join("new.ts").exists());
    assert_eq!(read(&root.join(".gitignore")), "node_modules/\n.env\n");
    restore(&root, "n", restored.before.number).await.unwrap();
    assert_eq!(read(&root.join(".gitignore")), "node_modules/\n", "undone, the kept file being the same");
    assert_eq!(read(&root.join("new.ts")), "new\n");
}

/// no checkpoint past a size of modified tracked files, nor any restore over them
#[tokio::test]
async fn no_checkpoint_past_a_size_of_modified_files() {
    let folder = scratch();
    let root = repository(&folder);
    take(&root, "z").await;
    let size = TRACKED_TOTAL_LIMIT as usize + 1;
    write(&root.join("data.db"), "x".repeat(size));
    sh(&root, &["add", "."]);
    sh(&root, &["commit", "-q", "-m", "data"]);
    assert_eq!(take(&root, "z").await.unwrap().number, 2, "committed, it is not copied again");
    write(&root.join("data.db"), "y".repeat(size));
    assert_eq!(take_checkpoint(&root, "z", CHECKPOINT_LIMIT, &Guard::default(), async { 0 }).await.unwrap_err(), Failure::TooBig);
    assert_eq!(restore(&root, "z", 1).await.unwrap_err(), Failure::TooBig);
    assert!(read(&root.join("data.db")).starts_with('y'));
    assert_eq!(checkpoint_numbers(&root, "z").await, [1, 2]);
}

/// a repository is found on Windows, where git prints forward slashes
#[test]
fn a_repository_is_found_where_git_prints_forward_slashes() {
    assert_eq!(native_folder("C:/work/shop", '\\'), PathBuf::from("C:\\work\\shop"));
    assert_eq!(file_in(Path::new("/work/shop"), "src/new.ts"), Some(Path::new("/work/shop").join("src/new.ts")));
    assert_eq!(file_in(Path::new("/work/shop"), "../shopping/a.ts"), None);
    assert_eq!(file_in(Path::new("/work/shop"), "/etc/passwd"), None);
}

/// the work of one session runs one after the other
#[tokio::test(flavor = "current_thread")]
async fn the_work_of_one_session_runs_one_after_the_other() {
    let turns = Rc::new(Turns::default());
    let order = Rc::new(RefCell::new(Vec::new()));
    let said = |word: &'static str, wait: u64| {
        let (turns, order) = (turns.clone(), order.clone());
        async move {
            turns
                .run("q", async {
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    order.borrow_mut().push(word);
                })
                .await;
        }
    };
    tokio::join!(said("first", 20), said("second", 0), said("third", 0));
    assert_eq!(*order.borrow(), ["first", "second", "third"]);
    assert!(turns.is_empty());
}

/// a file renamed by its case only comes back under its old name
#[tokio::test]
async fn a_file_renamed_by_its_case_comes_back_under_its_old_name() {
    let folder = scratch();
    let root = repository(&folder);
    write(&root.join("Readme.ts"), "kept\n");
    sh(&root, &["add", "."]);
    sh(&root, &["commit", "-q", "-m", "readme"]);
    take(&root, "case").await;
    sh(&root, &["mv", "Readme.ts", "README.ts"]);
    let restored = restore(&root, "case", 1).await.unwrap();
    assert_eq!(read(&root.join("Readme.ts")), "kept\n");
    let listed: Vec<String> = fs::read_dir(&root).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(listed.contains(&"Readme.ts".to_owned()), "{listed:?}");
    restore(&root, "case", restored.before.number).await.unwrap();
    assert_eq!(read(&root.join("README.ts")), "kept\n", "undone, it is still there");
}

/// a filter in the config of a submodule, or of a repository inside, never runs
#[cfg(unix)]
#[tokio::test]
async fn a_submodules_own_filter_never_runs() {
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("inner-filter-ran");
    let inner = repository_in(&root, "inner");
    write(&inner.join(".gitattributes"), "* filter=x\n");
    sh(&inner, &["add", "."]);
    sh(&inner, &["commit", "-q", "-m", "attributes"]);
    sh(&root, &["-c", "advice.addEmbeddedRepo=false", "add", "inner"]);
    sh(&root, &["commit", "-q", "-m", "inner"]);
    sh(&inner, &["config", "filter.x.clean", &format!("touch '{}'; cat", marker.display())]);
    sh(&root, &["config", "submodule.recurse", "true"]);
    // its content is read again only when its time says it may have changed
    let dirty = || fs::File::options().write(true).open(inner.join("app.ts")).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60)).unwrap();
    dirty();
    write(&root.join("app.ts"), "two\n");
    assert_eq!(take(&root, "sub").await, point(1, 1, 1));
    write(&root.join("app.ts"), "three\n");
    dirty();
    take(&root, "sub").await;
    restore(&root, "sub", 1).await.unwrap();
    assert_eq!(read(&root.join("app.ts")), "two\n");
    assert!(!marker.exists());
}

/// a hook the repository's config names never runs (git 2.54 and later), whatever its name
#[cfg(unix)]
#[tokio::test]
async fn a_hook_named_in_the_config_never_runs() {
    let folder = scratch();
    let root = repository(&folder);
    let marker = folder.path.join("config-hook-ran");
    for name in ["q", "a=b c.d"] {
        sh(&root, &["config", &format!("hook.{name}.command"), &format!("touch '{}' #", marker.display())]);
        for event in ["reference-transaction", "post-index-change"] {
            sh(&root, &["config", "--add", &format!("hook.{name}.event"), event]);
        }
    }
    let _ = fs::remove_file(&marker);
    write(&root.join("app.ts"), "two\n");
    assert_eq!(take(&root, "hooked").await, point(1, 1, 1));
    write(&root.join("app.ts"), "three\n");
    take(&root, "hooked").await;
    restore(&root, "hooked", 1).await.unwrap();
    assert_eq!(read(&root.join("app.ts")), "two\n");
    drop_checkpoints(&root, "hooked").await.unwrap();
    assert!(!marker.exists());
}

/// what was deleted, staged, turned into a folder or a link, or left in conflict is kept as it is on disk
#[cfg(unix)]
#[tokio::test]
async fn every_kind_of_change_is_kept_as_it_is_on_disk() {
    let folder = scratch();
    let root = repository(&folder);
    for name in ["gone.ts", "to-folder", "to-link", "both.ts", "é space.ts", "run.sh"] {
        write(&root.join(name), "base\n");
    }
    write(&root.join("to-file/inner.ts"), "inner\n");
    sh(&root, &["add", "."]);
    sh(&root, &["commit", "-q", "-m", "base"]);
    sh(&root, &["checkout", "-q", "-b", "side"]);
    write(&root.join("both.ts"), "side\n");
    sh(&root, &["commit", "-qam", "side"]);
    sh(&root, &["checkout", "-q", "main"]);
    write(&root.join("both.ts"), "main\n");
    sh(&root, &["commit", "-qam", "main"]);
    assert!(
        !Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "merge", "-q", "side"]).current_dir(&root).output().unwrap().status.success(),
        "in conflict"
    );
    fs::remove_file(root.join("gone.ts")).unwrap();
    fs::remove_file(root.join("to-folder")).unwrap();
    write(&root.join("to-folder/now.ts"), "now\n");
    fs::remove_dir_all(root.join("to-file")).unwrap();
    write(&root.join("to-file"), "a file\n");
    fs::remove_file(root.join("to-link")).unwrap();
    std::os::unix::fs::symlink("app.ts", root.join("to-link")).unwrap();
    write(&root.join("é space.ts"), "changed\n");
    fs::set_permissions(root.join("run.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    write(&root.join("meant.ts"), "meant\n");
    sh(&root, &["add", "-N", "meant.ts"]);
    let status = sh(&root, &["status", "--porcelain"]);
    take(&root, "kinds").await.unwrap();
    assert_eq!(sh(&root, &["status", "--porcelain"]), status, "the user's index is left alone");
    let listed = sh(&root, &["-c", "core.quotepath=off", "ls-tree", "-r", "--format=%(objectmode) %(path)", "refs/atrium/kinds/1"]);
    let mut listed: Vec<&str> = listed.lines().collect();
    listed.sort_unstable();
    assert_eq!(
        listed,
        [
            "100644 .gitignore",
            "100644 app.ts",
            "100644 both.ts",
            "100644 lib/util.ts",
            "100644 meant.ts",
            "100644 to-file",
            "100644 to-folder/now.ts",
            "100644 é space.ts",
            "100755 run.sh",
            "120000 to-link",
        ]
    );
    assert!(sh(&root, &["show", "refs/atrium/kinds/1:both.ts"]).contains("<<<<<<<"));
}

/// a tracked folder moved away, a link left in its place: git will not look beyond the link, and the checkpoints go on
#[cfg(unix)]
#[tokio::test]
async fn a_tracked_folder_replaced_by_a_link_is_still_kept() {
    let folder = scratch();
    let root = repository(&folder);
    take(&root, "s").await;
    let elsewhere = folder.path.join("elsewhere");
    fs::rename(root.join("lib"), &elsewhere).unwrap();
    write(&elsewhere.join("util.ts"), "theirs, outside\n");
    std::os::unix::fs::symlink(&elsewhere, root.join("lib")).unwrap();
    assert_eq!(take(&root, "s").await, point(2, 2, 1));
    assert_eq!(names(&root, "refs/atrium/s/2"), [".gitignore", "app.ts", "lib"]);
    // going back would write through the link, over a file no checkpoint holds: refused
    assert_eq!(restore(&root, "s", 1).await.unwrap_err(), Failure::Blocked(vec!["lib/util.ts".to_owned()]));
    assert_eq!(read(&elsewhere.join("util.ts")), "theirs, outside\n");
}
