use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::recent_folders::*;
use crate::files::guard::paths::tests::temporary;
use crate::sessions::store::conversations::{project_folder, project_key};

fn conversation(key: &Path, name: &str, seconds: u64) {
    fs::create_dir_all(key).unwrap();
    File::create(key.join(name)).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)).unwrap();
}

async fn times(directories: &[&str], home: &Path, now: i64, windows: bool) -> Vec<Option<f64>> {
    let asked: Vec<String> = directories.iter().map(|directory| (*directory).to_owned()).collect();
    let found = last_conversation_times(&asked, home, now, windows).await;
    assert!(found.keys().all(|directory| asked.contains(directory)), "{found:?}");
    asked.iter().map(|directory| found.get(directory).copied()).collect()
}

fn home() -> (tempfile::TempDir, PathBuf) {
    temporary()
}

/// puts the latest used first and keeps the folders never used in their order after them
#[test]
fn puts_the_latest_used_first() {
    let directories = ["a", "b", "c", "d", "e"].map(str::to_owned);
    let used = |directory: &str| match directory {
        "b" => Some(10.0),
        "d" => Some(30.0),
        _ => None,
    };
    assert_eq!(most_recent_first(&directories, used), ["d", "b", "a", "c", "e"]);
}

/// is the newest conversation file of each folder, and leaves out the folders with none
#[tokio::test]
async fn takes_the_newest_conversation() {
    let (_folder, home) = home();
    let key = project_folder("/work/app", &home);
    conversation(&key, "old.jsonl", 100);
    conversation(&key, "new.jsonl", 300);
    conversation(&key, "notes.txt", 900);
    assert_eq!(times(&["/work/app", "/work/never"], &home, 1_000, false).await, [Some(300_000.0), None]);
}

/// finds the conversations of a path whose key Claude Code truncated and suffixed with a hash
#[tokio::test]
async fn finds_a_truncated_key() {
    let (_folder, home) = home();
    let long = format!("/work/{}", "a".repeat(250));
    conversation(&home.join(".claude/projects").join(format!("{}-x1y2z3", &project_key(&long)[..200])), "a.jsonl", 500);
    assert_eq!(times(&[&long], &home, 1_000, false).await, [Some(500_000.0)]);
}

/// matches the key without case on Windows, where a root may be typed in lower case
#[tokio::test]
async fn matches_without_case_on_windows() {
    let (_folder, home) = home();
    conversation(&project_folder("D:\\Projets\\App", &home), "a.jsonl", 400);
    assert_eq!(times(&["d:\\projets\\app"], &home, 1_000, true).await, [Some(400_000.0)]);
    assert_eq!(times(&["d:\\projets\\app"], &home, 1_000, false).await, [None]);
}

/// reuses a folder time for 30 seconds, then reads the disk again
#[tokio::test]
async fn reuses_a_time_for_thirty_seconds() {
    let (_folder, home) = home();
    let key = project_folder("/work/cached", &home);
    conversation(&key, "a.jsonl", 100);
    assert_eq!(times(&["/work/cached"], &home, 1_000_000, false).await, [Some(100_000.0)]);
    conversation(&key, "b.jsonl", 200);
    assert_eq!(times(&["/work/cached"], &home, 1_010_000, false).await, [Some(100_000.0)]);
    assert_eq!(times(&["/work/cached"], &home, 1_031_000, false).await, [Some(200_000.0)]);
}
