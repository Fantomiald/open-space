use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::tags::ConversationTags;

fn folder() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("conversation-tags.json");
    (folder, file)
}

fn read(file: &Path) -> ConversationTags {
    let mut read = ConversationTags::new(file.to_owned());
    read.load();
    read
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// keeps the title of its session with its tags, read back after a restart
#[test]
fn keeps_the_title_with_the_tags() {
    let (_folder, file) = folder();
    let mut kept = ConversationTags::new(file.clone());
    kept.set("a", &words(&["lilies"]), Some("Landing page de Noël")).unwrap();
    kept.set("b", &[], Some("Bug de connexion Google")).unwrap();
    let read = read(&file);
    assert_eq!(read.get("a"), Some(&words(&["lilies"])));
    assert_eq!(read.title("a"), Some("Landing page de Noël"));
    assert_eq!(read.get("b"), None);
    assert_eq!(read.title("b"), Some("Bug de connexion Google"));
}

/// reads a file written before titles were kept
#[test]
fn reads_a_file_written_before_titles() {
    let (_folder, file) = folder();
    fs::write(&file, json!({ "conversations": { "a": { "tags": ["ok"] } } }).to_string()).unwrap();
    let read = read(&file);
    assert_eq!(read.get("a"), Some(&words(&["ok"])));
    assert_eq!(read.title("a"), None);
}

/// forgets a conversation left with neither tags nor title
#[test]
fn forgets_a_conversation_left_with_nothing() {
    let (_folder, file) = folder();
    let mut kept = ConversationTags::new(file.clone());
    kept.set("a", &words(&["ok"]), Some("Titre")).unwrap();
    kept.set("a", &[], None).unwrap();
    let read = read(&file);
    assert_eq!(read.get("a"), None);
    assert_eq!(read.title("a"), None);
}

/// renames a tag in every conversation that has it, kept after a restart
#[test]
fn renames_a_tag_everywhere() {
    let (_folder, file) = folder();
    let mut kept = ConversationTags::new(file.clone());
    kept.set("a", &words(&["Pro", "PDF"]), Some("Titre")).unwrap();
    kept.set("b", &words(&["work", "Pro"]), None).unwrap();
    kept.set("c", &words(&["Perso"]), None).unwrap();
    kept.rename_tag("pro", "Work").unwrap();
    let read = read(&file);
    assert_eq!(read.get("a"), Some(&words(&["Work", "PDF"])));
    assert_eq!(read.get("b"), Some(&words(&["work"])));
    assert_eq!(read.get("c"), Some(&words(&["Perso"])));
    assert_eq!(read.title("a"), Some("Titre"));
}

#[test]
fn writes_the_file_as_the_old_server_does() {
    let (folder, file) = folder();
    // the made-up data folder of the contract tests: unknown fields go at the next write; a title is trimmed and cut at 120
    let long = format!(" {} ", "é".repeat(130));
    let older = json!({ "conversations": { "a": { "tags": ["billing", "old"], "title": "The export of last month", "extra": 1 }, "b": { "tag": "legacy", "title": long }, "c": {}, "d": 3 }, "extra": true });
    fs::write(&file, older.to_string()).unwrap();
    let mut kept = read(&file);
    let mut ids: Vec<String> = kept.all().into_keys().collect();
    ids.sort();
    assert_eq!(ids, ["a", "b"]);
    kept.set("e", &[], Some("")).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&file).unwrap()).unwrap(), older, "nothing to keep: nothing written");
    kept.set("e", &words(&["new"]), None).unwrap();
    let written: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        written,
        json!({ "conversations": {
        "a": { "tags": ["billing", "old"], "title": "The export of last month" },
        "b": { "tags": ["legacy"], "title": "é".repeat(120) },
        "e": { "tags": ["new"] },
    } })
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1, "no temporary file left");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn starts_empty_without_a_file_it_can_read() {
    let (_folder, file) = folder();
    assert!(read(&file).all().is_empty());
    fs::write(&file, "{ broken").unwrap();
    assert!(read(&file).all().is_empty());
}
