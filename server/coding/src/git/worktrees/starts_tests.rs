//! Bases, worktrees and pull requests a session starts from, on real throwaway repositories and a remote of their own.

use std::path::{Path, PathBuf};

use super::super::testing::{Scratch, commit, repository, scratch, sh, write};
use super::super::{BranchNote, branch_status, create_worktree, delete_made_branch, drop_branch, land_branch};
use super::*;
use crate::git::repo::push_branch;
use crate::git::worktrees::{Landing, NewBranch};
use shared::lists::worktrees::BRANCH_PREFIX;

/// `root` and a colleague's clone of the same remote.
struct Shared {
    _folder: Scratch,
    root: PathBuf,
    colleague: PathBuf,
    remote: PathBuf,
}

fn shared() -> Shared {
    let folder = scratch();
    let root = repository(&folder);
    let remote = folder.path.join("remote.git");
    sh(&folder.path, &["clone", "-q", "--bare", "repo", "remote.git"]);
    sh(&root, &["remote", "add", "origin", remote.to_str().unwrap()]);
    sh(&root, &["fetch", "-q"]);
    sh(&folder.path, &["clone", "-q", "remote.git", "colleague"]);
    let colleague = folder.path.join("colleague");
    Shared { root, colleague, remote, _folder: folder }
}

fn head(folder: &Path, name: &str) -> String {
    sh(folder, &["rev-parse", name]).trim().to_owned()
}

async fn branch_at(root: &Path, start: &str) -> super::super::NewWorktree {
    let new = NewBranch { main_root: root, name: "Lina", about: "pay", base: "main", start, note: BranchNote::default(), prefix: BRANCH_PREFIX, folder: "" };
    create_worktree(new).await.unwrap()
}

fn pull(number: u32, head: &str, fork: Option<Fork>) -> PullStart {
    PullStart {
        number,
        title: "Round the total".to_owned(),
        url: format!("https://github.com/acme/web/pull/{number}"),
        head: head.to_owned(),
        base: "main".to_owned(),
        reference: format!("refs/pull/{number}/head"),
        fork,
    }
}

/// A pull request of `branch`, as the forge keeps it on the remote.
fn propose(shared: &Shared, number: u32, branch: &str) {
    sh(&shared.colleague, &["checkout", "-q", "-B", branch, "origin/main"]);
    commit(&shared.colleague, "total.ts", &format!("{number}\n"));
    sh(&shared.colleague, &["push", "-q", "origin", &format!("HEAD:refs/pull/{number}/head")]);
}

#[tokio::test]
async fn a_base_behind_its_remote_starts_from_the_remote_and_counts_only_the_sessions_work() {
    let shared = shared();
    let root = &shared.root;
    commit(&shared.colleague, "theirs.ts", "1\n");
    sh(&shared.colleague, &["push", "-q", "origin", "main"]);
    assert_eq!(BaseRefs::of(root, "main").await.tip(), "refs/heads/main", "not heard of yet");
    assert!(fetch_base(root, "main").await);
    let refs = BaseRefs::of(root, "main").await;
    assert_eq!((refs.tip(), refs.are_apart()), ("refs/remotes/origin/main", false));
    assert_eq!(refs.named(), ("origin/main".to_owned(), "main origin/main".to_owned()));

    let made = branch_at(root, refs.tip()).await;
    assert!(made.root.join("theirs.ts").exists());
    assert_ne!(head(root, "main"), head(root, "origin/main"), "the user's own branch is left where it is");
    let status = branch_status(&made.root, "main").await.unwrap();
    assert_eq!((status.ahead.0, status.behind.0, status.files.0), (0.0, 0.0, 0.0));
    commit(&made.root, "mine.ts", "2\n");
    let status = branch_status(&made.root, "main").await.unwrap();
    assert_eq!((status.ahead.0, status.files.0), (1.0, 1.0));

    let landing = Landing { main_root: root.clone(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: "main".to_owned(), checked: None };
    let landed = tokio::task::LocalSet::new().run_until(async { land_branch(landing).await }).await;
    assert_eq!(landed, Ok(()));
    assert_eq!(head(root, "main"), head(&made.root, "HEAD"));
}

#[tokio::test]
async fn a_base_that_went_its_own_way_is_the_users() {
    let shared = shared();
    commit(&shared.colleague, "theirs.ts", "1\n");
    sh(&shared.colleague, &["push", "-q", "origin", "main"]);
    commit(&shared.root, "ours.ts", "2\n");
    assert!(fetch_base(&shared.root, "main").await);
    let refs = BaseRefs::of(&shared.root, "main").await;
    assert_eq!((refs.tip(), refs.are_apart()), ("refs/heads/main", true));
}

#[tokio::test]
async fn a_branch_only_the_remote_has_is_a_base_and_gets_one_here_once_landed_on() {
    let shared = shared();
    let root = &shared.root;
    sh(&shared.colleague, &["checkout", "-q", "-b", "next"]);
    commit(&shared.colleague, "next.ts", "1\n");
    sh(&shared.colleague, &["push", "-q", "origin", "next"]);
    assert_eq!(remote_branches(root, false).await, Vec::<String>::new());
    assert_eq!(remote_branches(root, true).await, ["next"]);
    assert!(fetch_base(root, "next").await);
    assert!(!fetch_base(root, "never").await);
    let refs = BaseRefs::of(root, "next").await;
    assert_eq!((refs.local(), refs.tip()), (None, "refs/remotes/origin/next"));
    let made = branch_at(root, refs.tip()).await;
    commit(&made.root, "mine.ts", "2\n");
    let landing = Landing { main_root: root.clone(), worktree_root: made.root.clone(), branch: made.branch.clone(), base: "next".to_owned(), checked: None };
    assert_eq!(tokio::task::LocalSet::new().run_until(async { land_branch(landing).await }).await, Ok(()));
    assert_eq!(head(root, "refs/heads/next"), head(&made.root, "HEAD"));
}

#[tokio::test]
async fn a_pull_request_is_worked_on_in_its_own_branch() {
    let shared = shared();
    let root = &shared.root;
    propose(&shared, 12, "total");
    sh(&shared.colleague, &["push", "-q", "origin", "total"]);
    let place = open_pull(root, &pull(12, "total", None), BranchNote::default(), "").await.unwrap();
    assert_eq!((place.branch.as_str(), place.made), ("total", true));
    assert_eq!(head(&place.root, "HEAD"), head(&shared.colleague, "total"));
    commit(&place.root, "more.ts", "1\n");
    assert!(push_branch(place.root.to_str().unwrap(), None).await.ok);
    assert_eq!(head(&shared.remote, "refs/heads/total"), head(&place.root, "HEAD"));

    let again = open_pull(root, &pull(12, "total", None), BranchNote::default(), "").await.unwrap();
    assert_eq!(again, PullPlace { made: false, ..place });
}

#[tokio::test]
async fn a_branch_here_follows_its_pull_request_unless_it_holds_work_of_its_own() {
    let shared = shared();
    let root = &shared.root;
    sh(root, &["branch", "total", "main"]);
    propose(&shared, 12, "total");
    let place = open_pull(root, &pull(12, "total", None), BranchNote::default(), "").await.unwrap();
    assert_eq!(head(&place.root, "HEAD"), head(&shared.colleague, "total"));
    assert!(delete_made_branch(root, "total", None).await.unwrap());
    drop_branch(root, "total", Some(&place.root), None).await.unwrap();
    assert!(!place.root.exists());
    assert_eq!(head(root, "refs/heads/total"), head(&shared.colleague, "total"), "the user's branch stays when its folder goes");

    sh(root, &["checkout", "-q", "-b", "mine"]);
    commit(root, "mine.ts", "1\n");
    let own = head(root, "mine");
    propose(&shared, 13, "mine");
    let refused = open_pull(root, &pull(13, "mine", None), BranchNote::default(), "").await.unwrap_err();
    assert_eq!(refused.0, (st().worktree.pull_in_main)("mine"));
    sh(root, &["checkout", "-q", "main"]);
    let place = open_pull(root, &pull(13, "mine", None), BranchNote::default(), "").await.unwrap();
    assert_eq!(head(&place.root, "HEAD"), own);
}

#[tokio::test]
async fn a_fork_never_takes_a_name_of_the_project_nor_one_a_shell_would_run() {
    let shared = shared();
    let root = &shared.root;
    let from = |repo: Option<&str>| Some(Fork { owner: "lea".to_owned(), repo: repo.map(str::to_owned) });
    propose(&shared, 20, "from-main");
    let place = open_pull(root, &pull(20, "main", from(None)), BranchNote::default(), "").await.unwrap();
    assert_eq!(place.branch, "lea-main");
    assert_eq!(push_target(root, "lea-main").await, None, "a fork deleted since takes no push");
    propose(&shared, 21, "from-odd");
    let place = open_pull(root, &pull(21, "x;curl$IFS`id`", from(None)), BranchNote::default(), "").await.unwrap();
    assert_eq!(place.branch, "pr-21");
}

#[test]
fn a_fork_is_reached_as_the_project_is() {
    let address = |project: &str| fork_address(project, "lea/web-2");
    assert_eq!(address("git@github.com:acme/web.git\n").as_deref(), Some("git@github.com:lea/web-2.git"));
    assert_eq!(address("https://github.com/acme/web").as_deref(), Some("https://github.com/lea/web-2"));
    assert_eq!(address("https://gitlab.com/acme/shop/web.git").as_deref(), Some("https://gitlab.com/lea/web-2.git"));
    assert_eq!(address("/tmp/web"), None);
}

#[tokio::test]
async fn only_worktrees_on_a_branch_that_nothing_uses_are_taken_over() {
    let folder = scratch();
    let root = repository(&folder);
    for name in ["free", "locked", "loose"] {
        sh(&root, &["worktree", "add", "-q", "-b", name, folder.path.join(name).to_str().unwrap()]);
    }
    sh(&root, &["worktree", "lock", folder.path.join("locked").to_str().unwrap()]);
    sh(&folder.path.join("loose"), &["checkout", "-q", "--detach"]);
    write(&folder.path.join("free").join("draft.ts"), "x");
    let found: Vec<_> = usable_worktrees(&root).await.unwrap().into_iter().map(|entry| entry.path).collect();
    assert_eq!(found, [folder.path.join("free")]);
}
