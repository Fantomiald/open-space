//! The whiteboard's notes (the room's "Tableau", server/common/src/files/explorer/journal.rs): the Markdown files directly inside the journal folder
//! of the settings, which Claude sessions write to as well. Only plain names (shared/lists/journal.rs) are read or written,
//! compared on real paths: a symlink or a sub-folder never leads outside the folder. A save carries the version of the
//! note it was made from, and is refused (with the note as it is now) when the file changed since, so a session's write is
//! never lost.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ring::digest::{SHA256, digest};
use shared::lists::journal::{MAX_NOTE, find_in_note, is_note_name};
use shared::types::{Note, NoteFile, NoteMatch, Num};

use super::trash::move_to_trash;
use crate::base::{order, text};
use crate::files::guard::paths::{real_path, resolve_inside};
use crate::i18n::st;

const MAX_MATCHES: usize = 50;
const EXCERPT_LENGTH: usize = 120;

/// What a save is compared by: the start of the text's SHA-256.
pub fn version_of(text: &str) -> String {
    digest(&SHA256, text.as_bytes()).as_ref()[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `Math.round(mtimeMs)`.
fn modified(file: &Path) -> io::Result<Num> {
    let time = fs::metadata(file)?.modified()?;
    let nanos = time.duration_since(UNIX_EPOCH).map_or_else(|before| -(before.duration().as_nanos() as i128), |after| after.as_nanos() as i128);
    Ok(Num((nanos + 500_000).div_euclid(1_000_000) as f64))
}

/// The notes of the folder, by name; none when it does not exist yet. Links and sub-folders are left out.
pub fn list_notes(folder: &Path) -> Vec<NoteFile> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut notes: Vec<NoteFile> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok().filter(|name| is_note_name(name))?;
            let mtime = modified(&entry.path()).ok()?;
            Some(NoteFile { name, mtime })
        })
        .collect();
    notes.sort_by(|a, b| order::compare(&a.name, &b.name));
    notes
}

#[derive(Debug, PartialEq)]
pub struct Located {
    pub file: PathBuf,
    pub exists: bool,
}

/// Where a note is, as a real path inside the real folder: an existing file, or a name nothing stands at yet (a new
/// note). None for a bad name, a missing folder, or anything else (a link leading out or nowhere, a folder).
pub fn locate_note(folder: &Path, name: &str) -> Option<Located> {
    if !is_note_name(name) {
        return None;
    }
    let folder = real_path(folder).ok()?;
    if let Some(file) = resolve_inside(&folder, name) {
        return file.is_file().then_some(Located { file, exists: true });
    }
    let file = folder.join(name);
    fs::symlink_metadata(&file).is_err().then_some(Located { file, exists: false })
}

fn said(error: io::Error) -> String {
    error.to_string()
}

fn read_at(file: &Path, name: &str) -> Result<Note, String> {
    if fs::metadata(file).map_err(said)?.len() > MAX_NOTE as u64 {
        return Err(st().journal.too_big.to_owned());
    }
    let text = String::from_utf8_lossy(&fs::read(file).map_err(said)?).into_owned();
    let mtime = modified(file).map_err(said)?;
    Ok(Note { file: NoteFile { name: name.to_owned(), mtime }, version: version_of(&text), text })
}

/// A note that is there.
fn existing(folder: &Path, name: &str) -> Result<PathBuf, String> {
    locate_note(folder, name).filter(|found| found.exists).map(|found| found.file).ok_or_else(|| (st().journal.missing)(name))
}

pub fn read_note(folder: &Path, name: &str) -> Result<Note, String> {
    read_at(&existing(folder, name)?, name)
}

/// Saves a note made from `version` (None: a new note), creating the folder if needed. Not saved (false) when the file
/// changed since (or, for a new note, already exists): the note as it is now comes back instead. A note deleted meanwhile
/// is written again, so the user's text is not lost.
pub fn write_note(folder: &Path, name: &str, text: &str, version: Option<&str>) -> Result<(bool, Note), String> {
    if text.len() > MAX_NOTE {
        return Err(st().journal.too_big.to_owned());
    }
    fs::create_dir_all(folder).map_err(said)?;
    let found = locate_note(folder, name).ok_or_else(|| (st().journal.bad_name)(name))?;
    if found.exists {
        let current = read_at(&found.file, name)?;
        if Some(current.version.as_str()) != version {
            return Ok((false, current));
        }
        if String::from_utf8(fs::read(&found.file).map_err(said)?).is_err() {
            return Err(st().files.not_utf8.to_owned());
        }
        fs::write(&found.file, text).map_err(said)?;
    } else {
        // only where nothing is: a note created by someone else in between is not overwritten (the write fails instead)
        fs::File::create_new(&found.file).and_then(|mut made| made.write_all(text.as_bytes())).map_err(said)?;
    }
    // the version of what was written, not re-read: a session writing right after must still be caught by the next save
    let mtime = modified(&found.file).map_err(said)?;
    Ok((true, Note { file: NoteFile { name: name.to_owned(), mtime }, version: version_of(text), text: text.to_owned() }))
}

/// Renames a note's file. A hard link then an unlink, so a note created under the new name meanwhile is never replaced.
pub fn rename_note(folder: &Path, name: &str, new_name: &str) -> Result<(), String> {
    let from = existing(folder, name)?;
    let to = locate_note(folder, new_name).ok_or_else(|| (st().journal.bad_name)(new_name))?;
    if to.exists {
        return Err((st().journal.taken)(new_name));
    }
    fs::hard_link(&from, to.file).map_err(|error| if error.kind() == io::ErrorKind::AlreadyExists { (st().journal.taken)(new_name) } else { said(error) })?;
    fs::remove_file(from).map_err(said)
}

/// Puts a note's file in the Trash (see trash.rs). `trash`, given by the tests, is the Trash folder.
pub async fn delete_note(folder: &Path, name: &str, trash: Option<&Path>) -> Result<(), String> {
    move_to_trash(&existing(folder, name)?, false, trash).await.map(drop).map_err(said)
}

fn excerpt_at(text: &str, at: usize) -> String {
    // `at` counts UTF-16 units, as the page does
    let mut units = 0;
    let byte = text.char_indices().find(|(_, c)| {
        let found = units >= at;
        units += c.len_utf16();
        found
    });
    let byte = byte.map_or(text.len(), |(byte, _)| byte);
    let start = text[..byte].rfind('\n').map_or(0, |newline| newline + 1);
    let end = text[byte..].find('\n').map_or(text.len(), |newline| byte + newline);
    let line = &text[start..end];
    let length = text::len(line);
    let from = if length <= EXCERPT_LENGTH { 0 } else { (text::len(&text[start..byte])).saturating_sub(EXCERPT_LENGTH / 3).min(length - EXCERPT_LENGTH) };
    let to = from + EXCERPT_LENGTH;
    let shown = text::slice(line, from as i64, Some(to as i64));
    // a line's Markdown marks ("- ", "## ") are left out
    let shown = if from > 0 { shown.as_str() } else { shown.trim_start_matches(|c| is_space(c) || "#>*-".contains(c)) };
    format!("{}{}{}", if from > 0 { "…" } else { "" }, text::trim(shown), if to < length { "…" } else { "" })
}

/// `\s`: what `trim` takes away.
fn is_space(c: char) -> bool {
    text::trim(c.encode_utf8(&mut [0; 4])).is_empty()
}

fn search(folder: &Path, query: &str) -> Vec<NoteMatch> {
    let mut matches: Vec<NoteMatch> = list_notes(folder)
        .into_iter()
        .filter_map(|NoteFile { name, .. }| {
            // gone or too big: searched by its name only
            let text = read_note(folder, &name).map(|note| note.text).unwrap_or_default();
            let found = find_in_note(&text, query);
            if found.is_empty() && find_in_note(name.strip_suffix(".md").unwrap_or(&name), query).is_empty() {
                return None;
            }
            let excerpt = found.first().map_or_else(String::new, |first| excerpt_at(&text, first.0));
            Some(NoteMatch { name, count: Num(found.len() as f64), excerpt })
        })
        .collect();
    matches.sort_by(|a, b| b.count.0.total_cmp(&a.count.0));
    matches.truncate(MAX_MATCHES);
    matches
}

/// The notes whose name or text holds `query`, case and accents aside, those with the most hits first. The excerpt is the
/// first line holding it, cut around it when long. Every note is read: off the server's thread.
pub async fn search_notes(folder: &Path, query: &str) -> Vec<NoteMatch> {
    if text::trim(query).is_empty() {
        return Vec::new();
    }
    let (folder, query) = (folder.to_owned(), query.to_owned());
    tokio::task::spawn_blocking(move || search(&folder, &query)).await.expect("searching the notes does not panic")
}
