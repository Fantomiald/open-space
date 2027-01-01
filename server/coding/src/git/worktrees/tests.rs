//! The worktrees' git, on real throwaway repositories.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::future::join_all;
use shared::types::{BranchRow, FolderRepo, MergeProblem, Num};
use tokio::task::LocalSet;

use super::testing::{commit, read, repository, scratch, sh, try_sh, write};
use super::*;
use crate::base::claude_folders::project_folder;

fn note(name: Option<&str>) -> BranchNote {
    BranchNote { name: name.map(str::to_owned), ..BranchNote::default() }
}

async fn make(root: &Path, name: &str, about: &str, base: &str, note: BranchNote) -> NewWorktree {
    create_worktree(NewBranch { main_root: root, name, about, base, start: base, note, prefix: BRANCH_PREFIX, folder: "" }).await.unwrap()
}

/// a chosen prefix and folder: the worktree goes there, its branch is listed, hidden from the bases and may be deleted
#[tokio::test]
async fn a_chosen_prefix_and_folder() {
    let scratch = scratch();
    let root = repository(&scratch);
    let folder = scratch.path.join("elsewhere");
    let new =
        NewBranch { main_root: &root, name: "Lina", about: "apple pay", base: "main", start: "main", note: note(Some("Lina")), prefix: "feat/", folder: folder.to_str().unwrap() };
    let made = create_worktree(new).await.unwrap();
    assert_eq!(made.branch, "feat/apple-pay");
    assert_eq!(made.root, folder.join(root.file_name().unwrap()).join("os-apple-pay"));
    let rows: Vec<_> = list_branches(&root).await.unwrap().into_iter().map(|row| (row.branch, row.claude, row.merged)).collect();
    assert_eq!(rows, [("feat/apple-pay".to_owned(), false, true)]);
    assert_eq!(folder_repo(&root).await.unwrap().unwrap().branches, ["main"]);
    drop_branch(&root, &made.branch, Some(&made.root), Some("main")).await.unwrap();
    assert!(!made.root.exists());
    assert_eq!(sh(&root, &["branch", "--list", "feat/*"]).trim(), "");
}

/// a branch squashed into its base has nothing left to bring; one with work of its own does
#[tokio::test]
async fn a_squashed_branch_is_absorbed() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "squash", "main", BranchNote::default()).await;
    commit(&made.root, "one.ts", "1\n");
    commit(&made.root, "two.ts", "2\n");
    assert!(!is_absorbed(&root, "main", &made.branch).await);
    sh(&root, &["merge", "--squash", "-q", &made.branch]);
    sh(&root, &["commit", "-q", "-m", "squashed"]);
    commit(&root, "later.ts", "3\n");
    assert!(is_absorbed(&root, "main", &made.branch).await);
    assert!(!is_absorbed(&root, "gone", &made.branch).await);
}

/// sessions started in the same breath each get a branch, of the same name or not, and nothing is left behind
#[tokio::test]
async fn made_at_the_same_instant_none_fails() {
    let scratch = scratch();
    let root = repository(&scratch);
    let names = ["Lina", "Omar", "Iris", "Hugo", "Lina", "Lina", "Lina", "Lina"];
    let new = |name| NewBranch { main_root: &root, name, about: "", base: "main", start: "main", note: note(Some(name)), prefix: BRANCH_PREFIX, folder: "" };
    let made = join_all(names.map(|name| create_worktree(new(name)))).await;
    let mut branches: Vec<String> = made.into_iter().map(|made| made.unwrap().branch).collect();
    branches.sort();
    assert_eq!(branches, ["os/hugo", "os/iris", "os/lina", "os/lina-2", "os/lina-3", "os/lina-4", "os/lina-5", "os/omar"]);
    let rows = list_branches(&root).await.unwrap();
    assert!(rows.len() == names.len() && rows.iter().all(|row| row.base == "main" && row.name.is_some()), "{rows:?}");
}

/// another git writing the config at that moment is waited for
#[tokio::test]
async fn a_config_taken_for_a_moment_is_waited_for() {
    let scratch = scratch();
    let root = repository(&scratch);
    let lock = root.join(".git").join("config.lock");
    write(&lock, "");
    let (made, ()) = tokio::join!(make(&root, "Lina", "pay", "main", note(Some("Lina"))), async {
        tokio::time::sleep(Duration::from_millis(400)).await;
        fs::remove_file(&lock).unwrap();
    });
    assert_eq!(branch_notes(&root).await[0].0, made.branch);
}

async fn land(root: &Path, made: &NewWorktree, base: &str) -> Result<(), MergeProblem> {
    let landing = Landing { main_root: root.to_owned(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: base.to_owned(), checked: None };
    LocalSet::new().run_until(async { land_branch(landing).await }).await
}

/// a worktree made by hand goes back to the same place in the main checkout; a main checkout, a plain folder, a submodule or a bare repository do not
#[test]
fn a_worktree_made_by_hand_goes_back_to_the_main_checkout() {
    let scratch = scratch();
    let root = repository(&scratch);
    let feature = scratch.path.join("feature");
    sh(&root, &["worktree", "add", "-q", "-b", "feature", "../feature"]);
    write(&feature.join("only-here").join("x.ts"), "x\n");
    assert_eq!(checkout_home(&feature), Some(root.clone()));
    assert_eq!(checkout_home(&feature.join("mobile")), Some(root.join("mobile")));
    // a folder the main checkout does not have goes back to its root
    assert_eq!(checkout_home(&feature.join("only-here")), Some(root.clone()));
    assert_eq!(checkout_home(&root), None);
    assert_eq!(checkout_home(&root.join("mobile")), None);
    let plain = scratch.path.join("plain");
    fs::create_dir(&plain).unwrap();
    assert_eq!(checkout_home(&plain), None);
    let submodule = root.join("vendored");
    write(&submodule.join(".git"), "gitdir: ../.git/modules/vendored\n");
    fs::create_dir_all(root.join(".git").join("modules").join("vendored")).unwrap();
    assert_eq!(checkout_home(&submodule), None);
    sh(&scratch.path, &["clone", "-q", "--bare", "repo", "bare.git"]);
    sh(&scratch.path.join("bare.git"), &["worktree", "add", "-q", "../from-bare", "main"]);
    assert_eq!(checkout_home(&scratch.path.join("from-bare")), None);
}

/// is the main checkout for a worktree, the top of the repository inside it, the folder itself outside git
#[test]
fn the_project_of_a_folder() {
    let scratch = scratch();
    let repo = repository(&scratch);
    sh(&repo, &["worktree", "add", "-q", ".claude/worktrees/os-x", "-b", "os/x"]);
    assert_eq!(project_of(&repo.join("mobile")), repo);
    assert_eq!(project_of(&repo.join(".claude").join("worktrees").join("os-x").join("mobile")), repo);
    let outside = scratch.path.join("loose");
    fs::create_dir(&outside).unwrap();
    assert_eq!(project_of(&outside), outside);
}

/// is never another repository named by a hand-written pointer without git’s link back
#[test]
fn the_project_is_never_one_named_by_hand() {
    let scratch = scratch();
    let repo = repository(&scratch);
    sh(&repo, &["worktree", "add", "-q", ".claude/worktrees/os-x", "-b", "os/x"]);
    let fake = scratch.path.join("impostor");
    let entries = repo.join(".git").join("worktrees");
    // the agent of the impostor folder points it at a worktree entry of repo, or at one it made up in repo
    write(&fake.join(".git"), &format!("gitdir: {}\n", entries.join("os-x").display()));
    assert_eq!(project_of(&fake), fake, "the entry names another folder");
    write(&entries.join("made-up").join("commondir"), "../..\n");
    write(&entries.join("made-up").join("gitdir"), &format!("{}\n", scratch.path.join("elsewhere").join(".git").display()));
    write(&fake.join(".git"), &format!("gitdir: {}\n", entries.join("made-up").display()));
    assert_eq!(project_of(&fake), fake);
}

/// a folder outside git is no repository; inside, its root, branch, branches and changes
#[tokio::test]
async fn a_folder_of_a_repository_gives_its_root_branch_and_changes() {
    let scratch = scratch();
    let outside = scratch.path.join("plain");
    fs::create_dir(&outside).unwrap();
    assert_eq!(folder_repo(&outside).await, Ok(None));
    let root = repository(&scratch);
    sh(&root, &["branch", "develop"]);
    sh(&root, &["branch", "os/lina-old"]);
    write(&root.join("app.ts"), "export const a = 3;\n");
    write(&root.join("new.ts"), "new\n");
    let found = folder_repo(&root.join("mobile")).await.unwrap().unwrap();
    let expected = FolderRepo {
        root: root.to_string_lossy().into_owned(),
        sub: "mobile".into(),
        branch: "main".into(),
        branches: vec!["develop".into(), "main".into()],
        dirty: Num(2.0),
        merged: Num(0.0),
        project: None,
    };
    assert_eq!(found, expected);
}

/// a repository without a commit has no branch to start from
#[tokio::test]
async fn a_repository_without_a_commit_has_no_branch() {
    let scratch = scratch();
    sh(&scratch.path, &["init", "-q", "-b", "main"]);
    let found = folder_repo(&scratch.path).await.unwrap().unwrap();
    assert_eq!((found.branch.as_str(), found.branches.len()), ("", 0));
}

/// a worktree is made in .claude/worktrees on its own branch, excluded from git, named again when taken
#[tokio::test]
async fn a_worktree_is_made_on_its_own_branch() {
    let scratch = scratch();
    let root = repository(&scratch);
    let lina = BranchNote { name: Some("Lina".into()), sub: Some(String::new()), ..BranchNote::default() };
    let made = make(&root, "Lina", "Ajoute Apple Pay au checkout", "main", lina).await;
    assert_eq!(made, NewWorktree { root: root.join(".claude").join("worktrees").join("os-apple-pay-checkout"), branch: "os/apple-pay-checkout".into() });
    assert_eq!(sh(&made.root, &["branch", "--show-current"]).trim(), "os/apple-pay-checkout");
    // the main checkout does not see the folder
    assert_eq!(sh(&root, &["status", "--porcelain"]), "");
    let again = make(&root, "Lina", "Ajoute Apple Pay au checkout", "main", BranchNote::default()).await;
    assert_eq!(again.branch, "os/apple-pay-checkout-2");
    let exclude = read(&root.join(".git").join("info").join("exclude"));
    assert_eq!(exclude.lines().filter(|line| *line == ".claude/worktrees/").count(), 1);
    let notes = branch_notes(&root).await;
    let kept = notes.iter().find(|(branch, _)| *branch == made.branch).map(|(_, note)| note.clone());
    assert_eq!(kept, Some(BranchNote { name: Some("Lina".into()), base: Some("main".into()), made: Some("yes".into()), ..BranchNote::default() }));
}

fn sorted(mut entries: Vec<String>) -> Vec<String> {
    entries.sort();
    entries
}

/// what is copied: .env files and node_modules / Pods folders, or what .worktreeinclude names
#[tokio::test]
async fn what_is_copied_into_a_new_worktree() {
    let scratch = scratch();
    let root = repository(&scratch);
    for (file, text) in [
        (".env", "SECRET=1\n"),
        ("mobile/.env.local", "LOCAL=1\n"),
        ("node_modules/x/index.js", "x\n"),
        ("node_modules/x/.env", "no\n"),
        ("mobile/node_modules/y.js", "y\n"),
        ("mobile/ios/Pods/p.h", "p\n"),
        ("scratch.log", "not this\n"),
    ] {
        write(&root.join(file), text);
    }
    assert_eq!(sorted(included_entries(&root).await), [".env", "mobile/.env.local", "mobile/ios/Pods/", "mobile/node_modules/", "node_modules/"]);
    // Files and dependency folders are independent copies on Windows/Linux, APFS clones on Mac.
    let made = make(&root, "Tom", "dark mode", "main", BranchNote::default()).await;
    assert_eq!(copy_included(&root, &made.root).await, Ok(CopyResult { copied: 5, failed: 0 }));
    assert_eq!(read(&made.root.join(".env")), "SECRET=1\n");
    assert!(made.root.join("mobile/node_modules/y.js").exists());
    assert_eq!(sh(&made.root, &["status", "--porcelain"]), "");
    write(&made.root.join(".env"), "SECRET=2\n");
    write(&made.root.join("mobile/node_modules/y.js"), "modified\n");
    assert_eq!(read(&root.join(".env")), "SECRET=1\n");
    assert_eq!(read(&root.join("mobile/node_modules/y.js")), "y\n");
    assert_eq!(copy_included(&root, &made.root).await, Ok(CopyResult { copied: 0, failed: 0 }), "existing files are never overwritten");
    // a .worktreeinclude says what to take, among what git ignores (a tracked file or one git does not ignore goes with the branch)
    write(&root.join(".worktreeinclude"), ".env\nscratch.log\napp.ts\nmobile/node_modules/\n");
    assert_eq!(sorted(included_entries(&root).await), [".env", "mobile/node_modules/", "node_modules/x/.env"]);
}

/// a branch's status: commits ahead, files, changes not committed, the base's new commits
#[tokio::test]
async fn the_status_of_a_branch() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Zoe", "hero", "main", BranchNote::default()).await;
    let counts = |status: BranchStatus| (status.ahead.0, status.behind.0, status.files.0, status.dirty.0);
    assert_eq!(counts(branch_status(&made.root, "main").await.unwrap()), (0.0, 0.0, 0.0, 0.0));
    commit(&made.root, "hero.ts", "hero\n");
    commit(&made.root, "app.ts", "export const a = 2;\n");
    write(&made.root.join("draft.ts"), "draft\n");
    commit(&root, "other.ts", "other\n");
    let status = branch_status(&made.root, "main").await.unwrap();
    assert!(status.head.len() == 40 && status.head.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(counts(status), (2.0, 1.0, 3.0, 1.0));
    assert!(branch_status(&made.root, "gone").await.is_err());
}

/// landing a branch fast-forwards the base checked out in the main checkout, after the checks
#[tokio::test]
async fn landing_fast_forwards_the_base_of_the_main_checkout() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    commit(&made.root, "pay.ts", "pay\n");
    write(&made.root.join("left.ts"), "left\n");
    assert_eq!(land(&root, &made, "main").await, Err(MergeProblem::Dirty { count: Num(1.0) }));
    fs::remove_file(made.root.join("left.ts")).unwrap();
    // the base moved on: the session must catch up first
    commit(&root, "other.ts", "other\n");
    assert_eq!(land(&root, &made, "main").await, Err(MergeProblem::Behind));
    sh(&made.root, &["rebase", "-q", "main"]);
    // uncommitted changes of the main checkout in a file the branch changes: refused, nothing moved
    write(&root.join("pay.ts"), "mine\n");
    assert_eq!(land(&root, &made, "main").await, Err(MergeProblem::Overlap { count: Num(1.0) }));
    fs::remove_file(root.join("pay.ts")).unwrap();
    // other uncommitted changes stay as they are
    write(&root.join("app.ts"), "export const a = 9;\n");
    assert_eq!(land(&root, &made, "main").await, Ok(()));
    assert_eq!(sh(&root, &["rev-parse", "main"]), sh(&root, &["rev-parse", &made.branch]));
    assert_eq!(read(&root.join("pay.ts")), "pay\n");
    assert_eq!(read(&root.join("app.ts")), "export const a = 9;\n");
}

/// landing a branch on a base checked out nowhere moves the ref; in another worktree, it is refused
#[tokio::test]
async fn landing_on_a_base_not_checked_out_moves_the_ref() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["branch", "release"]);
    let made = make(&root, "Tom", "fix", "release", BranchNote::default()).await;
    commit(&made.root, "fix.ts", "fix\n");
    assert_eq!(land(&root, &made, "release").await, Ok(()));
    assert_eq!(sh(&root, &["rev-parse", "release"]), sh(&root, &["rev-parse", &made.branch]));
    // the main checkout did not move
    assert_eq!(sh(&root, &["branch", "--show-current"]).trim(), "main");
    let elsewhere = scratch.path.join("elsewhere");
    sh(&root, &["worktree", "add", "-q", "../elsewhere", "release"]);
    commit(&made.root, "more.ts", "more\n");
    assert_eq!(land(&root, &made, "release").await, Err(MergeProblem::Elsewhere { folder: elsewhere.to_string_lossy().into_owned() }));
}

/// keeping a branch commits its work as wip, removes its folder, and finds it again for its conversation
#[tokio::test]
async fn a_kept_branch_is_found_again_for_its_conversation() {
    const CONVERSATION: &str = "11111111-2222-3333-4444-555555555555";
    let scratch = scratch();
    let root = repository(&scratch);
    let kept_for = BranchNote { conversation: Some(CONVERSATION.into()), ..BranchNote::default() };
    let made = make(&root, "Nora", "links", "main", kept_for).await;
    write(&made.root.join("links.ts"), "links\n");
    assert_eq!(commit_work(&made.root, "Nora").await, Ok(true));
    assert_eq!(commit_work(&made.root, "Nora").await, Ok(false));
    assert_eq!(sh(&root, &["log", "-1", "--format=%s", &made.branch]).trim(), "wip: Nora");
    assert_eq!(remove_worktree(&root, &made.root, false).await, Ok(()));
    assert!(!made.root.exists());
    let kept = kept_branch_of(&root, CONVERSATION).await.unwrap();
    assert_eq!(kept.map(|(branch, _)| branch), Some(made.branch.clone()));
    let again = recreate_worktree(&root, &made.branch, "").await.unwrap();
    assert_eq!(again, made.root);
    assert_eq!(read(&again.join("links.ts")), "links\n");
    // checked out again: not a kept branch any more
    assert_eq!(kept_branch_of(&root, CONVERSATION).await, Ok(None));
}

/// a worktree with changes is not removed unless forced, and one deleted by hand is only forgotten
#[tokio::test]
async fn a_worktree_with_changes_is_not_removed_unless_forced() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Nora", "links", "main", BranchNote::default()).await;
    write(&made.root.join("links.ts"), "links\n");
    assert!(remove_worktree(&root, &made.root, false).await.is_err());
    assert_eq!(read(&made.root.join("links.ts")), "links\n");
    fs::remove_dir_all(&made.root).unwrap();
    assert_eq!(remove_worktree(&root, &made.root, false).await, Ok(()));
    assert_eq!(worktree_list(&root).await.unwrap().len(), 1);
}

/// the branches of a repository: worktrees of Snowkite and Claude Code, os/* branches without a folder, merged or not
#[tokio::test]
async fn the_branches_of_a_repository() {
    let scratch = scratch();
    let root = repository(&scratch);
    let merged = make(&root, "Hugo", "migration", "main", note(Some("Hugo"))).await;
    let ahead = make(&root, "Tom", "dark mode", "main", note(Some("Tom"))).await;
    commit(&ahead.root, "dark.ts", "dark\n");
    commit(&ahead.root, "mode.ts", "mode\n");
    let dirty = make(&root, "Nora", "links", "main", BranchNote::default()).await;
    write(&dirty.root.join("links.ts"), "links\n");
    sh(&root, &["worktree", "add", "-q", "-b", "worktree-spike", ".claude/worktrees/spike", "main"]);
    sh(&root, &["branch", "os/old-one"]);
    set_branch_note(&root, "os/old-one", &note(Some("Zoé"))).await.unwrap();
    let rows = list_branches(&root).await.unwrap();
    let row = |branch: &str| rows.iter().find(|row| row.branch == branch).unwrap();
    assert_eq!(names(&rows), ["os/dark-mode", "os/links", "os/migration", "os/old-one", "worktree-spike"]);
    assert!(row("os/migration").merged);
    assert_eq!(row("os/migration").name.as_deref(), Some("Hugo"));
    assert_eq!((row("os/dark-mode").ahead.0, row("os/dark-mode").merged), (2.0, false));
    assert_eq!((row("os/links").dirty.0, row("os/links").merged), (1.0, false));
    assert_eq!((row("os/old-one").folder.as_ref(), row("os/old-one").name.as_deref()), (None, Some("Zoé")));
    assert!(row("worktree-spike").claude);
    assert!(!row("os/migration").claude);
    assert!(row("os/migration").at.0 > 0.0);
    drop_branch(&root, &merged.branch, Some(&merged.root), None).await.unwrap();
    drop_branch(&root, &dirty.branch, Some(&dirty.root), None).await.unwrap();
    assert!(!dirty.root.exists());
    assert_eq!(names(&list_branches(&root).await.unwrap()), ["os/dark-mode", "os/old-one", "worktree-spike"]);
}

fn names(rows: &[BranchRow]) -> Vec<String> {
    sorted(rows.iter().map(|row| row.branch.clone()).collect())
}

/// a conversation's transcripts move from one folder's key to another's, sub-agents included
#[tokio::test]
async fn transcripts_move_from_one_folders_key_to_anothers() {
    const ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let scratch = scratch();
    let home = scratch.path.join("home");
    let (from, to) = (project_folder("/work/garden/.claude/worktrees/os-lina", &home), project_folder("/work/garden", &home));
    write(&from.join(format!("{ID}.jsonl")), "{\"a\":1}\n");
    write(&from.join(ID).join("subagents").join("agent-1.jsonl"), "{}\n");
    move_conversation("/work/garden/.claude/worktrees/os-lina", "/work/garden", &[ID, ID], &home).await.unwrap();
    assert_eq!(read(&to.join(format!("{ID}.jsonl"))), "{\"a\":1}\n");
    assert!(to.join(ID).join("subagents").join("agent-1.jsonl").exists());
    assert!(!from.join(format!("{ID}.jsonl")).exists());
    assert!(!from.join(ID).exists());
    assert!(!from.exists(), "the empty key of the worktree goes too");
}

/// a transcript already there is kept when it is the larger one, and no sub-agent's file is written over
#[tokio::test]
async fn the_larger_transcript_stays() {
    const ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let scratch = scratch();
    let home = scratch.path.join("home");
    let (from, to) = (project_folder("/a", &home), project_folder("/b", &home));
    let file = format!("{ID}.jsonl");
    write(&from.join(&file), "short\n");
    write(&to.join(&file), "the longer one\n");
    write(&from.join(ID).join("agent.jsonl"), "from\n");
    write(&to.join(ID).join("agent.jsonl"), "there\n");
    move_conversation("/a", "/b", &[ID], &home).await.unwrap();
    assert_eq!(read(&to.join(&file)), "the longer one\n");
    assert_eq!(read(&to.join(format!("{file}.from--a"))), "short\n");
    assert_eq!(read(&to.join(ID).join("agent.jsonl")), "there\n");
}

/// a worktree off its branch (a detached HEAD, a rebase under way) is never landed: its work is not on the branch
#[tokio::test]
async fn a_worktree_off_its_branch_is_never_landed() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    commit(&made.root, "pay.ts", "pay\n");
    sh(&made.root, &["checkout", "-q", "--detach"]);
    commit(&made.root, "more.ts", "more\n");
    assert!(matches!(land(&root, &made, "main").await, Err(MergeProblem::Git { .. })));
    assert_eq!(sh(&root, &["log", "-1", "--format=%s", "main"]).trim(), "init");
    let refused = check_on_branch(&made.root, &made.branch).await.unwrap_err();
    assert!(refused.0.contains("plus sur la branche"), "{}", refused.0);
    // a rebase stopped on a conflict: refused too
    sh(&made.root, &["checkout", "-q", &made.branch]);
    commit(&made.root, "app.ts", "export const a = 2;\n");
    commit(&root, "app.ts", "export const a = 3;\n");
    assert!(try_sh(&made.root, &["rebase", "-q", "main"]).is_err());
    assert!(check_on_branch(&made.root, &made.branch).await.is_err());
}

/// what was checked is what lands: a branch that is another commit by then is left alone, and the base too
#[tokio::test]
async fn only_the_commit_that_was_checked_lands() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    commit(&made.root, "pay.ts", "pay\n");
    let head = |rev: &str| sh(&root, &["rev-parse", rev]).trim().to_owned();
    let (base, checked) = (head("main"), head(&made.branch));
    let landing =
        |checked: &str| Landing { main_root: root.clone(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: "main".into(), checked: Some(checked.to_owned()) };
    commit(&made.root, "late.ts", "late\n");
    let local = LocalSet::new();
    assert_eq!(local.run_until(async { land_branch(landing(&checked)).await }).await, Err(MergeProblem::Behind));
    assert_eq!(head("main"), base);
    let now = head(&made.branch);
    assert_eq!(local.run_until(async { land_branch(landing(&now)).await }).await, Ok(()));
    assert_eq!(head("main"), now);
}

/// two merges into one base at once: the base never loses the commit of either
#[tokio::test]
async fn two_merges_into_one_base_at_once() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["branch", "release"]);
    let first = make(&root, "Lina", "one", "release", BranchNote::default()).await;
    let second = make(&root, "Tom", "two", "release", BranchNote::default()).await;
    commit(&first.root, "one.ts", "one\n");
    commit(&second.root, "two.ts", "two\n");
    let landing = |made: &NewWorktree| Landing { main_root: root.clone(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: "release".into(), checked: None };
    let local = LocalSet::new();
    for _ in 0..3 {
        let outcomes = local.run_until(async { join_all([&first, &second].map(|made| land_branch(landing(made)))).await }).await;
        // what landed is in the base: a merge that would drop the other's commit is refused instead
        for (made, outcome) in [&first, &second].iter().zip(&outcomes) {
            if outcome.is_ok() {
                sh(&root, &["merge-base", "--is-ancestor", &made.branch, "release"]);
            }
        }
        // one after the other: the second one finds the base moved, and catches up
        assert_eq!(outcomes, [Ok(()), Err(MergeProblem::Behind)]);
        // the one that lost catches up for the next round
        sh(&root, &["branch", "-f", "release", "main"]);
    }
}

/// a merge goes on when nobody waits for it any more
#[tokio::test]
async fn a_merge_goes_on_when_nobody_waits() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    commit(&made.root, "pay.ts", "pay\n");
    let landing = Landing { main_root: root.clone(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: "main".into(), checked: None };
    LocalSet::new()
        .run_until(async {
            drop(land_branch(landing));
            for _ in 0..200 {
                if sh(&root, &["rev-parse", "main"]) == sh(&root, &["rev-parse", &made.branch]) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await;
    assert_eq!(sh(&root, &["rev-parse", "main"]), sh(&root, &["rev-parse", &made.branch]));
}

/// a worktree locked by a program still running, or by hand, is in use; one whose Claude Code ended is not
#[test]
fn a_locked_worktree_is_in_use() {
    let text = [
        "worktree /r",
        "HEAD 1",
        "branch refs/heads/main",
        "",
        "worktree /r/.claude/worktrees/probe",
        "HEAD 1",
        "branch refs/heads/worktree-probe",
        "locked claude session probe (pid 465 start Wed Oct 21 11:33:55 2026)",
        "",
        "worktree /r/.claude/worktrees/mine",
        "HEAD 1",
        "branch refs/heads/mine",
        "locked",
        "",
    ]
    .join("\n");
    let entries = parse_worktree_list(&text);
    let (cc, hand) = (&entries[1], &entries[2]);
    assert_eq!(cc.lock, "claude session probe (pid 465 start Wed Oct 21 11:33:55 2026)");
    assert_eq!((cc.path.as_path(), cc.branch.as_deref()), (Path::new("/r/.claude/worktrees/probe"), Some("worktree-probe")));
    assert!(in_use(cc, |pid| pid == 465));
    assert!(!in_use(cc, |_| false));
    assert!(in_use(hand, |_| false));
    assert!(is_alive(i32::try_from(std::process::id()).unwrap()));
    // beyond any system's process numbers
    assert!(!is_alive(2_000_000_000));
}

/// the cleaning panel: a worktree in use is marked, os/* branches Snowkite did not make are not listed, a user branch is never deleted
#[tokio::test]
async fn the_cleaning_panel_leaves_what_is_the_users() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["worktree", "add", "-q", "-b", "worktree-spike", ".claude/worktrees/spike", "main"]);
    let reason = format!("claude session spike (pid {} start now)", std::process::id());
    sh(&root, &["worktree", "lock", "--reason", &reason, ".claude/worktrees/spike"]);
    sh(&root, &["branch", "os/linux-support"]);
    let mine: PathBuf = root.join(".claude").join("worktrees").join("develop");
    sh(&root, &["worktree", "add", "-q", "-b", "develop", ".claude/worktrees/develop", "main"]);
    let rows = list_branches(&root).await.unwrap();
    assert_eq!(names(&rows), ["develop", "worktree-spike"]);
    let used = |branch: &str| rows.iter().find(|row| row.branch == branch).unwrap().in_use;
    assert!(used("worktree-spike"));
    assert!(!used("develop"));
    // the user's own branch, checked out there: its folder goes, the branch stays
    drop_branch(&root, "develop", Some(&mine), None).await.unwrap();
    assert!(!mine.exists());
    assert_eq!(sh(&root, &["branch", "--list", "develop"]).trim(), "develop");
}

/// a branch whose base was deleted is counted against the main branch, and not called merged
#[tokio::test]
async fn a_branch_whose_base_is_gone_is_counted_against_main() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["branch", "feature"]);
    let made = make(&root, "Iris", "menu", "feature", BranchNote::default()).await;
    commit(&made.root, "menu.ts", "menu\n");
    sh(&root, &["branch", "-D", "feature"]);
    let rows = list_branches(&root).await.unwrap();
    let row = rows.iter().find(|row| row.branch == made.branch).unwrap();
    assert_eq!((row.base.as_str(), row.ahead.0, row.merged), ("main", 1.0, false));
}

/// deleting a branch only when it is all in another one
#[tokio::test]
async fn deleting_a_branch_only_when_it_is_all_in_another() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["branch", "os/done"]);
    sh(&root, &["checkout", "-q", "-b", "os/work"]);
    commit(&root, "work.ts", "work\n");
    sh(&root, &["checkout", "-q", "main"]);
    assert_eq!(delete_branch(&root, "os/work", Some("main")).await, Ok(false));
    assert_eq!(delete_branch(&root, "os/done", Some("main")).await, Ok(true));
    assert_eq!(sh(&root, &["branch", "--list", "os/*"]).trim(), "os/work");
}

/// a borrowed conversation goes on in its worktree, else on the branch it last worked on, else nowhere
#[tokio::test]
async fn where_a_borrowed_conversation_goes_on() {
    const ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let scratch = scratch();
    let root = repository(&scratch);
    let home = scratch.path.join("home");
    let made = make(&root, "Ana", "cart", "main", BranchNote::default()).await;
    let key = project_folder(&made.root.to_string_lossy(), &home);
    write(&key.join(format!("{ID}.jsonl")), "{\"type\":\"user\",\"gitBranch\":\"os/cart\"}\n");
    assert_eq!(borrowed_place(&root, &key, ID, &home).await, Ok(Some(Borrowed { root: Some(made.root.clone()), branch: "os/cart".into() })));
    remove_worktree(&root, &made.root, false).await.unwrap();
    assert_eq!(borrowed_place(&root, &key, ID, &home).await, Ok(Some(Borrowed { root: None, branch: "os/cart".into() })));
    delete_branch(&root, "os/cart", None).await.unwrap();
    assert_eq!(borrowed_place(&root, &key, ID, &home).await, Ok(None));
}

/// a pull request needs a remote and gh
#[tokio::test]
async fn a_pull_request_needs_a_remote_and_gh() {
    let scratch = scratch();
    let root = repository(&scratch);
    let bin = scratch.path.join("bin");
    let gh = bin.join(if cfg!(windows) { "gh.exe" } else { "gh" });
    write(&gh, "#!/bin/sh\n");
    #[cfg(unix)]
    fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = bin.to_string_lossy();
    assert!(!can_open_pull_request(&root, &path).await);
    sh(&root, &["remote", "add", "origin", "https://example.com/x.git"]);
    assert!(can_open_pull_request(&root, &path).await);
}

/// a branch of the user's kept without a worktree gets a folder named after it
#[tokio::test]
async fn a_users_branch_gets_a_folder_named_after_it() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["branch", "feature/new+menu"]);
    let again = recreate_worktree(&root, "feature/new+menu", "").await.unwrap();
    assert_eq!(again, root.join(".claude").join("worktrees").join("os-feature-new-menu"));
}

/// work is committed even where git has no identity, and no hook keeps it out
#[tokio::test]
async fn work_is_saved_without_an_identity_nor_the_hooks() {
    let scratch = scratch();
    let root = repository(&scratch);
    sh(&root, &["config", "user.name", ""]);
    write(&root.join(".git").join("hooks").join("pre-commit"), "#!/bin/sh\nexit 1\n");
    #[cfg(unix)]
    fs::set_permissions(root.join(".git").join("hooks").join("pre-commit"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    write(&root.join("new.ts"), "new\n");
    assert_eq!(commit_work(&root, "Ana").await, Ok(true));
    assert_eq!(sh(&root, &["log", "-1", "--format=%s by %an"]).trim(), "wip: Ana by Snowkite");
}

/// sub-agents' transcripts that could not all be copied stay where they were
#[tokio::test]
async fn transcripts_that_cannot_be_copied_stay() {
    const ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let scratch = scratch();
    let home = scratch.path.join("home");
    let (from, to) = (project_folder("/a", &home), project_folder("/b", &home));
    write(&from.join(ID).join("agent.jsonl"), "from\n");
    write(&to.join(ID), "a file where the folder goes\n");
    assert!(move_conversation("/a", "/b", &[ID], &home).await.is_err());
    assert_eq!(read(&from.join(ID).join("agent.jsonl")), "from\n");
}

/// a name that is a file on one side and a folder on the other stops the move, and the source stays
#[tokio::test]
async fn transcripts_that_clash_with_a_folder_stay() {
    const ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let scratch = scratch();
    let home = scratch.path.join("home");
    let (from, to) = (project_folder("/a", &home), project_folder("/b", &home));
    write(&from.join(ID).join("agent"), "only copy\n");
    fs::create_dir_all(to.join(ID).join("agent")).unwrap();
    assert!(move_conversation("/a", "/b", &[ID], &home).await.is_err());
    assert_eq!(read(&from.join(ID).join("agent")), "only copy\n");
    // nor is a folder poured through a link to another one
    #[cfg(unix)]
    {
        let (from, to) = (project_folder("/c", &home), project_folder("/d", &home));
        write(&from.join(ID).join("agent"), "only copy\n");
        fs::create_dir_all(scratch.path.join("elsewhere")).unwrap();
        fs::create_dir_all(&to).unwrap();
        std::os::unix::fs::symlink(scratch.path.join("elsewhere"), to.join(ID)).unwrap();
        assert!(move_conversation("/c", "/d", &[ID], &home).await.is_err());
        assert_eq!(read(&from.join(ID).join("agent")), "only copy\n");
        // nor a link where a file is
        let (from, to) = (project_folder("/e", &home), project_folder("/f", &home));
        fs::create_dir_all(from.join(ID)).unwrap();
        std::os::unix::fs::symlink("agent", from.join(ID).join("link")).unwrap();
        write(&to.join(ID).join("link"), "a file\n");
        assert!(move_conversation("/e", "/f", &[ID], &home).await.is_err());
        assert!(from.join(ID).join("link").is_symlink());
    }
}

/// the plain copy keeps a link as it is written, writes over nothing, and refuses what is not a file
#[cfg(unix)]
#[test]
fn a_plain_copy_keeps_links_and_writes_over_nothing() {
    let scratch = scratch();
    let (source, target) = (scratch.path.join("source"), scratch.path.join("target"));
    write(&source.join("lib").join("a.js"), "a\n");
    std::os::unix::fs::symlink("lib/a.js", source.join("link")).unwrap();
    copy_tree(&source, &target).unwrap();
    assert_eq!(fs::read_link(target.join("link")).unwrap(), Path::new("lib/a.js"));
    assert_eq!(read(&target.join("lib").join("a.js")), "a\n");
    write(&target.join("lib").join("a.js"), "changed\n");
    assert!(copy_tree(&source, &target).is_err());
    assert_eq!(read(&target.join("lib").join("a.js")), "changed\n");
    // a pipe would be read for ever
    assert!(std::process::Command::new("mkfifo").arg(source.join("pipe")).status().unwrap().success());
    assert!(copy_tree(&source.join("pipe"), &scratch.path.join("pipe")).is_err());
}

fn ignoring(scratch: &testing::Scratch) -> PathBuf {
    let root = repository(scratch);
    commit(&root, ".gitignore", "node_modules/\n.env*\nPods/\n*.sqlite\n*.log\ndata/\n.next/\nbuilt/\n");
    write(&root.join(".env"), "KEY=main\n");
    root
}

async fn local_names(folder: &Path) -> Vec<String> {
    let mut found = local_files(folder).await.unwrap();
    found.sort();
    found
}

/// the same file as the main folder's, an empty one and what a tool makes again are not the worktree's own
#[tokio::test]
async fn what_the_main_folder_has_too_is_not_local() {
    let scratch = scratch();
    let root = ignoring(&scratch);
    write(&root.join("data").join("seed.txt"), "seed\n");
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    write(&made.root.join(".env"), "KEY=main\n");
    write(&made.root.join("data").join("seed.txt"), "seed\n");
    write(&made.root.join("empty.sqlite"), "");
    write(&made.root.join("debug.log"), "noise\n");
    write(&made.root.join("node_modules").join("a").join("index.js"), "a\n");
    write(&made.root.join(".next").join("page.js"), "built\n");
    write(&made.root.join("built").join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55\n");
    write(&made.root.join("built").join("program"), "built\n");
    assert!(local_names(&made.root).await.is_empty());
    assert!(list_branches(&root).await.unwrap()[0].merged);
}

/// an ignored file changed in the worktree, or only there, is its own; a folder is named once
#[tokio::test]
async fn what_only_the_worktree_has_is_local() {
    let scratch = scratch();
    let root = ignoring(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    write(&made.root.join(".env"), "KEY=here\n");
    write(&made.root.join("local.sqlite"), "rows\n");
    write(&made.root.join("data").join("a.csv"), "1\n");
    write(&made.root.join("data").join("b.csv"), "2\n");
    assert_eq!(local_names(&made.root).await, [".env", "data/", "local.sqlite"]);
    assert_eq!(branch_status(&made.root, "main").await.unwrap().local_files.len(), 3);
    let row = &list_branches(&root).await.unwrap()[0];
    assert_eq!((row.merged, row.unread, row.local_files.len()), (false, false, 3));
}

/// a git status that fails is not a clean worktree
#[tokio::test]
async fn a_worktree_git_cannot_read_is_not_merged() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote::default()).await;
    assert!(list_branches(&root).await.unwrap()[0].merged);
    let index = sh(&made.root, &["rev-parse", "--git-path", "index"]);
    fs::write(made.root.join(index.trim()), "not an index").unwrap();
    let row = &list_branches(&root).await.unwrap()[0];
    assert_eq!((row.merged, row.unread), (false, true));
}

/// a folder kept with its branch is found again by its conversation, until that is forgotten
#[tokio::test]
async fn a_kept_folder_is_found_by_its_conversation() {
    let scratch = scratch();
    let root = repository(&scratch);
    let made = make(&root, "Lina", "pay", "main", BranchNote { conversation: Some("c1".to_owned()), ..BranchNote::default() }).await;
    let (folder, branch, _) = kept_folder_of(&root, "c1").await.unwrap().unwrap();
    assert_eq!((folder, &branch), (made.root, &made.branch));
    forget_conversation(&root, &made.branch).await;
    assert_eq!(kept_folder_of(&root, "c1").await, Ok(None));
}
