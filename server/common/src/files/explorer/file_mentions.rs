//! The files and folders of a session's folder that "@" offers in the message field (ranked by
//! shared/lists/file_mentions.rs). In a git repository, git's own list: what is tracked and what is new, without what
//! .gitignore leaves out, the folders taken from the files' paths. Elsewhere, a walk of the folder, bounded in entries and
//! in time. Never above the folder (git lists from where it runs, the walk follows no link), and an answer only holds paths
//! that are there, inside it on real paths (guard/paths.rs): git still lists a file deleted but not committed.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use shared::lists::file_mentions::{MAX_PATH_MATCHES, rank_paths};
use shared::types::PathEntry;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::OnceCell;
use tokio::time::Instant;

use super::files::Closed;
use super::text_search::{TextFound, search_text};
use crate::files::guard::paths::resolve_inside;

/// Never offered, even when .gitignore forgets them: version control, dependencies, caches.
const SKIPPED: [&str; 8] = [".git", ".hg", ".svn", "node_modules", "bower_components", "__pycache__", ".venv", ".DS_Store"];
/// The walk only: git's list is never cut, since it gives untracked files first and tracked ones alphabetically.
const MAX_WALKED: usize = 50_000;
const WALK_TIME: Duration = Duration::from_secs(1);
const GIT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT: usize = 32 * 1024 * 1024;

/// The files git knows in `root` and under it (`dir/` for an untracked repository inside), or None outside git.
pub(super) async fn git_files(mut command: Command, root: &Path, limit: Duration) -> Option<Vec<String>> {
    // core.fsmonitor names a program git would run: a folder's own .git/config must not start one here
    command
        .args(["-c", "core.quotepath=off", "-c", "core.fsmonitor=false", "ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .current_dir(root)
        .envs([("GIT_OPTIONAL_LOCKS", "0"), ("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = command.spawn().ok()?;
    let mut pipe = child.stdout.take()?.take(MAX_OUTPUT as u64 + 1);
    let mut output = Vec::new();
    let done = tokio::time::timeout(limit, async {
        pipe.read_to_end(&mut output).await?;
        Ok::<_, std::io::Error>(output.len() <= MAX_OUTPUT && child.wait().await?.success())
    })
    .await;
    let whole = matches!(done, Ok(Ok(true)));
    output.truncate(MAX_OUTPUT);
    let mut files: Vec<&[u8]> = output.split(|byte| *byte == 0).collect();
    // cut off by the timeout or the buffer, git's list is still better than a walk that ignores .gitignore
    if !whole {
        files.pop();
        if files.is_empty() {
            return None;
        }
    }
    Some(files.into_iter().filter(|file| !file.is_empty()).map(|file| String::from_utf8_lossy(file).into_owned()).collect())
}

/// The files git listed and the folders their paths go through.
fn from_files(files: &[String]) -> Vec<PathEntry> {
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    let mut entries = Vec::new();
    for file in files {
        let names: Vec<&str> = file.strip_suffix('/').unwrap_or(file).split('/').collect();
        if names.iter().any(|name| SKIPPED.contains(name)) {
            continue;
        }
        let depth = if file.ends_with('/') { names.len() } else { names.len() - 1 };
        for count in 1..=depth {
            let folder = names[..count].join("/");
            if seen.insert(folder.clone()) {
                folders.push(PathEntry { path: folder, folder: true });
            }
        }
        if !file.ends_with('/') && seen.insert(file.clone()) {
            entries.push(PathEntry { path: file.clone(), folder: false });
        }
    }
    folders.append(&mut entries);
    folders
}

/// The folder walked breadth first (the nearest paths first when it stops), links listed but not followed.
fn walk(root: &Path) -> Vec<PathEntry> {
    let until = std::time::Instant::now() + WALK_TIME;
    let mut entries = Vec::new();
    let mut folders = VecDeque::from([String::new()]);
    while entries.len() < MAX_WALKED && std::time::Instant::now() < until {
        let Some(folder) = folders.pop_front() else { break };
        let mut found: Vec<_> = fs::read_dir(root.join(&folder)).map(|found| found.flatten().collect()).unwrap_or_default();
        found.sort_by_key(fs::DirEntry::file_name);
        for entry in found {
            let name = entry.file_name().to_string_lossy().into_owned();
            if SKIPPED.contains(&name.as_str()) {
                continue;
            }
            let path = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder {
                folders.push_back(path.clone());
            }
            entries.push(PathEntry { path, folder: is_folder });
        }
    }
    entries
}

/// Every file and folder "@" can offer in `root` (a real path): git's list, else a walk (also for a folder git ignores).
pub async fn list_paths(root: &Path) -> Vec<PathEntry> {
    let files = git_files(Command::new("git"), root, GIT_TIMEOUT).await.filter(|files| !files.is_empty());
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || files.map_or_else(|| walk(&root), |files| from_files(&files))).await.expect("listing a folder does not panic")
}

/// A folder's list, being read or read, and when it was last asked for.
struct List {
    at: Instant,
    entries: Rc<OnceCell<Vec<PathEntry>>>,
}

/// Answers the field's queries for a folder: its list is read once for the keystrokes that follow (`ttl` after the last
/// one), then the best paths for the query that are there and inside it, not closed (files.rs), MAX_PATH_MATCHES at most.
pub struct PathFinder {
    ttl: Duration,
    lists: RefCell<HashMap<PathBuf, List>>,
}

impl PathFinder {
    pub fn new(ttl: Duration) -> Self {
        Self { ttl, lists: RefCell::default() }
    }

    fn list_of(&self, root: &Path) -> Rc<OnceCell<Vec<PathEntry>>> {
        let now = Instant::now();
        let mut lists = self.lists.borrow_mut();
        lists.retain(|_, list| now - list.at < self.ttl);
        let list = lists.entry(root.to_owned()).or_insert_with(|| List { at: now, entries: Rc::default() });
        list.at = now;
        list.entries.clone()
    }

    pub async fn find(&self, root: &Path, query: &str, closed: &Closed) -> Vec<PathEntry> {
        let list = self.list_of(root);
        let entries = list.get_or_init(|| list_paths(root)).await;
        best(root, entries, query, closed)
    }

    /// The best files for the query, without the folders.
    pub async fn find_files(&self, root: &Path, query: &str, closed: &Closed) -> Vec<PathEntry> {
        let list = self.list_of(root);
        let entries = list.get_or_init(|| list_paths(root)).await;
        let files: Vec<PathEntry> = entries.iter().filter(|entry| !entry.folder).cloned().collect();
        best(root, &files, query, closed)
    }

    /// Where the files of the folder hold a text.
    pub async fn search(&self, root: &Path, query: &str, closed: &Closed) -> TextFound {
        let list = self.list_of(root);
        let entries = list.get_or_init(|| list_paths(root)).await;
        let files = entries.iter().filter(|entry| !entry.folder).map(|entry| entry.path.clone()).collect();
        search_text(root, files, query, closed).await
    }
}

fn best(root: &Path, entries: &[PathEntry], query: &str, closed: &Closed) -> Vec<PathEntry> {
    rank_paths(entries, query, MAX_PATH_MATCHES * 2)
        .into_iter()
        .filter(|entry| resolve_inside(root, &entry.path).is_some_and(|real| !closed(&real)))
        .take(MAX_PATH_MATCHES)
        .cloned()
        .collect()
}
