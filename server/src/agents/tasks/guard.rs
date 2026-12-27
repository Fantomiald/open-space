//! A review must not change the folder it reads (guard.ts). Snowkite takes the folder's fingerprint before and after: when it
//! moved, the report says so first. The chef may have written meanwhile, so it is a signal to check, not a proof.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::git::worker_git;
use crate::base::text;

/// The paths `git status --porcelain=v1 -z` lists; a rename or copy also gives its source, which is skipped.
fn status_paths(status: &str) -> Vec<String> {
    let mut entries = status.split('\0');
    let mut paths = Vec::new();
    while let Some(entry) = entries.next() {
        if text::len(entry) < 4 {
            continue;
        }
        paths.push(text::slice(entry, 3, None));
        if entry.starts_with(['R', 'C']) {
            entries.next();
        }
    }
    paths
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn content_digest(file: &Path) -> std::io::Result<String> {
    let mut file = File::open(file)?;
    let (mut hash, mut chunk) = (Sha256::new(), [0; 64 * 1024]);
    loop {
        let count = file.read(&mut chunk)?;
        if count == 0 {
            return Ok(hex(hash));
        }
        hash.update(&chunk[..count]);
    }
}

/// What a path holds: a link's target (never what it points to), else the digest of a regular file.
fn file_digest(file: &Path) -> String {
    let digest = fs::symlink_metadata(file).and_then(|stats| {
        if stats.is_symlink() {
            return Ok(format!("link:{}", fs::read_link(file)?.to_string_lossy()));
        }
        if stats.is_file() { content_digest(file) } else { Ok("other".to_owned()) }
    });
    digest.unwrap_or_else(|_| "missing".to_owned())
}

/// The files that make git or an agent run a program: git's config, hooks and info, and each agent's settings folder.
const CONTROL_ROOTS: [&str; 7] = [".git/config", ".git/hooks", ".git/info", ".claude", ".codex", ".agents", ".gemini"];

/// Folders under a control root that hold work, not settings: the worktrees Snowkite keeps, installed packages.
const SKIPPED_FOLDERS: [&str; 2] = [".claude/worktrees", "node_modules"];

const CONTROL_FILES_MAX: usize = 2_000;

fn collect_control_files(cwd: &Path, relative: &str, found: &mut BTreeMap<String, String>) {
    let name = relative.rsplit('/').next().unwrap_or_default();
    if found.len() >= CONTROL_FILES_MAX || SKIPPED_FOLDERS.contains(&relative) || SKIPPED_FOLDERS.contains(&name) {
        return;
    }
    let absolute = cwd.join(relative);
    let Ok(stats) = fs::symlink_metadata(&absolute) else { return };
    if !stats.is_dir() {
        found.insert(relative.to_owned(), file_digest(&absolute));
        return;
    }
    let names: BTreeSet<String> =
        fs::read_dir(&absolute).map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    for name in names {
        collect_control_files(cwd, &format!("{relative}/{name}"), found);
    }
}

/// Each control file of the folder, by its relative path, with a digest of its content; at most `CONTROL_FILES_MAX`.
pub async fn control_files(cwd: &Path) -> BTreeMap<String, String> {
    let cwd: PathBuf = cwd.to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let mut found = BTreeMap::new();
        for root in CONTROL_ROOTS {
            collect_control_files(&cwd, root, &mut found);
        }
        found
    });
    read.await.unwrap_or_default()
}

/// The control files written, created or removed between two snapshots, sorted.
pub fn changed_control_files(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names.into_iter().filter(|&name| before.get(name) != after.get(name)).cloned().collect()
}

/// Whether a path a worker reported writing is a control file.
pub fn is_control_file(file: &str) -> bool {
    let file = file.replace('\\', "/");
    let relative = file.strip_prefix("./").unwrap_or(&file);
    CONTROL_ROOTS.iter().any(|root| relative.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

/// A hash of the folder's commit, its status and the content of every file that status lists; "" outside git.
pub async fn folder_fingerprint(cwd: &Path) -> String {
    let head = worker_git(cwd, &["rev-parse", "--verify", "-q", "HEAD"]).await.unwrap_or_default();
    let Ok(status) = worker_git(cwd, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]).await else { return String::new() };
    let cwd = cwd.to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let mut hash = Sha256::new();
        hash.update(&head);
        hash.update("\0");
        hash.update(&status);
        for name in status_paths(&status) {
            hash.update(format!("\0{name}\0{}", file_digest(&cwd.join(&name))));
        }
        hex(hash)
    });
    read.await.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::testing::{git, repo_with, scratch, write};
    use super::*;

    /// changes when a tracked file changes, not otherwise
    #[tokio::test]
    async fn changes_when_a_tracked_file_changes() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let before = folder_fingerprint(&repo.path).await;
        assert_eq!(folder_fingerprint(&repo.path).await, before);
        write(&repo.path.join("a.txt"), "two\n");
        let dirty = folder_fingerprint(&repo.path).await;
        assert_ne!(dirty, before);
        write(&repo.path.join("a.txt"), "three\n");
        assert_ne!(folder_fingerprint(&repo.path).await, dirty);
    }

    /// changes when an untracked file is written
    #[tokio::test]
    async fn changes_when_an_untracked_file_is_written() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        write(&repo.path.join("new.txt"), "fresh\n");
        let before = folder_fingerprint(&repo.path).await;
        write(&repo.path.join("new.txt"), "changed\n");
        assert_ne!(folder_fingerprint(&repo.path).await, before);
    }

    /// changes when a commit is made
    #[tokio::test]
    async fn changes_when_a_commit_is_made() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let before = folder_fingerprint(&repo.path).await;
        git(&repo.path, &["commit", "-q", "--allow-empty", "-m", "second"]);
        assert_ne!(folder_fingerprint(&repo.path).await, before);
    }

    /// is empty outside git
    #[tokio::test]
    async fn is_empty_outside_git() {
        assert_eq!(folder_fingerprint(&scratch().path).await, "");
    }

    /// names the git hooks, git config and agent settings written or removed between two snapshots
    #[tokio::test]
    async fn names_the_control_files_written_or_removed() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        write(&repo.path.join(".claude/old.json"), "{}");
        let before = control_files(&repo.path).await;
        write(&repo.path.join(".git/hooks/pre-commit"), "#!/bin/sh\n");
        let config = repo.path.join(".git/config");
        write(&config, &format!("{}[core]\n\tfsmonitor = ./run.sh\n", fs::read_to_string(&config).unwrap()));
        write(&repo.path.join(".claude/settings.json"), "{\"hooks\":{}}");
        fs::remove_file(repo.path.join(".claude/old.json")).unwrap();
        write(&repo.path.join(".codex/config.toml"), "");
        let changed = changed_control_files(&before, &control_files(&repo.path).await);
        assert_eq!(changed, [".claude/old.json", ".claude/settings.json", ".codex/config.toml", ".git/config", ".git/hooks/pre-commit"]);
    }

    /// ignores a commit, an ordinary file and the worktrees Snowkite keeps under .claude
    #[tokio::test]
    async fn ignores_work_and_worktrees() {
        let repo = repo_with(&[("a.txt", "one\n")]);
        let before = control_files(&repo.path).await;
        write(&repo.path.join("a.txt"), "two\n");
        git(&repo.path, &["commit", "-qam", "second"]);
        write(&repo.path.join(".claude/worktrees/w1/b.txt"), "x");
        assert!(changed_control_files(&before, &control_files(&repo.path).await).is_empty());
    }

    /// is empty for a folder that has none of them
    #[tokio::test]
    async fn is_empty_without_control_files() {
        assert!(control_files(&scratch().path).await.is_empty());
    }

    /// never follows a link out of the folder: its target is what is compared
    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_is_compared_by_its_target() {
        let (repo, outside) = (scratch(), scratch());
        write(&outside.path.join("secret"), "one");
        fs::create_dir(repo.path.join(".claude")).unwrap();
        std::os::unix::fs::symlink(outside.path.join("secret"), repo.path.join(".claude/settings.json")).unwrap();
        let before = control_files(&repo.path).await;
        write(&outside.path.join("secret"), "two");
        assert_eq!(control_files(&repo.path).await, before);
        assert!(before[".claude/settings.json"].starts_with("link:"));
    }

    #[test]
    fn knows_a_control_file_by_its_path() {
        for file in [".git/config", ".git/hooks/pre-commit", "./.claude/settings.json", ".codex\\config.toml", ".gemini"] {
            assert!(is_control_file(file), "{file}");
        }
        for file in ["calc.py", ".git/configuration", ".claude.md", "src/.claude/x"] {
            assert!(!is_control_file(file), "{file}");
        }
    }

    #[test]
    fn skips_the_source_of_a_rename() {
        assert_eq!(status_paths("R  new.txt\0old.txt\0 M é\0?? a\0"), ["new.txt", "é", "a"]);
    }
}
