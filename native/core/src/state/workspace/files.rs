//! The file explorer of each session's window (`src/state/files.ts`): the folders listed so far, those unfolded, and the
//! file open in the editor with what the user typed in it. Kept by session while the window lives, so leaving the tab
//! or the window loses nothing. A save carries the version it was read at; the server refuses it when the session
//! changed the file meanwhile, and the user then picks their text or the disk's (server/common/src/files/explorer/files.rs).

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use super::{Change, reach_of, send};
/// Where a file of a session's folder is got to preview it (http.ts, /files/); `loaded` asks it again once changed.
pub use crate::net::files::preview as preview_url;
use crate::protocol::{ClientMessage, FileAction, FileEntry, FileOutcome, Message, SessionFile};
use crate::rules::machines::machine_of;
use crate::state::Effects;
use crate::state::store::{Connection, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct OpenFile {
    /// as last read
    pub disk: SessionFile,
    /// what the user typed, while it differs from the file's text
    pub draft: Option<String>,
    /// the file as it is on the disk, when a save found it changed since it was read
    pub conflict: Option<SessionFile>,
    /// counts the times the text under the editor was replaced (read again, the disk's taken): the editor starts over
    pub loaded: u64,
    pub saving: bool,
    /// asked for, not read yet
    pub loading: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Explorer {
    /// the folders listed, by path from the session's folder ("": the folder itself)
    pub folders: BTreeMap<String, Vec<FileEntry>>,
    pub expanded: Vec<String>,
    /// none open
    pub file: Option<OpenFile>,
    /// the line to show in the file opened for it, until it is shown
    pub go_to: Option<GoTo>,
}

/// A line asked for, from 1; `asked` tells one from the next.
#[derive(Debug, Clone, PartialEq)]
pub struct GoTo {
    pub path: String,
    pub line: u64,
    pub asked: u64,
}

/// A line of the tree as shown: a folder or a file at some depth under the session's folder.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
    pub path: String,
    pub name: String,
    pub folder: bool,
    pub depth: usize,
}

/// After a refused save: whose text stays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Keep {
    Mine,
    Disk,
}

pub fn join_path(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

pub fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |at| &path[..at])
}

/// `path` is `folder` or inside it.
pub fn is_under(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The lines of the tree, the unfolded folders' contents under them, as far as they were listed.
pub fn tree_rows(explorer: &Explorer) -> Vec<TreeRow> {
    fn walk(explorer: &Explorer, folder: &str, depth: usize, rows: &mut Vec<TreeRow>) {
        for entry in explorer.folders.get(folder).into_iter().flatten() {
            let path = join_path(folder, &entry.name);
            let unfolded = entry.folder && explorer.expanded.contains(&path);
            rows.push(TreeRow { path: path.clone(), name: entry.name.clone(), folder: entry.folder, depth });
            if unfolded {
                walk(explorer, &path, depth + 1, rows);
            }
        }
    }
    let mut rows = Vec::new();
    walk(explorer, "", 0, &mut rows);
    rows
}

/// What a file is, from its name, for its icon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FileKind {
    Code,
    Markup,
    Data,
    Table,
    Text,
    Config,
    Lock,
    Image,
    Video,
    Audio,
    Archive,
    Other,
}

static KINDS: LazyLock<HashMap<&str, FileKind>> = LazyLock::new(|| {
    use FileKind::*;
    [
        (Code, "ts tsx js jsx mjs cjs py rb go rs swift kt java c h cpp hpp cs php sh zsh bash fish lua dart scala sql vue svelte astro"),
        (Markup, "html htm css scss sass less xml svg"),
        (Data, "json jsonc json5 yaml yml toml ini plist graphql gql proto"),
        (Table, "csv tsv xls xlsx numbers"),
        (Text, "md mdx markdown txt log rst"),
        (Image, "png jpg jpeg gif webp avif ico bmp heic tiff psd"),
        (Video, "mp4 mov webm m4v mkv avi"),
        (Audio, "mp3 wav m4a aac flac ogg"),
        (Archive, "zip tar gz tgz bz2 xz 7z rar dmg"),
        (Lock, "lock lockb"),
    ]
    .into_iter()
    .flat_map(|(kind, extensions)| extensions.split(' ').map(move |extension| (extension, kind)))
    .collect()
});

fn extension(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// A dotfile or a "*.config.*" is configuration.
pub fn file_kind(name: &str) -> FileKind {
    let lower = name.to_lowercase();
    if lower.ends_with("-lock.json") || lower.ends_with("-lock.yaml") {
        return FileKind::Lock;
    }
    let config = lower.rsplit_once(".config.").is_some_and(|(_, end)| !end.is_empty() && end.bytes().all(|byte| byte.is_ascii_lowercase()));
    if lower.starts_with('.') || config || lower == "dockerfile" || lower == "makefile" {
        return FileKind::Config;
    }
    KINDS.get(extension(&lower)).copied().unwrap_or(FileKind::Other)
}

/// How the explorer previews a file instead of (or beside, an SVG) its text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Preview {
    Image,
    Pdf,
    Video,
    Audio,
}

/// From its name; none: it does not. The names are `PREVIEW_TYPES` (shared/protocol.ts).
pub fn preview_of(name: &str) -> Option<Preview> {
    Some(match extension(name).to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "ico" | "bmp" | "svg" => Preview::Image,
        "pdf" => Preview::Pdf,
        "mp4" | "m4v" | "webm" | "mov" => Preview::Video,
        "mp3" | "wav" | "m4a" | "aac" | "ogg" | "flac" => Preview::Audio,
        _ => return None,
    })
}

/// A path moved or gone: what pointed at it or inside it follows (`to`) or is dropped.
pub fn move_paths(paths: &[String], from: &str, to: Option<&str>) -> Vec<String> {
    paths.iter().filter_map(|path| if !is_under(path, from) { Some(path.clone()) } else { to.map(|to| format!("{to}{}", &path[from.len()..])) }).collect()
}

/// What a "file" message makes of the open file.
pub fn file_after(open: OpenFile, file: &SessionFile, outcome: FileOutcome) -> OpenFile {
    if open.disk.path != file.path {
        return open;
    }
    match outcome {
        FileOutcome::Conflict => OpenFile { saving: false, conflict: Some(file.clone()), ..open },
        FileOutcome::Saved => {
            // typed on while it saved: what came after stays a draft
            let draft = open.draft.filter(|draft| Some(draft) != file.text.as_ref());
            let disk = SessionFile {
                path: file.path.clone(),
                text: file.text.clone().or(open.disk.text),
                unreadable: file.unreadable.clone().or(open.disk.unreadable),
                not_utf8: file.not_utf8,
                version: file.version.clone(),
                size: file.size.or(open.disk.size),
            };
            OpenFile { disk, draft, conflict: None, saving: false, ..open }
        }
        _ => {
            // read again after a turn: the user's draft wins until they save
            let same = open.disk.text == file.text && open.disk.unreadable == file.unreadable && open.disk.size == file.size;
            if !open.loading && (open.draft.is_some() || same) {
                return open;
            }
            OpenFile { disk: file.clone(), draft: None, conflict: None, loaded: open.loaded + 1, saving: false, loading: false }
        }
    }
}

static NOTHING: LazyLock<Explorer> = LazyLock::new(Explorer::default);

#[derive(Debug, Default)]
pub struct Files {
    explorers: BTreeMap<String, Explorer>,
    /// how many lines were asked for
    asked: u64,
}

impl Files {
    pub fn explorer(&self, session: &str) -> &Explorer {
        self.explorers.get(session).unwrap_or(&NOTHING)
    }

    pub fn unsaved(&self) -> impl Iterator<Item = (&str, &str)> {
        self.explorers.iter().filter_map(|(session, explorer)| Some((session.as_str(), explorer.file.as_ref().filter(|file| file.draft.is_some())?.disk.path.as_str())))
    }

    #[cfg(any(test, feature = "language-per-thread"))]
    pub fn type_in(&mut self, session: &str, path: &str, text: &str, effects: &mut Effects) {
        self.wait_for(session, path.to_owned(), effects);
        self.edit(session, text, effects);
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Folder { session_id, folder, entries } => {
                let explorer = self.change(session_id, effects);
                match entries {
                    Some(entries) => {
                        explorer.folders.insert(folder.clone(), entries.clone());
                    }
                    // gone: it and what was under it are forgotten
                    None => {
                        explorer.folders.retain(|path, _| !is_under(path, folder));
                        explorer.expanded = move_paths(&explorer.expanded, folder, None);
                    }
                }
            }
            Message::File { session_id, file, outcome } => {
                let explorer = self.change(session_id, effects);
                explorer.file = explorer.file.take().map(|open| file_after(open, file, outcome.clone()));
            }
            _ => {}
        }
    }

    /// The computer of these sessions is no longer reached in the middle of a save: its answer may never come, so the
    /// user's text can be saved again.
    pub(super) fn unsave(&mut self, store: &Store, effects: &mut Effects) {
        for (session, explorer) in &mut self.explorers {
            let lost = store.connection() != Connection::Live || reach_of(store, machine_of(session)).is_none();
            if let Some(file) = explorer.file.as_mut().filter(|file| lost && file.saving) {
                file.saving = false;
                effects.changed(Change::Files(session.clone()));
            }
        }
    }

    fn change(&mut self, session: &str, effects: &mut Effects) -> &mut Explorer {
        effects.changed(Change::Files(session.to_owned()));
        self.explorers.entry(session.to_owned()).or_default()
    }

    /// A file shown as being read, until the server sends it.
    fn wait_for(&mut self, session: &str, path: String, effects: &mut Effects) {
        let explorer = self.change(session, effects);
        let loaded = explorer.file.as_ref().map_or(0, |file| file.loaded) + 1;
        let disk = SessionFile { path, ..SessionFile::default() };
        explorer.file = Some(OpenFile { disk, draft: None, conflict: None, loaded, saving: false, loading: true });
        explorer.go_to = None;
    }

    pub fn toggle(&mut self, session: &str, folder: &str, store: &Store, effects: &mut Effects) {
        let explorer = self.change(session, effects);
        if explorer.expanded.iter().any(|path| path == folder) {
            explorer.expanded.retain(|path| path != folder);
            return;
        }
        explorer.expanded.push(folder.to_owned());
        send(&ClientMessage::ListFolder { session_id: session.to_owned(), folder: folder.to_owned() }, store, effects);
    }

    fn unfold(&mut self, session: &str, folder: &str, store: &Store, effects: &mut Effects) {
        if !self.explorer(session).expanded.iter().any(|path| path == folder) {
            self.toggle(session, folder, store, effects);
        }
    }

    /// Unfolds a folder and those around it, to show it in the tree.
    pub fn reveal(&mut self, session: &str, folder: &str, store: &Store, effects: &mut Effects) {
        let ends = folder.match_indices('/').map(|(at, _)| at).chain([folder.len()]);
        for end in ends {
            self.unfold(session, &folder[..end], store, effects);
        }
    }

    pub fn open(&mut self, session: &str, path: &str, store: &Store, effects: &mut Effects) {
        if self.explorer(session).file.as_ref().is_some_and(|file| file.disk.path == path) {
            return;
        }
        // refused (nothing connected there): the file is not shown as on its way
        if send(&ClientMessage::ReadFile { session_id: session.to_owned(), path: path.to_owned() }, store, effects) {
            self.wait_for(session, path.to_owned(), effects);
        }
    }

    /// Opens a file at a line, from 1. False when it is not opened: nothing could be asked, or another one holds changes
    /// not saved yet, which would be lost.
    pub fn open_at(&mut self, session: &str, path: &str, line: u64, store: &Store, effects: &mut Effects) -> bool {
        if self.explorer(session).file.as_ref().is_some_and(|file| file.draft.is_some() && file.disk.path != path) {
            return false;
        }
        self.open(session, path, store, effects);
        let opened = self.explorer(session).file.as_ref().is_some_and(|file| file.disk.path == path);
        if opened {
            self.asked += 1;
            let asked = self.asked;
            self.change(session, effects).go_to = Some(GoTo { path: path.to_owned(), line, asked });
        }
        opened
    }

    /// The line asked for is shown: the file read again later stays where the user is.
    pub fn line_shown(&mut self, session: &str, effects: &mut Effects) {
        self.change(session, effects).go_to = None;
    }

    pub fn close(&mut self, session: &str, effects: &mut Effects) {
        let explorer = self.change(session, effects);
        (explorer.file, explorer.go_to) = (None, None);
    }

    pub fn edit(&mut self, session: &str, text: &str, effects: &mut Effects) {
        if let Some(file) = &mut self.change(session, effects).file {
            file.draft = (file.disk.text.as_deref() != Some(text)).then(|| text.to_owned());
        }
    }

    pub fn save(&mut self, session: &str, store: &Store, effects: &mut Effects) {
        let Some(file) = &self.explorer(session).file else { return };
        let Some(text) = file.draft.clone().filter(|_| !file.saving && file.conflict.is_none()) else { return };
        let message = ClientMessage::WriteFile { session_id: session.to_owned(), path: file.disk.path.clone(), text, version: file.disk.version.clone() };
        if send(&message, store, effects)
            && let Some(file) = &mut self.change(session, effects).file
        {
            file.saving = true;
        }
    }

    /// After a refused save: the user's text over the disk's, or the disk's in place of theirs.
    pub fn settle(&mut self, session: &str, keep: Keep, store: &Store, effects: &mut Effects) {
        let Some(file) = &self.explorer(session).file else { return };
        let Some(conflict) = file.conflict.clone() else { return };
        let mut after = file.clone();
        after.conflict = None;
        if keep == Keep::Disk {
            (after.disk, after.draft, after.saving, after.loading) = (conflict, None, false, false);
            after.loaded += 1;
        } else {
            // the disk's version is the one the save now starts from
            let text = after.draft.clone().or_else(|| after.disk.text.clone()).unwrap_or_default();
            let message = ClientMessage::WriteFile { session_id: session.to_owned(), path: after.disk.path.clone(), text: text.clone(), version: conflict.version.clone() };
            if !send(&message, store, effects) {
                return;
            }
            after.draft = Some(text);
            after.disk.version = conflict.version;
            after.saving = true;
        }
        self.change(session, effects).file = Some(after);
    }

    pub fn act(&mut self, session: &str, action: FileAction, store: &Store, effects: &mut Effects) {
        if !send(&ClientMessage::FileAction { session_id: session.to_owned(), action: action.clone() }, store, effects) {
            return;
        }
        match action {
            FileAction::NewFile { folder, name } => {
                // made in a folded folder: it unfolds, so the new line is in sight
                if !folder.is_empty() {
                    self.unfold(session, &folder, store, effects);
                }
                // the server sends it once made
                self.wait_for(session, join_path(&folder, &name), effects);
            }
            FileAction::NewFolder { folder, .. } => {
                if !folder.is_empty() {
                    self.unfold(session, &folder, store, effects);
                }
            }
            FileAction::Rename { path, name } => {
                let to = join_path(parent_of(&path), &name);
                self.moved(session, &path, Some(&to), effects);
            }
            FileAction::Delete { path } => self.moved(session, &path, None, effects),
        }
    }

    fn moved(&mut self, session: &str, from: &str, to: Option<&str>, effects: &mut Effects) {
        let explorer = self.change(session, effects);
        explorer.file = explorer.file.take().and_then(|mut file| {
            if is_under(&file.disk.path, from) {
                file.disk.path = format!("{}{}", to?, &file.disk.path[from.len()..]);
            }
            Some(file)
        });
        // a folder renamed folds up: listing it under its new name could reach the server before the renaming
        explorer.expanded = move_paths(&explorer.expanded, from, None);
    }

    /// Lists the shown folders again and reads the open file again (a turn ended, the user asked).
    pub fn refresh(&self, session: &str, store: &Store, effects: &mut Effects) {
        let explorer = self.explorer(session);
        for folder in std::iter::once("").chain(explorer.expanded.iter().map(String::as_str)) {
            send(&ClientMessage::ListFolder { session_id: session.to_owned(), folder: folder.to_owned() }, store, effects);
        }
        if let Some(file) = explorer.file.as_ref().filter(|file| file.draft.is_none()) {
            send(&ClientMessage::ReadFile { session_id: session.to_owned(), path: file.disk.path.clone() }, store, effects);
        }
    }
}

#[cfg(test)]
mod tests;
