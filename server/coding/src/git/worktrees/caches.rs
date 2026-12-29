//! The folders a tool makes again on its own (installed packages, build output), which take most of the room of a
//! worktree nobody works in any more: found, weighed and removed. Any doubt keeps them.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use super::exec::exec;
use super::{apart, gitdir_of, read_regular, run, uncommitted};
use crate::base::config::resolve;

/// What a tool leaves in `CACHEDIR.TAG` (<https://bford.info/cachedir/>): Cargo's `target` holds one.
const CACHE_TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
const PACKAGES: &str = "node_modules";
/// How far below an agent's own folder a cache is looked for, and below the user's folders a link to one.
const DEPTH: usize = 5;
/// Past this many folders, whether a cache is linked from elsewhere cannot be told.
const MAX_FOLDERS: usize = 100_000;

/// The room a cache takes, and when something in it was last written (epoch ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weight {
    pub bytes: u64,
    pub written: f64,
}

fn ms(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

fn written_at(file: &Path) -> f64 {
    fs::symlink_metadata(file).and_then(|found| found.modified()).map_or(0.0, ms)
}

pub(super) fn is_tagged(folder: &Path) -> bool {
    let tag = folder.join("CACHEDIR.TAG");
    let mut start = [0; CACHE_TAG.len()];
    let regular = fs::symlink_metadata(&tag).is_ok_and(|found| found.is_file());
    regular && fs::File::open(&tag).and_then(|mut file| file.read_exact(&mut start)).is_ok() && start == CACHE_TAG
}

pub fn is_packages(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == PACKAGES)
}

/// Installed packages beside the file that lists them, or a folder its own tool says is a cache. A link is neither.
fn is_cache(folder: &Path) -> bool {
    let packages = is_packages(folder) && folder.with_file_name("package.json").is_file();
    fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir()) && (packages || is_tagged(folder))
}

/// The caches of a checkout: git ignores each of them, and tracks nothing in it.
pub async fn caches_of(root: &Path) -> Vec<PathBuf> {
    let listed = run(root, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"], None).await;
    if listed.code != 0 {
        return Vec::new();
    }
    listed.stdout.split('\0').filter_map(|entry| entry.strip_suffix('/')).map(|entry| root.join(entry)).filter(|folder| is_cache(folder)).collect()
}

/// The caches under a folder no repository holds (an agent's own): in a repository made there, only what it ignores.
pub async fn caches_under(top: &Path) -> Vec<PathBuf> {
    let start = top.to_owned();
    let found = apart(move || {
        let mut found = Vec::new();
        walk(vec![start], |folder| {
            let cache = is_cache(folder);
            if cache {
                found.push(folder.to_owned());
            }
            !cache
        });
        found
    })
    .await;
    let mut kept = Vec::new();
    for cache in found {
        let Some(parent) = cache.parent() else { continue };
        let in_repository = parent.ancestors().take_while(|folder| folder.starts_with(top)).any(|folder| folder.join(".git").exists());
        if !in_repository || is_left_out(parent, &cache).await {
            kept.push(cache);
        }
    }
    kept
}

/// Git ignores this folder, and tracks nothing in it.
async fn is_left_out(parent: &Path, folder: &Path) -> bool {
    let ignored = run(parent, &[OsStr::new("check-ignore"), "-q".as_ref(), folder.as_ref()], None).await;
    let tracked = run(parent, &[OsStr::new("ls-files"), "-z".as_ref(), "--".as_ref(), folder.as_ref()], None).await;
    ignored.code == 0 && tracked.code == 0 && tracked.stdout.is_empty()
}

/// Goes through the folders of `tops`, a few levels down, without following a link; `enter`: whether to go into one.
/// False when there were too many to see them all.
fn walk(tops: Vec<PathBuf>, mut enter: impl FnMut(&Path) -> bool) -> bool {
    let mut waiting: VecDeque<(PathBuf, usize)> = tops.into_iter().map(|top| (top, 0)).collect();
    let mut seen = 0;
    while let Some((folder, depth)) = waiting.pop_front() {
        seen += 1;
        if seen > MAX_FOLDERS {
            return false;
        }
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) && entry.file_name() != ".git" && enter(&path) && depth < DEPTH {
                waiting.push_back((path, depth + 1));
            }
        }
    }
    true
}

/// Where the links to a folder found under `tops` lead: a cache one of them names serves elsewhere. None when there
/// was too much to see it all.
pub async fn linked_folders(tops: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
    apart(move || {
        let mut links = Vec::new();
        let look = |folder: &Path, links: &mut Vec<PathBuf>| {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_symlink())) {
                links.extend(fs::canonicalize(entry.path()).ok().filter(|target| target.is_dir()));
            }
        };
        tops.iter().for_each(|top| look(top, &mut links));
        let whole = walk(tops, |folder| {
            let inside = folder.file_name().is_some_and(|name| name != PACKAGES && name != "Library") && !is_tagged(folder);
            if inside {
                look(folder, &mut links);
            }
            inside
        });
        whole.then_some(links)
    })
    .await
}

/// None when it holds a repository, or something that cannot be read. A file with several names counts for nothing:
/// a package store shares it.
pub async fn weight(folder: &Path) -> Option<Weight> {
    let folder = folder.to_owned();
    apart(move || {
        let mut all = Weight { bytes: 0, written: written_at(&folder) };
        let mut waiting = vec![folder];
        while let Some(folder) = waiting.pop() {
            for entry in fs::read_dir(folder).ok()? {
                let entry = entry.ok()?;
                if entry.file_name() == ".git" {
                    return None;
                }
                let found = entry.metadata().ok()?;
                all.written = all.written.max(ms(found.modified().ok()?));
                if found.is_dir() {
                    waiting.push(entry.path());
                } else {
                    all.bytes += room(&found);
                }
            }
        }
        Some(all)
    })
    .await
}

#[cfg(unix)]
fn room(file: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if file.nlink() > 1 { 0 } else { file.blocks() * 512 }
}

#[cfg(not(unix))]
fn room(file: &fs::Metadata) -> u64 {
    file.len()
}

/// When a worktree was last worked in, in epoch ms: its commits, what is staged, its files not committed. None when that
/// cannot be told.
pub async fn worktree_used_at(root: &Path) -> Option<f64> {
    let dot_git = root.join(".git");
    let own = resolve(&root.join(gitdir_of(&read_regular(&dot_git)?)?).to_string_lossy());
    let changed = uncommitted(root).await.ok()?;
    let of_git = [dot_git, own.join("HEAD"), own.join("index"), own.join("logs").join("HEAD")];
    let files = of_git.into_iter().chain(changed.iter().map(|file| root.join(file)));
    Some(files.map(|file| written_at(&file)).fold(0.0, f64::max))
}

/// The folders and files the user's programs have open, their working folders among them; None when that cannot be told.
#[cfg(target_os = "macos")]
pub async fn open_paths() -> Option<Vec<PathBuf>> {
    let mut command = tokio::process::Command::new("/usr/sbin/lsof");
    // SAFETY: getuid takes nothing and cannot fail
    let user = unsafe { libc::getuid() };
    command.args(["-nP", "-w", "-u", &user.to_string(), "-Fn"]);
    // its code is 1 as soon as one program could not be read: what it wrote tells
    let ran = exec(command, None, super::GIT_TIMEOUT, super::MAX_OUTPUT).await;
    let paths: Vec<PathBuf> = ran.stdout.lines().filter_map(|line| line.strip_prefix('n')).filter(|name| name.starts_with('/')).map(PathBuf::from).collect();
    (!paths.is_empty()).then_some(paths)
}

#[cfg(target_os = "linux")]
pub async fn open_paths() -> Option<Vec<PathBuf>> {
    apart(|| {
        let mut paths = Vec::new();
        for process in fs::read_dir("/proc").ok()?.flatten() {
            let process = process.path();
            paths.extend(["cwd", "exe"].iter().filter_map(|link| fs::read_link(process.join(link)).ok()));
            paths.extend(fs::read_dir(process.join("fd")).into_iter().flatten().flatten().filter_map(|file| fs::read_link(file.path()).ok()));
        }
        (!paths.is_empty()).then_some(paths)
    })
    .await
}

/// Windows does not say it, but refuses to move a folder with a file open in it: see `remove_cache`.
#[cfg(windows)]
pub async fn open_paths() -> Option<Vec<PathBuf>> {
    Some(Vec::new())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub async fn open_paths() -> Option<Vec<PathBuf>> {
    None
}

/// Removes a cache, looked at once more: a link it holds goes, never what the link leads to.
pub async fn remove_cache(folder: &Path) -> io::Result<()> {
    let folder = folder.to_owned();
    apart(move || {
        if !is_cache(&folder) {
            return Err(io::Error::other("no longer a cache"));
        }
        if cfg!(windows) {
            let aside = folder.with_extension("snowkite-old");
            fs::rename(&folder, &aside)?;
            fs::rename(&aside, &folder)?;
        }
        fs::remove_dir_all(&folder)
    })
    .await
}
