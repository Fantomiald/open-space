//! Folders for a new session, the ones worked in most recently first (server/recent-folders.ts): Claude Code keeps a
//! folder's conversations in ~/.claude/projects/<key>/<id>.jsonl (see sessions/store/conversations.rs).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use crate::sessions::store::conversations::project_key;

/// Claude Code cuts a longer key to this many characters and appends "-<hash>" (a hash we do not reproduce).
const KEY_MAX: usize = 200;
/// How long a key folder's newest time is reused, so reopening the launcher costs nothing.
const CACHE_MS: i64 = 30_000;
type Read = (i64, Option<f64>);
/// Each key folder: when it was read, and the time found.
static CACHE: LazyLock<Mutex<HashMap<PathBuf, Read>>> = LazyLock::new(Mutex::default);

/// The directories ordered by when they were last used, most recent first; those never used follow in their own order.
/// `last_used`: a time in ms, or None for a folder with no conversation.
pub fn most_recent_first(directories: &[String], last_used: impl Fn(&str) -> Option<f64>) -> Vec<String> {
    let mut timed: Vec<(Option<f64>, &String)> = directories.iter().map(|directory| (last_used(directory), directory)).collect();
    // a stable sort: None, the smallest, goes last
    timed.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    timed.into_iter().map(|(_, directory)| directory.clone()).collect()
}

/// `mtimeMs` of node.
fn modified(file: &Path) -> Option<f64> {
    let since = fs::metadata(file).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(since.as_secs() as f64 * 1e3 + f64::from(since.subsec_nanos()) / 1e6)
}

/// The newest conversation file's time of a key folder, not the folder's own: on NTFS, modifying a file does not touch its
/// folder. Cached for CACHE_MS.
fn newest_in(key: &Path, now: i64) -> Option<f64> {
    let cache = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(&(at, time)) = cache().get(key)
        && now - at < CACHE_MS
    {
        return time;
    }
    // a key folder that vanished: never used
    let time = fs::read_dir(key)
        .ok()
        .and_then(|entries| entries.flatten().filter(|entry| entry.file_name().to_string_lossy().ends_with(".jsonl")).filter_map(|entry| modified(&entry.path())).reduce(f64::max));
    cache().insert(key.to_owned(), (now, time));
    time
}

fn read_times(directories: &[String], home: &Path, now: i64, windows: bool) -> HashMap<String, f64> {
    let projects = home.join(".claude").join("projects");
    let fold = |name: &str| if windows { name.to_lowercase() } else { name.to_owned() };
    let Ok(entries) = fs::read_dir(&projects) else { return HashMap::new() };
    let keys: Vec<String> = entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    directories
        .iter()
        .filter_map(|directory| {
            let key = fold(&project_key(directory));
            // a key is ASCII: project_key leaves nothing else
            let prefix = format!("{}-", &key[..key.len().min(KEY_MAX)]);
            let newest = keys
                .iter()
                .filter(|name| if key.len() > KEY_MAX { fold(name).starts_with(&prefix) } else { fold(name) == key })
                .filter_map(|name| newest_in(&projects.join(name), now))
                .reduce(f64::max)?;
            Some((directory.clone(), newest))
        })
        .collect()
}

/// When the newest conversation of each directory was written; a directory with none is absent from the map.
/// ~/.claude/projects is listed once, and only the key folders that exist are read. On Windows (`windows`), keys are
/// compared without case: a root typed "d:\projets" gives "d--projets-app" where Claude Code wrote "D--Projets-app".
/// `now` is in ms. Off the server's thread: a home may hold thousands of conversations.
pub async fn last_conversation_times(directories: &[String], home: &Path, now: i64, windows: bool) -> HashMap<String, f64> {
    let (directories, home) = (directories.to_vec(), home.to_owned());
    tokio::task::spawn_blocking(move || read_times(&directories, &home, now, windows)).await.expect("reading conversation times does not panic")
}
