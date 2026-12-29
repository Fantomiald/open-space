//! What git says a session leaves behind in its folder: files not committed, commits not pushed. Read-only, never
//! prompts, never takes a lock.

use std::path::Path;
use std::time::Duration;

use shared::types::{GitPending, Num};

use super::exec::{exec, git};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// What git wrote, None when it failed.
async fn output(cwd: &Path, args: &[&str]) -> Option<String> {
    let ran = exec(git(cwd, args), None, TIMEOUT, MAX_OUTPUT).await;
    (ran.code == 0).then_some(ran.stdout)
}

fn count(output: Option<String>) -> u32 {
    output.and_then(|text| text.trim().parse().ok()).unwrap_or(0)
}

/// Commits on HEAD that no other local branch nor any remote branch holds.
async fn commits_only_here(cwd: &Path, branch: &str) -> u32 {
    let exclude = format!("--exclude={branch}");
    count(output(cwd, &["rev-list", "--count", "HEAD", "--not", &exclude, "--branches", "--remotes"]).await)
}

/// What the repository at `cwd` holds that is not yet safe elsewhere, or None when it is not a repository or nothing is
/// pending.
pub async fn read_git_pending(cwd: &Path) -> Option<GitPending> {
    let status = output(cwd, &["status", "--porcelain", "--ignore-submodules=all"]).await?;
    let dirty = status.split('\n').filter(|line| !line.trim().is_empty()).count() as u32;
    let branch = output(cwd, &["symbolic-ref", "--short", "-q", "HEAD"]).await.map(|name| name.trim().to_owned()).unwrap_or_default();
    let detached = branch.is_empty();
    let upstream = if detached { None } else { output(cwd, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).await };
    // nothing to say of commits in a repository with no remote, nor on a branch whose remote one is gone (a merged PR's)
    let has_remote = !detached && upstream.is_none() && output(cwd, &["remote"]).await.is_some_and(|names| !names.trim().is_empty());
    let gone = has_remote && output(cwd, &["config", "--get", &format!("branch.{branch}.merge")]).await.is_some();
    let pending = |unpushed: u32, no_upstream: bool| GitPending { dirty: Num(dirty.into()), unpushed: Num(unpushed.into()), no_upstream, branch: branch.clone() };
    if !detached && upstream.is_none() && (!has_remote || gone) {
        return (dirty > 0).then(|| pending(0, false));
    }
    let no_upstream = !detached && upstream.is_none();
    let unpushed = if detached {
        0
    } else if no_upstream {
        commits_only_here(cwd, &branch).await
    } else {
        count(output(cwd, &["rev-list", "--count", "@{u}..HEAD"]).await)
    };
    (dirty > 0 || unpushed > 0).then(|| pending(unpushed, no_upstream && unpushed > 0))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::{Path, PathBuf};

    use shared::types::{GitPending, Num};

    use super::super::testing::{Scratch, scratch, sh, write};
    use super::*;

    fn commit(cwd: &Path, file: &str) {
        thread_local!(static COUNT: Cell<u32> = const { Cell::new(0) });
        COUNT.set(COUNT.get() + 1);
        write(&cwd.join(file), &format!("{file} {}\n", COUNT.get()));
        sh(cwd, &["add", "."]);
        sh(cwd, &["commit", "-q", "-m", file]);
    }

    /// A clone of a bare repository with one commit on main, up to date with its upstream.
    fn clone() -> (Scratch, PathBuf) {
        let folder = scratch();
        let (remote, seed, root) = (folder.path.join("remote.git"), folder.path.join("seed"), folder.path.join("repo"));
        sh(&folder.path, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
        fs::create_dir(&seed).unwrap();
        sh(&seed, &["init", "-q", "-b", "main"]);
        commit(&seed, "README.md");
        sh(&seed, &["push", "-q", remote.to_str().unwrap(), "main"]);
        sh(&folder.path, &["clone", "-q", "remote.git", "repo"]);
        (folder, root)
    }

    fn pending(dirty: u32, unpushed: u32, no_upstream: bool, branch: &str) -> Option<GitPending> {
        Some(GitPending { dirty: Num(dirty.into()), unpushed: Num(unpushed.into()), no_upstream, branch: branch.to_owned() })
    }

    /// says nothing outside a repository, or when all is committed and pushed
    #[tokio::test]
    async fn says_nothing_outside_a_repository_or_when_all_is_pushed() {
        let plain = scratch();
        assert_eq!(read_git_pending(&plain.path).await, None);
        assert_eq!(read_git_pending(&plain.path.join("missing")).await, None);
        let (_folder, root) = clone();
        assert_eq!(read_git_pending(&root).await, None);
    }

    /// counts the files not committed and the commits not pushed
    #[tokio::test]
    async fn counts_the_files_not_committed_and_the_commits_not_pushed() {
        let (_folder, root) = clone();
        write(&root.join("README.md"), "changed\n");
        assert_eq!(read_git_pending(&root).await, pending(1, 0, false, "main"));
        sh(&root, &["checkout", "-q", "--", "README.md"]);
        commit(&root, "a.txt");
        commit(&root, "b.txt");
        assert_eq!(read_git_pending(&root).await, pending(0, 2, false, "main"));
    }

    /// says nothing of a new branch without a commit of its own, and counts those of a branch never pushed
    #[tokio::test]
    async fn counts_the_commits_of_a_branch_never_pushed() {
        let (_folder, root) = clone();
        sh(&root, &["checkout", "-q", "-b", "feature"]);
        assert_eq!(read_git_pending(&root).await, None);
        commit(&root, "feature.txt");
        assert_eq!(read_git_pending(&root).await, pending(0, 1, true, "feature"));
    }

    /// says nothing of commits in a repository with no remote, nor on a branch whose remote one was deleted
    #[tokio::test]
    async fn says_nothing_of_commits_without_a_remote_branch_to_go_to() {
        let local = scratch();
        sh(&local.path, &["init", "-q", "-b", "main"]);
        commit(&local.path, "notes.md");
        assert_eq!(read_git_pending(&local.path).await, None);
        write(&local.path.join("notes.md"), "changed\n");
        assert_eq!(read_git_pending(&local.path).await, pending(1, 0, false, "main"));
        let (_folder, root) = clone();
        sh(&root, &["checkout", "-q", "-b", "merged"]);
        commit(&root, "merged.txt");
        sh(&root, &["push", "-q", "-u", "origin", "merged"]);
        sh(&root, &["push", "-q", "origin", "--delete", "merged"]);
        sh(&root, &["fetch", "-q", "--prune"]);
        assert_eq!(read_git_pending(&root).await, None);
    }

    /// a detached HEAD has no branch to name and no commit to push
    #[tokio::test]
    async fn a_detached_head_counts_its_changes_alone() {
        let (_folder, root) = clone();
        sh(&root, &["checkout", "-q", "--detach"]);
        commit(&root, "a.txt");
        assert_eq!(read_git_pending(&root).await, None);
        write(&root.join("a.txt"), "changed\n");
        assert_eq!(read_git_pending(&root).await, pending(1, 0, false, ""));
    }
}
