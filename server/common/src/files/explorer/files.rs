//! The file explorer of a session's window: its folder listed, its files read and written, files and
//! folders made, renamed and put in the Trash. Every path comes from the page as a path from the session's folder ("/"
//! between names) and is resolved there on real paths (guard/paths.rs): a symlink never leads outside it, and the folder
//! itself is never renamed or deleted. A save carries the version it was made from, as a note does (journal.rs), so a file
//! the session changed meanwhile is not overwritten without the user knowing. A save runs on the server's one thread from
//! the check to the write: two of them never both pass it.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use shared::types::{FileAction, FileEntry, Num, SessionFile, Unreadable};

use super::journal::version_of;
use super::trash::move_to_trash;
use crate::base::{order, peer, text};
use crate::files::guard::paths::{is_within, resolve_inside};
use crate::i18n::st;
use crate::terminal::desktop;

/// The largest file the explorer opens to edit (bytes).
pub const MAX_SESSION_FILE: usize = 2_000_000;
/// Never listed: git's own folder and the Finder's leftovers.
const HIDDEN: [&str; 2] = [".git", ".DS_Store"];
const MAX_ENTRIES: usize = 3000;

/// The real paths the explorer never reaches inside a session's folder (Snowkite's own folder, guard/hidden.rs).
pub type Closed = dyn Fn(&Path) -> bool;

/// None by default.
pub fn nothing_closed(_: &Path) -> bool {
    false
}

/// A name a file or a folder can be given: no separator, not "." or "..". On Windows no ":" either: "C:x" is a path of
/// another drive, which would take the place of the folder it is joined to.
pub fn is_entry_name(name: &str) -> bool {
    !name.is_empty()
        && text::len(name) <= 255
        && !name.contains(['/', '\\', '\0'])
        && !(cfg!(windows) && name.contains(':'))
        && name != "."
        && name != ".."
        && text::trim(name) == name
}

fn parts(relative: &str) -> impl Iterator<Item = &str> {
    relative.split('/').filter(|part| !part.is_empty())
}

fn parent_of(relative: &str) -> String {
    let mut names: Vec<&str> = parts(relative).collect();
    names.pop();
    names.join("/")
}

fn as_relative(root: &Path, real: &Path) -> String {
    real.strip_prefix(root).unwrap_or(real).components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The real path of `candidate` inside `root` and not closed.
fn open_inside(root: &Path, candidate: &str, closed: &Closed) -> Option<PathBuf> {
    resolve_inside(root, candidate).filter(|real| !closed(real))
}

/// The real path of a folder inside `root`.
fn folder_at(root: &Path, relative: &str, closed: &Closed) -> Option<PathBuf> {
    open_inside(root, &parts(relative).collect::<Vec<_>>().join("/"), closed).filter(|real| real.is_dir())
}

/// The folder and the name of an entry to be: what is made where nothing is.
fn place_of(root: &Path, relative: &str, closed: &Closed) -> Option<PathBuf> {
    let name = parts(relative).last().filter(|name| is_entry_name(name))?;
    Some(folder_at(root, &parent_of(relative), closed)?.join(name))
}

/// An entry itself (a link, not where it leads), inside `root` and not `root`: what is renamed or deleted.
fn entry_at(root: &Path, relative: &str, closed: &Closed) -> Option<PathBuf> {
    place_of(root, relative, closed).filter(|entry| !closed(entry) && fs::symlink_metadata(entry).is_ok())
}

/// The folders then the files of a folder, by name as a person sorts them; None when it is not there.
pub fn list_folder(root: &Path, relative: &str, closed: &Closed) -> Option<Vec<FileEntry>> {
    let folder = folder_at(root, relative, closed)?;
    let mut found: Vec<_> = fs::read_dir(&folder).ok()?.collect::<io::Result<_>>().ok()?;
    // as node lists them, before the first ones are kept
    found.sort_by_key(fs::DirEntry::file_name);
    let mut entries = Vec::new();
    for entry in found.into_iter().take(MAX_ENTRIES) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = folder.join(&name);
        if HIDDEN.contains(&name.as_str()) || closed(&path) {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_symlink() {
            entries.push(FileEntry { name, folder: kind.is_dir() });
            continue;
        }
        // a link counts as what it leads to, and is left out when that is outside the session's folder or nowhere
        let Some(real) = open_inside(root, &path.to_string_lossy(), closed) else { continue };
        if let Ok(leads_to) = fs::metadata(real) {
            entries.push(FileEntry { name, folder: leads_to.is_dir() });
        }
    }
    entries.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| order::compare_numeric_base(&a.name, &b.name)));
    Some(entries)
}

/// The real path of a file inside `root`: what the explorer reads, previews and shows in the Finder.
pub fn file_at(root: &Path, relative: &str, closed: &Closed) -> Option<PathBuf> {
    open_inside(root, &parts(relative).collect::<Vec<_>>().join("/"), closed).filter(|real| real != root && real.is_file())
}

fn said(error: io::Error) -> String {
    error.to_string()
}

fn not_shown(relative: &str, why: Unreadable, size: Option<u64>) -> SessionFile {
    SessionFile { path: relative.to_owned(), text: None, unreadable: Some(why), not_utf8: false, version: String::new(), size: size.map(|size| Num(size as f64)) }
}

fn shown(relative: &str, text: String) -> SessionFile {
    SessionFile { path: relative.to_owned(), version: version_of(&text), text: Some(text), unreadable: None, not_utf8: false, size: None }
}

fn read_at(file: &Path, relative: &str) -> Result<SessionFile, String> {
    let size = fs::metadata(file).map_err(said)?.len();
    if size > MAX_SESSION_FILE as u64 {
        return Ok(not_shown(relative, Unreadable::TooBig, Some(size)));
    }
    let content = fs::read(file).map_err(said)?;
    if content.contains(&0) {
        return Ok(not_shown(relative, Unreadable::Binary, Some(size)));
    }
    Ok(match String::from_utf8(content) {
        Ok(text) => shown(relative, text),
        Err(error) => SessionFile { not_utf8: true, ..shown(relative, String::from_utf8_lossy(error.as_bytes()).into_owned()) },
    })
}

/// A file as the editor shows it; one gone (or that is no file) comes back `missing`.
pub fn read_session_file(root: &Path, relative: &str, closed: &Closed) -> Result<SessionFile, String> {
    file_at(root, relative, closed).map_or_else(|| Ok(not_shown(relative, Unreadable::Missing, None)), |file| read_at(&file, relative))
}

/// Writes a file only where nothing is: something made there meanwhile (a folder, a link) is never replaced.
fn make_file(file: &Path, content: &[u8]) -> Result<(), String> {
    fs::File::create_new(file).and_then(|mut made| made.write_all(content)).map_err(said)
}

/// Saves a file made from `version`. Not saved (false) when it changed since: the file as it is now comes back instead. A
/// file deleted meanwhile is written again where it was, so the user's text is not lost.
pub fn write_session_file(root: &Path, relative: &str, text: &str, version: &str, closed: &Closed) -> Result<(bool, SessionFile), String> {
    if text.len() > MAX_SESSION_FILE {
        return Err(st().files.too_big.to_owned());
    }
    if let Some(file) = file_at(root, relative, closed) {
        let current = read_at(&file, relative)?;
        if current.version != version {
            return Ok((false, current));
        }
        if current.not_utf8 {
            return Err(st().files.not_utf8.to_owned());
        }
        fs::write(file, text).map_err(said)?;
    } else {
        let file = place_of(root, relative, closed).ok_or_else(|| (st().files.missing)(relative))?;
        make_file(&file, text.as_bytes())?;
    }
    Ok((true, shown(relative, text.to_owned())))
}

/// The program that shows a file: in the Finder, the Explorer on Windows, or its folder elsewhere.
pub(super) fn reveal_command(file: &Path) -> (&'static str, Vec<OsString>) {
    if cfg!(target_os = "macos") {
        ("open", vec!["-R".into(), file.into()])
    } else if cfg!(windows) {
        let mut select = OsString::from("/select,");
        select.push(file);
        ("explorer.exe", vec![select])
    } else {
        ("xdg-open", vec![file.parent().unwrap_or(file).into()])
    }
}

/// Shows a file (see `reveal_command`). Nothing is waited for: a program that fails says so itself.
pub fn reveal_file(root: &Path, relative: &str, closed: &Closed) -> Result<(), String> {
    let file = file_at(root, relative, closed).ok_or_else(|| (st().files.missing)(relative))?;
    if peer::in_wsl() {
        let folder = file.parent().unwrap_or(&file).to_string_lossy().into_owned();
        desktop::open_in_windows("/select,", &file.to_string_lossy(), &folder);
        return Ok(());
    }
    let (program, args) = reveal_command(&file);
    let _ = tokio::process::Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    Ok(())
}

/// Whether two paths are one entry under two cases, as on a Mac's disk and on Windows.
fn is_same_entry(source: &Path, target: &Path) -> bool {
    if source.to_string_lossy().to_lowercase() != target.to_string_lossy().to_lowercase() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // a disk that tells cases apart may hold another file there
        let identity = |path: &Path| fs::symlink_metadata(path).ok().map(|info| (info.dev(), info.ino()));
        identity(source) == identity(target)
    }
    #[cfg(not(unix))]
    true
}

/// Makes, renames or deletes a file or a folder; returns the folders whose list changed.
pub async fn change_files(root: &Path, action: &FileAction, trash: Option<&Path>, closed: &Closed) -> Result<Vec<String>, String> {
    let words = &st().files;
    match action {
        FileAction::NewFile { folder, name } | FileAction::NewFolder { folder, name } => {
            let parent = folder_at(root, folder, closed).ok_or_else(|| (words.missing)(folder))?;
            if !is_entry_name(name) {
                return Err((words.bad_name)(name));
            }
            let target = parent.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                return Err((words.taken)(name));
            }
            if matches!(action, FileAction::NewFolder { .. }) {
                fs::create_dir(target).map_err(said)?;
            } else {
                make_file(&target, b"")?;
            }
            Ok(vec![as_relative(root, &parent)])
        }
        FileAction::Rename { path, name } => {
            let source = entry_at(root, path, closed).ok_or_else(|| (words.missing)(path))?;
            if !is_entry_name(name) {
                return Err((words.bad_name)(name));
            }
            let target = source.with_file_name(name);
            // only a change of case may land on what is there
            if fs::symlink_metadata(&target).is_ok() && !is_same_entry(&source, &target) {
                return Err((words.taken)(name));
            }
            fs::rename(source, target).map_err(said)?;
            Ok(vec![parent_of(path)])
        }
        FileAction::Delete { path } => {
            let target = entry_at(root, path, closed).filter(|entry| entry.parent().is_some_and(|parent| is_within(root, parent))).ok_or_else(|| (words.missing)(path))?;
            let folder = fs::symlink_metadata(&target).map_err(said)?.is_dir();
            move_to_trash(&target, folder, trash).await.map_err(said)?;
            Ok(vec![parent_of(path)])
        }
    }
}
