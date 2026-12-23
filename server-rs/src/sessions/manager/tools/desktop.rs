//! What Claude Desktop keeps of its Code sessions (server/claude-desktop.ts), for a conversation of its that Atrium
//! reopens: the branch the session started from, to merge back into. Desktop writes one record per session in its own
//! data folder (claude-code-sessions/<account>/<org>/local_<id>.json: { cliSessionId, sourceBranch, branch, cwd, … },
//! checked with the Windows app in November 2026). That format is Desktop's own and undocumented: anything unexpected
//! gives nothing, and Atrium falls back to the main checkout's branch.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use serde_json::Value;

use crate::base::json;

/// Claude Desktop's data folder on this system.
pub(super) fn desktop_data_folder(home: &Path) -> PathBuf {
    #[cfg(windows)]
    return home.join("AppData/Roaming/Claude");
    #[cfg(target_os = "macos")]
    return home.join("Library/Application Support/Claude");
    #[cfg(not(any(windows, target_os = "macos")))]
    return home.join(".config/Claude");
}

fn below(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
}

/// The records' files, two folders down (account, organisation).
fn record_files(home: &Path) -> Vec<PathBuf> {
    let root = desktop_data_folder(home).join("claude-code-sessions");
    below(&root)
        .iter()
        .flat_map(|account| below(account))
        .flat_map(|org| fs::read_dir(org).into_iter().flatten().flatten())
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with("local_") && name.ends_with(".json")
        })
        .map(|entry| entry.path())
        .collect()
}

fn text_of(record: &Value, key: &str) -> String {
    record[key].as_str().unwrap_or_default().to_owned()
}

/// The branch the Claude Desktop session of a conversation started from, or "" when none says so.
pub(super) fn source_branch(conversation: &str, home: &Path) -> String {
    for file in record_files(home) {
        let Ok(text) = fs::read_to_string(file) else { continue };
        // most records are someone else's: no need to parse them
        if !text.contains(conversation) {
            continue;
        }
        if let Some(record) = json::parse(&text)
            && record["cliSessionId"].as_str() == Some(conversation)
        {
            return text_of(&record, "sourceBranch");
        }
    }
    String::new()
}

/// What each record said last time it was read, by file: read again only when the file changed (Desktop keeps hundreds).
static ARCHIVED: LazyLock<Mutex<HashMap<PathBuf, (SystemTime, String)>>> = LazyLock::new(Mutex::default);

/// The conversations whose Claude Desktop session is archived (records with isArchived: true), by conversation id.
pub(super) fn archived(home: &Path) -> HashSet<String> {
    let mut known = ARCHIVED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut found = HashSet::new();
    for file in record_files(home) {
        let Ok(changed) = fs::metadata(&file).and_then(|metadata| metadata.modified()) else { continue };
        if known.get(&file).is_none_or(|(read, _)| *read != changed) {
            let Some(record) = fs::read_to_string(&file).ok().and_then(|text| json::parse(&text)) else { continue };
            let conversation = if record["isArchived"] == Value::Bool(true) { text_of(&record, "cliSessionId") } else { String::new() };
            known.insert(file.clone(), (changed, conversation));
        }
        if let Some((_, conversation)) = known.get(&file)
            && !conversation.is_empty()
        {
            found.insert(conversation.clone());
        }
    }
    found
}
