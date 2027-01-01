//! The rebase Snowkite does itself on a session's branch, with no agent: done whole, or the branch and its folder are put
//! back as they were.

use std::path::{Path, PathBuf};

use shared::types::Num;

use super::exec::{Ran, exec, git as git_command};
use super::{FOLDER_TIMEOUT, GitError, MAX_OUTPUT, NO_HOOKS, check_on_branch, commit_of, git, last_line, local, read_regular, uncommitted};
use crate::base::text;

#[derive(Debug, Clone, PartialEq)]
pub enum Rebased {
    Done {
        head: String,
    },
    /// these files are in conflict; nothing was kept of the rebase
    Conflict {
        files: Vec<String>,
    },
    /// files not committed are in the folder: nothing was started
    Dirty {
        count: Num,
    },
}

/// Runs git with what the user's settings could add to a rebase turned off: hooks, an editor, other branches moved along.
async fn plain(worktree_root: &Path, args: &[&str]) -> Ran {
    let off = [NO_HOOKS, "rebase.updateRefs=false", "rebase.autoStash=false", "rebase.autoSquash=false", "rerere.autoUpdate=false"];
    let all: Vec<&str> = off.iter().flat_map(|setting| ["-c", setting]).chain(args.iter().copied()).collect();
    let mut command = git_command(worktree_root, &all);
    command.envs([("GIT_EDITOR", ":"), ("GIT_SEQUENCE_EDITOR", ":")]);
    exec(command, None, FOLDER_TIMEOUT, MAX_OUTPUT).await
}

/// Why git stopped: its first error, which a rebase follows with what comes of it, else its last words.
fn said(ran: &Ran) -> GitError {
    // the progress of a rebase goes back to the start of its line
    let mut lines = ran.stderr.split(['\n', '\r']).map(text::trim);
    let error = lines.find(|line| line.starts_with("error: ") || line.starts_with("fatal: "));
    let words = error.into_iter().chain([last_line(&ran.stderr), last_line(&ran.stdout)]).find(|line| !line.is_empty());
    GitError(words.unwrap_or("git rebase failed").to_owned())
}

/// Brings `branch`, checked out in `worktree_root`, on top of the commit `onto`. After anything but `Done`, the branch and
/// its folder are as before (`put_back` tells when git could not).
pub async fn rebase_branch(worktree_root: &Path, branch: &str, onto: &str) -> Result<Rebased, GitError> {
    let dirty = uncommitted(worktree_root).await?;
    if !dirty.is_empty() {
        return Ok(Rebased::Dirty { count: Num(dirty.len() as f64) });
    }
    check_on_branch(worktree_root, branch).await?;
    // noted while it runs: a server killed alone leaves it under way, told apart from a rebase someone else started
    let note = marker(worktree_root).await?;
    std::fs::write(&note, commit_of(worktree_root, &["HEAD"]).await?)?;
    let ran = plain(worktree_root, &["rebase", onto]).await;
    if ran.code == 0 {
        std::fs::remove_file(&note)?;
        return Ok(Rebased::Done { head: commit_of(worktree_root, &["HEAD"]).await? });
    }
    // read before the rebase is put back, which takes them away
    let conflicts = git(worktree_root, &["diff", "--name-only", "--diff-filter=U", "-z"]).await;
    put_back(worktree_root, branch).await?;
    std::fs::remove_file(&note)?;
    let files: Vec<String> = conflicts?.split('\0').filter(|file| !file.is_empty()).map(str::to_owned).collect();
    if files.is_empty() { Err(said(&ran)) } else { Ok(Rebased::Conflict { files }) }
}

/// Where a worktree's own git folder keeps the commit a rebase of Snowkite's started from.
async fn marker(worktree_root: &Path) -> Result<PathBuf, GitError> {
    let at = git(worktree_root, &["rev-parse", "--git-path", "snowkite-rebase"]).await?;
    Ok(worktree_root.join(text::trim(&at)))
}

/// Puts back a rebase `rebase_branch` started and a killed server left under way; any other is left alone.
pub async fn put_back_left(worktree_root: &Path, branch: &str) -> Result<(), GitError> {
    let note = marker(worktree_root).await?;
    let Some(before) = read_regular(&note) else { return Ok(()) };
    for state in ["rebase-merge/orig-head", "rebase-apply/orig-head"] {
        let at = git(worktree_root, &["rev-parse", "--git-path", state]).await?;
        if read_regular(&worktree_root.join(text::trim(&at))).is_some_and(|head| text::trim(&head) == text::trim(&before)) {
            put_back(worktree_root, branch).await?;
            std::fs::remove_file(&note)?;
            break;
        }
    }
    Ok(())
}

/// Undoes a rebase of `branch` left under way in its folder (Snowkite stopped in the middle of it), with what it had
/// changed there; one of another branch is left alone.
pub async fn put_back(worktree_root: &Path, branch: &str) -> Result<(), GitError> {
    for state in ["rebase-merge/head-name", "rebase-apply/head-name"] {
        let at = git(worktree_root, &["rev-parse", "--git-path", state]).await?;
        let name = read_regular(&worktree_root.join(text::trim(&at)));
        if name.is_some_and(|name| text::trim(&name) == local(branch)) {
            let ran = plain(worktree_root, &["rebase", "--abort"]).await;
            return if ran.code == 0 { Ok(()) } else { Err(said(&ran)) };
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::testing::{Scratch, commit, read, repository, scratch, sh, try_sh, write};
    use super::*;

    const BRANCH: &str = "os/pay";

    /// A branch with one commit on app.ts, in a worktree, and its base.
    fn branch(scratch: &Scratch) -> (PathBuf, PathBuf) {
        let root = repository(scratch);
        // the rebase is Snowkite's own git, which has no identity given on its command line
        sh(&root, &["config", "user.name", "Test"]);
        sh(&root, &["config", "user.email", "test@example.com"]);
        let folder = scratch.path.join("pay");
        sh(&root, &["worktree", "add", "-q", "-b", BRANCH, "../pay"]);
        commit(&folder, "app.ts", "export const a = 2;\n");
        (root, folder)
    }

    fn head(cwd: &Path, rev: &str) -> String {
        sh(cwd, &["rev-parse", rev]).trim().to_owned()
    }

    /// The branch is checked out at `before`, its folder clean, with no rebase under way.
    async fn assert_as_before(folder: &Path, before: &str) {
        check_on_branch(folder, BRANCH).await.unwrap();
        assert_eq!(head(folder, BRANCH), before);
        assert_eq!(sh(folder, &["status", "--porcelain"]), "");
    }

    #[tokio::test]
    async fn a_branch_goes_on_top_of_its_base() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&root, "other.ts", "1\n");
        // what the user's settings add to a rebase is left out: a hook that refuses, another branch moved along
        write(&root.join(".git/hooks/pre-rebase"), "#!/bin/sh\nexit 1\n");
        #[cfg(unix)]
        std::fs::set_permissions(root.join(".git/hooks/pre-rebase"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        sh(&root, &["config", "rebase.updateRefs", "true"]);
        sh(&folder, &["branch", "mine"]);
        let (base, mine) = (head(&root, "main"), head(&root, "mine"));
        let done = rebase_branch(&folder, BRANCH, &base).await.unwrap();
        assert_eq!(done, Rebased::Done { head: head(&folder, BRANCH) });
        assert_eq!(head(&folder, &format!("{BRANCH}~1")), base);
        assert_eq!((head(&root, "mine"), read(&folder.join("app.ts")).as_str()), (mine, "export const a = 2;\n"));
        assert_as_before(&folder, &head(&folder, "HEAD")).await;
    }

    #[tokio::test]
    async fn a_conflict_names_its_files_and_leaves_the_branch_as_it_was() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&folder, "mobile/é t.ts", "mine\n");
        commit(&root, "app.ts", "export const a = 3;\n");
        let before = head(&folder, BRANCH);
        let stopped = rebase_branch(&folder, BRANCH, &head(&root, "main")).await.unwrap();
        assert_eq!(stopped, Rebased::Conflict { files: vec!["app.ts".to_owned()] });
        assert_as_before(&folder, &before).await;
        // the conflict of a later commit, under a name git would quote
        sh(&folder, &["reset", "-q", "--hard", "HEAD~2"]);
        commit(&folder, "fine.ts", "1\n");
        commit(&folder, "mobile/é t.ts", "mine\n");
        commit(&root, "mobile/é t.ts", "theirs\n");
        let before = head(&folder, BRANCH);
        let stopped = rebase_branch(&folder, BRANCH, &head(&root, "main")).await.unwrap();
        assert!(matches!(&stopped, Rebased::Conflict { files } if files.len() == 1 && files[0].starts_with("mobile/")), "{stopped:?}");
        assert_as_before(&folder, &before).await;
    }

    #[tokio::test]
    async fn what_git_refuses_leaves_the_branch_as_it_was() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&root, "other.ts", "1\n");
        let (before, base) = (head(&folder, BRANCH), head(&root, "main"));
        assert!(rebase_branch(&folder, BRANCH, "0123456789abcdef0123456789abcdef01234567").await.is_err());
        assert_as_before(&folder, &before).await;
        // a signature that cannot be made stops it halfway
        sh(&root, &["config", "commit.gpgSign", "true"]);
        sh(&root, &["config", "gpg.program", "no-such-program-here"]);
        assert!(rebase_branch(&folder, BRANCH, &base).await.is_err());
        assert_as_before(&folder, &before).await;
    }

    #[tokio::test]
    async fn a_rebase_left_by_a_killed_server_is_told_apart_from_someone_elses() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&root, "app.ts", "export const a = 3;\n");
        let before = head(&folder, BRANCH);
        // someone's own rebase, stopped on its conflict: nothing of it is undone
        assert!(try_sh(&folder, &["rebase", "-q", "main"]).is_err());
        put_back_left(&folder, BRANCH).await.unwrap();
        assert!(check_on_branch(&folder, BRANCH).await.is_err(), "left under way");
        put_back(&folder, BRANCH).await.unwrap();
        // the same, noted as Snowkite's
        std::fs::write(marker(&folder).await.unwrap(), &before).unwrap();
        assert!(try_sh(&folder, &["rebase", "-q", "main"]).is_err());
        put_back_left(&folder, BRANCH).await.unwrap();
        assert_as_before(&folder, &before).await;
        // and the note is gone with it
        assert!(!marker(&folder).await.unwrap().exists());
    }

    #[tokio::test]
    async fn work_not_committed_or_another_branch_is_not_touched() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&root, "other.ts", "1\n");
        let (before, base) = (head(&folder, BRANCH), head(&root, "main"));
        write(&folder.join("new.ts"), "not committed\n");
        assert_eq!(rebase_branch(&folder, BRANCH, &base).await, Ok(Rebased::Dirty { count: Num(1.0) }));
        assert_eq!((head(&folder, BRANCH), read(&folder.join("new.ts")).as_str()), (before.clone(), "not committed\n"));
        sh(&folder, &["clean", "-q", "-f"]);
        sh(&folder, &["checkout", "-q", "-b", "elsewhere"]);
        assert!(rebase_branch(&folder, BRANCH, &base).await.is_err());
        assert_eq!((head(&root, BRANCH), head(&root, "elsewhere")), (before.clone(), before));
    }

    #[tokio::test]
    async fn a_rebase_left_cut_is_put_back_and_one_of_another_branch_is_not() {
        let scratch = scratch();
        let (root, folder) = branch(&scratch);
        commit(&root, "app.ts", "export const a = 3;\n");
        let before = head(&folder, BRANCH);
        for backend in ["--merge", "--apply"] {
            assert!(try_sh(&folder, &["rebase", "-q", backend, "main"]).is_err());
            put_back(&folder, "os/other").await.unwrap();
            assert!(check_on_branch(&folder, BRANCH).await.is_err(), "left under way");
            put_back(&folder, BRANCH).await.unwrap();
            assert_as_before(&folder, &before).await;
        }
        // git killed for good leaves its lock: nothing is taken from under a git that may still run, the words name it
        assert!(try_sh(&folder, &["rebase", "-q", "main"]).is_err());
        let lock = PathBuf::from(sh(&folder, &["rev-parse", "--path-format=absolute", "--git-path", "index.lock"]).trim());
        write(&lock, "");
        let refused = put_back(&folder, BRANCH).await.unwrap_err();
        assert!(refused.0.contains("index.lock"), "{}", refused.0);
        assert_eq!(head(&folder, BRANCH), before);
        std::fs::remove_file(&lock).unwrap();
        put_back(&folder, BRANCH).await.unwrap();
        assert_as_before(&folder, &before).await;
        // none under way: nothing to do
        put_back(&folder, BRANCH).await.unwrap();
        assert_as_before(&folder, &before).await;
    }
}
