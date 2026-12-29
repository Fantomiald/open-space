use std::fs;
use std::path::PathBuf;

use serde_json::json;
use shared::lists::journal::{MAX_NOTE, find_in_note, note_file_name, note_title};

use super::journal::*;
use crate::files::guard::paths::tests::{link, put, temporary};
use crate::settings::preferences::parse_preferences;

struct Board {
    _folder: tempfile::TempDir,
    base: PathBuf,
    folder: PathBuf,
}

fn board() -> Board {
    let (temporary, base) = temporary();
    let folder = base.join("Journal");
    for (file, text) in [("atlas.md", "# Atlas\n"), ("meadow.md", "# Meadow\n"), ("todo.txt", "not a note"), (".hidden.md", "hidden"), ("archive/old.md", "in a sub-folder")] {
        put(folder.join(file), text);
    }
    put(base.join("outside/secret.md"), "secret");
    link(base.join("outside/secret.md"), folder.join("link.md"));
    link(base.join("outside/nowhere.md"), folder.join("dangling.md"));
    Board { _folder: temporary, base, folder }
}

/// lists the Markdown files right inside the folder, not hidden ones, sub-folders nor links
#[test]
fn lists_the_notes_of_the_folder() {
    let board = board();
    let notes = list_notes(&board.folder);
    assert_eq!(notes.iter().map(|note| note.name.as_str()).collect::<Vec<_>>(), ["atlas.md", "meadow.md"]);
    let now = crate::base::now_ms() as f64;
    assert!(notes.iter().all(|note| note.mtime.0.fract() == 0.0 && (now - note.mtime.0).abs() < 60_000.0), "{notes:?}");
    assert_eq!(list_notes(&board.base.join("missing")), [], "no folder yet: no notes");
}

/// reads a note with its version, and nothing outside the folder
#[test]
fn reads_a_note_with_its_version() {
    let board = board();
    let note = read_note(&board.folder, "atlas.md").unwrap();
    assert_eq!((note.file.name.as_str(), note.text.as_str()), ("atlas.md", "# Atlas\n"));
    assert_eq!(note.version, version_of("# Atlas\n"));
    for name in ["../outside/secret.md", "archive/old.md", ".hidden.md", "link.md", "todo.txt", "missing.md"] {
        assert!(read_note(&board.folder, name).is_err(), "{name} refused");
    }
    assert_eq!(locate_note(&board.folder, "dangling.md"), None, "a link leading nowhere cannot be written through either");
}

#[test]
fn versions_a_text_as_the_old_server_does() {
    // createHash('sha256').update('# Atlas\né😀').digest('hex').slice(0, 16)
    assert_eq!(version_of("# Atlas\né😀"), "9227fcaf144118c3");
}

/// saves a note made from its current version, and refuses one made before a session wrote to it
#[test]
fn saves_a_note_made_from_its_current_version() {
    let board = board();
    let folder = &board.folder;
    let version = read_note(folder, "meadow.md").unwrap().version;
    let (saved, first) = write_note(folder, "meadow.md", "# Meadow\n- one\n", Some(&version)).unwrap();
    assert!(saved);
    assert_eq!(first.version, version_of("# Meadow\n- one\n"));
    // a session writes to it meanwhile: the page's next save, made from the version it had, is refused with the new text
    fs::write(folder.join("meadow.md"), "# Meadow\n- from Claude\n").unwrap();
    let (saved, late) = write_note(folder, "meadow.md", "# Meadow\n- one\n- two\n", Some(&first.version)).unwrap();
    assert!(!saved);
    assert_eq!(late.text, "# Meadow\n- from Claude\n");
    assert_eq!(fs::read_to_string(folder.join("meadow.md")).unwrap(), "# Meadow\n- from Claude\n", "not overwritten");
}

/// a note in another encoding is never written over
#[test]
fn a_note_not_in_utf8_is_not_written_over() {
    let board = board();
    let before = b"# Caf\xe9\n";
    fs::write(board.folder.join("meadow.md"), before).unwrap();
    let version = read_note(&board.folder, "meadow.md").unwrap().version;
    assert!(write_note(&board.folder, "meadow.md", "# Changed\n", Some(&version)).is_err());
    assert_eq!(fs::read(board.folder.join("meadow.md")).unwrap(), before);
}

/// creates a note and its folder, but never over an existing one
#[test]
fn creates_a_note_and_its_folder() {
    let board = board();
    let fresh = board.base.join("New Journal");
    assert!(write_note(&fresh, "home.md", "# Sova\n", None).unwrap().0);
    assert_eq!(fs::read_to_string(fresh.join("home.md")).unwrap(), "# Sova\n");
    let (saved, there) = write_note(&fresh, "home.md", "other", None).unwrap();
    assert!(!saved);
    assert_eq!(there.text, "# Sova\n");
    assert!(write_note(&board.folder, "link.md", "x", None).is_err(), "not through a link");
    assert_eq!(fs::read_to_string(board.base.join("outside/secret.md")).unwrap(), "secret");
}

#[test]
fn neither_writes_nor_reads_a_note_over_a_megabyte() {
    let board = board();
    assert_eq!(write_note(&board.folder, "big.md", &"a".repeat(MAX_NOTE + 1), None).unwrap_err(), crate::i18n::st().journal.too_big);
    assert!(!board.folder.join("big.md").exists());
    put(board.folder.join("big.md"), &"a".repeat(MAX_NOTE + 1));
    assert_eq!(read_note(&board.folder, "big.md").unwrap_err(), crate::i18n::st().journal.too_big);
    assert!(write_note(&board.folder, "big.md", "short", Some(&version_of("x"))).is_err(), "a note too big to read is not replaced");
}

/// names notes the way the server checks them
#[test]
fn names_notes_the_way_the_server_checks_them() {
    assert_eq!(note_file_name(" meadow ").as_deref(), Some("meadow.md"));
    assert_eq!(note_file_name("Daily Thai.md").as_deref(), Some("Daily Thai.md"));
    for title in ["", "../x", "a/b", ".hidden", "é"] {
        assert_eq!(note_file_name(title), None, "{title}");
    }
    assert_eq!(note_title("atlas.md"), "atlas");
}

/// keeps the journal folder of the settings absolute, "~" being the home
#[test]
fn keeps_the_journal_folder_absolute() {
    let home = if cfg!(windows) { "C:\\home\\someone" } else { "/home/someone" };
    let kept = |typed: &str| parse_preferences(&json!({ "journalFolder": typed }), home).journal_folder;
    assert_eq!(kept("~/Journal"), Some(crate::base::config::resolve(&format!("{home}/Journal")).to_string_lossy().into_owned()));
    assert_eq!(kept("/notes/"), Some(crate::base::config::resolve("/notes").to_string_lossy().into_owned()));
    assert_eq!(kept("Journal"), None);
    assert_eq!(kept("~other/Journal"), None);
}

/// keeps the starred notes that are note names, once each
#[test]
fn keeps_the_starred_notes() {
    let starred = |raw| parse_preferences(&json!({ "favoriteNotes": raw }), "/home/someone").favorite_notes;
    assert_eq!(starred(json!(["work.md", "work.md", "../secret.md", "notes.txt", 3, "home.md"])), Some(vec!["work.md".to_owned(), "home.md".to_owned()]));
    assert_eq!(starred(json!("work.md")), None);
}

/// renames a note, never over another one nor from outside the folder
#[test]
fn renames_a_note() {
    let board = board();
    let folder = &board.folder;
    put(folder.join("draft.md"), "brouillon");
    rename_note(folder, "draft.md", "final.md").unwrap();
    assert_eq!(fs::read_to_string(folder.join("final.md")).unwrap(), "brouillon");
    assert!(!folder.join("draft.md").exists());
    assert!(rename_note(folder, "final.md", "atlas.md").unwrap_err().contains("atlas.md"));
    assert_eq!(fs::read_to_string(folder.join("atlas.md")).unwrap(), "# Atlas\n", "the other note is untouched");
    assert!(rename_note(folder, "link.md", "mine.md").is_err());
    assert!(rename_note(folder, "gone.md", "mine.md").is_err());
    assert!(rename_note(folder, "final.md", "link.md").is_err());
    assert!(rename_note(folder, "final.md", "../out.md").is_err());
}

/// puts a deleted note in the Trash under a free name, or deletes it where there is none
#[tokio::test]
async fn puts_a_deleted_note_in_the_trash() {
    let board = board();
    let (folder, trash) = (&board.folder, board.base.join("Trash"));
    put(trash.join("old.md"), "already there");
    put(folder.join("old.md"), "to the trash");
    delete_note(folder, "old.md", Some(&trash)).await.unwrap();
    assert!(!folder.join("old.md").exists());
    assert_eq!(fs::read_to_string(trash.join("old 2.md")).unwrap(), "to the trash");
    put(folder.join("gone.md"), "x");
    delete_note(folder, "gone.md", Some(&board.base.join("no-trash"))).await.unwrap();
    assert!(!folder.join("gone.md").exists());
    assert!(delete_note(folder, "link.md", Some(&trash)).await.is_err());
    assert!(board.base.join("outside/secret.md").exists(), "nothing outside the folder is touched");
}

/// finds text case and accents aside, at its offsets in the text
#[test]
fn finds_text_case_and_accents_aside() {
    assert_eq!(find_in_note("Sécurité du serveur : SECURITE", "securite"), [(0, 8), (22, 30)]);
    assert_eq!(find_in_note("Cafe\u{301} noir", "café"), [(0, 5)], "a decomposed accent counts in the offsets");
    assert_eq!(find_in_note("abc", "  "), []);
}

async fn found(folder: &std::path::Path, query: &str) -> Vec<(String, f64, String)> {
    search_notes(folder, query).await.into_iter().map(|found| (found.name, found.count.0, found.excerpt)).collect()
}

/// searches the notes by name and text, those with the most hits first
#[tokio::test]
async fn searches_the_notes() {
    let (_folder, notes) = temporary();
    put(notes.join("home.md"), "# Sova\n\n- le widget reste à faire\n- widget encore");
    put(notes.join("tilt.md"), "## Où j’en suis\n- un Widget pour Tilt");
    put(notes.join("widgets.md"), "rien dedans");
    let expected = [("home.md", 2.0, "le widget reste à faire"), ("tilt.md", 1.0, "un Widget pour Tilt"), ("widgets.md", 0.0, "")];
    assert_eq!(found(&notes, "WIDGET").await, expected.map(|(name, count, excerpt)| (name.to_owned(), count, excerpt.to_owned())));
    assert_eq!(found(&notes, " ").await, []);
}

/// As node writes it: the offsets count UTF-16 units.
#[tokio::test]
async fn cuts_a_long_line_around_what_was_found() {
    let (_folder, notes) = temporary();
    let start = format!("- {}NEEDLE{}", "a".repeat(10), "b".repeat(200));
    let middle = format!("# first\n{}needle{}\nlast", "😀".repeat(100), "c".repeat(200));
    let end = format!("{}needle", "d".repeat(200));
    put(notes.join("a.md"), &start);
    put(notes.join("b.md"), &middle);
    put(notes.join("c.md"), &end);
    let excerpts: Vec<String> = found(&notes, "needle").await.into_iter().map(|found| found.2).collect();
    assert_eq!(
        excerpts,
        [format!("{}NEEDLE{}…", "a".repeat(10), "b".repeat(102)), format!("…{}needle{}…", "😀".repeat(20), "c".repeat(74)), format!("…{}needle", "d".repeat(114)),]
    );
}

#[tokio::test]
async fn gives_fifty_notes_at_most() {
    let (_folder, notes) = temporary();
    for at in 0..60 {
        put(notes.join(format!("n{at:02}.md")), if at == 59 { "x x x" } else { "x" });
    }
    let found = found(&notes, "x").await;
    assert_eq!((found.len(), found[0].0.as_str(), found[1].0.as_str()), (50, "n59.md", "n00.md"));
}

// not carried: takes only plain names and a version or null from the page
// because: checking what a page sends is web/messages/, to be carried there
// not carried: takes renames, deletes and searches of plain names only
// because: checking what a page sends is web/messages/, to be carried there
