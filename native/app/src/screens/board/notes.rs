//! The notes: what is read, written, renamed and deleted, and what is not on the disk yet.
//!
//! A save says which version it started from. The server refuses one made from an older version: the page then drops what
//! was typed and says so, here the user chooses which of the two to keep. What is typed is let go of only once the server
//! said that it has it: [`Left`] keeps it until then, the board closed or the server gone.

use std::collections::BTreeMap;
use std::ops::Range;

use rune::{TextEdit, Tx};
use snowkite_core::protocol::{ClientMessage, Note, NoteFile, NoteOutcome, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::search::{fold, fold_query};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

use crate::Snowkite;
use crate::kit::Copied;
use crate::kit::autosave::{Autosave, Saving, Status};
use crate::screens::shared::marks::can;

/// In seconds: the folder is listed again this often while the board is open, sessions write in it too.
const LIST_EVERY: f64 = 4.0;
const SEARCH_DELAY: f64 = 0.2;
/// A change the folder still does not show after this long has failed: the server said why in a toast.
const CHANGE_TIMEOUT: f64 = 3.0;
/// `MAX_NOTE`, in bytes: a longer one is dropped by the server.
const MAX_NOTE: usize = 1_000_000;
/// The longest name, without its ".md".
const MAX_TITLE: usize = 96;

/// The version of a note that a save starts from.
struct Loaded {
    name: String,
    version: String,
    mtime: f64,
}

/// A rename (`to`, the new name) or a delete sent, until the folder shows it.
struct Pending {
    from: String,
    to: Option<String>,
    at: f64,
}

/// What was typed in a note, until the server has it.
struct Left {
    text: String,
    version: String,
    /// sent, and not answered yet
    sent: Option<String>,
    /// how many times the folder was listed since: the answer comes before the second one, or never
    listed: u8,
    /// sent before the connection was lost: the disk may hold it
    maybe: Option<String>,
    /// waits for the user: a session changed the note, or it is too long
    held: bool,
}

#[derive(Default)]
pub struct Notes {
    pub open: bool,
    pub selected: Option<String>,
    /// the note whose text is in `text`
    pub shown: Option<String>,
    pub text: TextEdit,
    pub editing: bool,
    pub copied: Copied,
    /// a new note is being named
    pub naming: bool,
    pub name: TextEdit,
    pub renaming: bool,
    pub new_name: TextEdit,
    pub confirming: bool,
    /// what the board is for is shown
    pub helping: bool,
    pub query: TextEdit,
    /// the version on the disk, when a session changed the note while it was written
    pub conflict: Option<Note>,
    save: Option<Autosave<String>>,
    loaded: Option<Loaded>,
    /// a new note asked for, and when: the folder may be listed without it meanwhile
    creating: Option<(String, f64)>,
    changing: Option<Pending>,
    left: BTreeMap<String, Left>,
    list_at: f64,
    search_at: Option<f64>,
    /// the notes last listed, to search them again when they change
    known: Vec<NoteFile>,
}

impl Notes {
    fn is_loaded(&self, name: &str) -> bool {
        self.loaded.as_ref().is_some_and(|loaded| loaded.name == name)
    }

    /// Something typed in the note shown is not on the disk.
    fn waits(&self) -> bool {
        self.conflict.is_some() || self.save.as_ref().is_some_and(|save| *save.status() != Status::Saved) || self.shown.as_ref().is_some_and(|name| self.left.contains_key(name))
    }

    /// The server could not save the note shown, and said why.
    fn failed(&self) -> bool {
        self.shown.as_ref().and_then(|name| self.left.get(name)).is_some_and(|left| left.sent.is_none())
    }

    pub fn just_saved(&self) -> bool {
        !self.failed() && self.save.as_ref().is_some_and(Autosave::just_saved)
    }
}

/// The file name of a note titled so ("meadow" or "meadow.md": "meadow.md"), when it can be one.
pub fn note_file_name(title: &str) -> Option<String> {
    let title = js::trim(title);
    let cut = title.len().checked_sub(3).filter(|&at| title.is_char_boundary(at) && title[at..].eq_ignore_ascii_case(".md"));
    let title = &title[..cut.unwrap_or(title.len())];
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let named = title.len() <= MAX_TITLE && title.starts_with(word) && title.chars().all(|c| word(c) || matches!(c, ' ' | '.' | '-'));
    named.then(|| format!("{title}.md"))
}

pub fn note_title(name: &str) -> &str {
    name.strip_suffix(".md").unwrap_or(name)
}

/// Where `query` is in `text`, in bytes, case and accents aside.
pub fn find_in_note(text: &str, query: &str) -> Vec<Range<usize>> {
    let needle = fold_query(query);
    if needle.is_empty() {
        return vec![];
    }
    let mut folded = String::new();
    // for each byte of `folded`, the character it comes from
    let mut from: Vec<Range<usize>> = vec![];
    for (at, c) in text.char_indices() {
        let plain = fold(c.encode_utf8(&mut [0; 4])).folded;
        let end = at + c.len_utf8();
        // an accent written after its letter goes with it
        if plain.is_empty()
            && let Some(last) = from.last_mut()
        {
            last.end = end;
        }
        from.extend(plain.bytes().map(|_| at..end));
        folded.push_str(&plain);
    }
    folded.match_indices(&needle).map(|(at, _)| from[at].start..from[at + needle.len() - 1].end).collect()
}

pub fn favorites(app: &Snowkite) -> &[String] {
    app.state.store.preferences().and_then(|preferences| preferences.favorite_notes.as_deref()).unwrap_or_default()
}

pub fn files(app: &Snowkite) -> &[NoteFile] {
    app.state.desk.ui().notes.as_ref().map_or(&[], |(_, files)| files)
}

pub fn is_there(app: &Snowkite, name: &str) -> bool {
    files(app).iter().any(|file| file.name == name)
}

/// The starred ones first, each group the last changed first.
pub fn in_list_order(app: &Snowkite) -> Vec<&NoteFile> {
    let favorites = favorites(app);
    let mut all: Vec<&NoteFile> = files(app).iter().collect();
    all.sort_by(|a, b| favorites.contains(&b.name).cmp(&favorites.contains(&a.name)).then(b.mtime.total_cmp(&a.mtime)));
    all
}

/// Where the note shown stands: saved, about to be, or why it is not.
pub fn status(app: &Snowkite) -> Status {
    let notes = &app.board.notes;
    if notes.conflict.is_some() {
        return Status::Blocked(t().session.explorer.unsaved.to_owned());
    }
    if !live(app) && notes.waits() {
        return Status::Blocked(t().settings.no_server.to_owned());
    }
    match notes.save.as_ref().map(Autosave::status) {
        Some(Status::Saved) if notes.failed() => Status::Blocked(t().session.explorer.unsaved.to_owned()),
        Some(status) => status.clone(),
        None => Status::Saved,
    }
}

fn live(app: &Snowkite) -> bool {
    app.state.store.connection() == Connection::Live
}

/// Sends without a word when the server is not there: what waits is told beside the note.
fn quietly(app: &Snowkite, message: ClientMessage) -> bool {
    live(app) && serde_json::to_value(message).is_ok_and(|message| app.outbox.send(&message))
}

fn read(app: &Snowkite, name: &str) {
    quietly(app, ClientMessage::ReadNote { name: name.to_owned() });
}

/// The board opened or closed, or this device may not read the notes any more.
pub fn turned(app: &mut Snowkite, tx: &mut Tx) {
    let open = app.state.desk.ui().board_open && can(&app.state.store, "notes", None);
    if open == app.board.notes.open {
        return;
    }
    if !open {
        leave(app, tx);
        app.board.notes.open = false;
        return;
    }
    let left = std::mem::take(&mut app.board.notes.left);
    app.board.notes = Notes { open: true, left, ..Notes::default() };
    tx.focus_when_shown("board-search", false);
    if app.state.desk.ui().notes.is_some() {
        listed(app, tx);
    }
}

/// The connection was lost, or is back.
pub fn connection(app: &mut Snowkite, tx: &mut Tx) {
    let is_live = live(app);
    let notes = &mut app.board.notes;
    notes.creating = None;
    if !is_live {
        for left in notes.left.values_mut() {
            left.maybe = left.sent.take().or(left.maybe.take());
        }
        return;
    }
    notes.list_at = 0.0;
    if !js::trim(&notes.query.text).is_empty() {
        notes.search_at = Some(tx.clock());
    }
    let names: Vec<String> = notes.left.iter().filter(|(_, left)| !left.held && left.sent.is_none()).map(|(name, _)| name.clone()).collect();
    for name in names {
        push(app, &name);
    }
}

/// Sends what is left of a note.
fn push(app: &mut Snowkite, name: &str) -> bool {
    let Some(left) = app.board.notes.left.get(name) else { return true };
    let (text, version) = (left.text.clone(), left.version.clone());
    let gone = quietly(app, ClientMessage::WriteNote { name: name.to_owned(), text: text.clone(), version: Some(version) });
    if gone && let Some(left) = app.board.notes.left.get_mut(name) {
        (left.sent, left.listed) = (Some(text), 0);
    }
    gone
}

/// Saves the text of a note. One save at a time: the next one starts from the version of the one before.
fn write(app: &mut Snowkite, name: &str, text: &str, version: &str) -> bool {
    match app.board.notes.left.get_mut(name) {
        Some(left) if left.sent.is_some() => {
            text.clone_into(&mut left.text);
            return true;
        }
        before => {
            let maybe = before.and_then(|left| left.maybe.take());
            app.board.notes.left.insert(name.to_owned(), Left { text: text.to_owned(), version: version.to_owned(), sent: None, listed: 0, maybe, held: false });
        }
    }
    push(app, name)
}

fn saving(app: &mut Snowkite, text: &str) -> Saving {
    let notes = &app.board.notes;
    let Some(loaded) = notes.loaded.as_ref().filter(|loaded| notes.shown.as_ref() == Some(&loaded.name)) else { return Saving::Sent };
    let (name, version) = (loaded.name.clone(), loaded.version.clone());
    if text.len() > MAX_NOTE {
        return Saving::Refused((t().common.notices.too_long)(MAX_NOTE as f64));
    }
    if live(app) && write(app, &name, text, &version) { Saving::Sent } else { Saving::Away(t().settings.no_server.to_owned()) }
}

/// Saves now what waits. False when it could not leave, or waits for the user.
fn flush(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.board.notes.conflict.is_some() {
        return false;
    }
    let Some(mut save) = app.board.notes.save.take() else { return true };
    let text = app.board.notes.text.text.clone();
    let saved = save.flush(&text, tx, |text| saving(app, text));
    app.board.notes.save = Some(save);
    saved
}

/// The note shown gives its place: it is saved, or what was typed is kept for later, with a word.
fn leave(app: &mut Snowkite, tx: &mut Tx) {
    if !flush(app, tx) || app.board.notes.failed() {
        // without the server it goes by itself once it is back
        let held = live(app) || app.board.notes.conflict.is_some();
        let why = match status(app) {
            Status::Blocked(why) => why,
            _ => t().session.explorer.unsaved.to_owned(),
        };
        let notes = &mut app.board.notes;
        if let Some(loaded) = &notes.loaded {
            let (name, text, version) = (loaded.name.clone(), notes.text.text.clone(), loaded.version.clone());
            let maybe = notes.left.remove(&name).and_then(|left| left.sent.or(left.maybe));
            say(app, &name, &why, tx);
            app.board.notes.left.insert(name, Left { text, version, sent: None, listed: 0, maybe, held });
        }
    }
    app.board.notes.conflict = None;
}

fn say(app: &mut Snowkite, name: &str, why: &str, tx: &mut Tx) {
    let words = format!("{}: {why}", note_title(name));
    app.act(tx, |desk| desk.toast(ToastKind::Error, &words));
}

/// Shows a note as it is on the disk, or as it was left when the disk does not have that yet.
fn show(app: &mut Snowkite, note: Note) {
    let notes = &mut app.board.notes;
    let waits = notes.left.get(&note.name).filter(|left| left.text != note.text);
    let (text, asks) = waits.map_or((note.text.clone(), false), |left| (left.text.clone(), left.held));
    if waits.is_none() {
        notes.left.remove(&note.name);
    }
    notes.loaded = Some(Loaded { name: note.name.clone(), version: note.version.clone(), mtime: note.mtime });
    notes.shown = Some(note.name.clone());
    notes.save = Some(Autosave::new(text.clone()));
    notes.text = TextEdit::new(text);
    notes.editing |= asks;
    notes.conflict = asks.then_some(note);
}

pub fn choose(app: &mut Snowkite, name: &str, tx: &mut Tx) {
    leave(app, tx);
    let notes = &mut app.board.notes;
    // left once: nothing more is saved to it until a note is read
    notes.loaded = None;
    notes.editing = false;
    notes.copied = Copied::default();
    notes.renaming = false;
    notes.confirming = false;
    notes.selected = Some(name.to_owned());
    tx.scroll_to_instant("board-content", 0.0, 0.0);
    read(app, name);
}

/// Reads the note or writes in it, whichever is not done now.
pub fn toggle_editing(app: &mut Snowkite, tx: &mut Tx) {
    if app.board.notes.shown.is_none() || app.board.notes.shown != app.board.notes.selected {
        return;
    }
    let editing = !app.board.notes.editing;
    if !editing {
        flush(app, tx);
    }
    app.board.notes.editing = editing;
    tx.focus_when_shown(if editing { "board-editor" } else { "board-edit" }, false);
}

pub fn typed(app: &mut Snowkite, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    if notes.conflict.is_none()
        && let Some(save) = &mut notes.save
    {
        save.changed(&notes.text.text, tx);
    }
}

/// The keyboard left the text.
pub fn left_text(app: &mut Snowkite, tx: &mut Tx) {
    if app.board.notes.open {
        flush(app, tx);
    }
}

/// A session changed the note: what is typed goes over its version.
pub fn keep_mine(app: &mut Snowkite, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    let Some(disk) = notes.conflict.take() else { return };
    notes.left.remove(&disk.name);
    notes.loaded = Some(Loaded { name: disk.name, version: disk.version, mtime: disk.mtime });
    notes.save = Some(Autosave::new(disk.text));
    typed(app, tx);
    flush(app, tx);
}

/// A session changed the note: its version takes the place of what is typed.
pub fn take_disk(app: &mut Snowkite) {
    if let Some(disk) = app.board.notes.conflict.take() {
        app.board.notes.left.remove(&disk.name);
        show(app, disk);
    }
}

pub fn create(app: &mut Snowkite, tx: &mut Tx) {
    let Some(name) = note_file_name(&app.board.notes.name.text) else { return };
    let there = is_there(app, &name);
    let text = format!("# {}\n\n", note_title(&name));
    // not sent, and said: what was typed stays
    if !there && !app.act(tx, |desk| desk.send(&ClientMessage::WriteNote { name: name.clone(), text, version: None })) {
        return;
    }
    app.board.notes.naming = false;
    app.board.notes.query.clear();
    if there {
        choose(app, &name, tx);
        return;
    }
    leave(app, tx);
    let notes = &mut app.board.notes;
    (notes.shown, notes.loaded, notes.save) = (None, None, None);
    (notes.renaming, notes.confirming, notes.editing) = (false, false, false);
    notes.creating = Some((name.clone(), tx.clock()));
    notes.selected = Some(name);
}

/// The new name of the note, or why it cannot be that.
pub fn renamed(app: &Snowkite) -> Result<Option<String>, String> {
    let notes = &app.board.notes;
    if js::trim(&notes.new_name.text).is_empty() {
        return Ok(None);
    }
    let words = &t().board;
    let Some(name) = note_file_name(&notes.new_name.text) else { return Err(words.bad_name.to_owned()) };
    if notes.selected.as_ref() != Some(&name) && is_there(app, &name) { Err((words.taken)(note_title(&name))) } else { Ok(Some(name)) }
}

pub fn rename(app: &mut Snowkite, tx: &mut Tx) {
    let Ok(Some(name)) = renamed(app) else { return };
    if app.board.notes.selected.as_ref() == Some(&name) {
        app.board.notes.renaming = false;
    } else {
        change(app, Some(name), tx);
    }
}

/// Renames the note, or deletes it. What waited is saved first, then nothing more is saved to it.
pub fn change(app: &mut Snowkite, to: Option<String>, tx: &mut Tx) {
    let Some(from) = app.board.notes.selected.clone() else { return };
    let message = match &to {
        Some(to) => ClientMessage::RenameNote { name: from.clone(), new_name: to.clone() },
        None => ClientMessage::DeleteNote { name: from.clone() },
    };
    if live(app) {
        leave(app, tx);
    }
    // not sent, and said: the note is as it was
    if !app.act(tx, |desk| desk.send(&message)) {
        return;
    }
    let notes = &mut app.board.notes;
    (notes.loaded, notes.save, notes.conflict) = (None, None, None);
    (notes.editing, notes.renaming, notes.confirming) = (false, false, false);
    notes.changing = Some(Pending { from, to, at: tx.clock() });
}

/// The folder was listed: the first note opens by itself, also in the place of one that is gone; one that changed is
/// read again; a renamed one opens under its new name.
pub fn listed(app: &mut Snowkite, tx: &mut Tx) {
    let now = tx.clock();
    for left in app.board.notes.left.values_mut().filter(|left| left.sent.is_some()) {
        left.listed += 1;
        if left.listed > 1 {
            left.maybe = left.sent.take();
        }
    }
    if let Some(pending) = app.board.notes.changing.take() {
        let renamed = pending.to.as_ref().filter(|to| is_there(app, to)).cloned();
        let gone = !is_there(app, &pending.from);
        if gone
            && let Some(left) = app.board.notes.left.remove(&pending.from)
            && let Some(to) = &renamed
        {
            app.board.notes.left.insert(to.clone(), left);
        }
        if !app.board.notes.open {
            return;
        }
        if let Some(to) = renamed {
            choose(app, &to, tx);
            return;
        }
        if !gone {
            if now - pending.at > CHANGE_TIMEOUT {
                choose(app, &pending.from, tx);
            } else {
                app.board.notes.changing = Some(pending);
            }
            return;
        }
    }
    if !app.board.notes.open {
        return;
    }
    let files = files(app).to_vec();
    let notes = &mut app.board.notes;
    if notes.known != files && !js::trim(&notes.query.text).is_empty() {
        notes.search_at = Some(now + SEARCH_DELAY);
    }
    notes.known = files;
    let selected = notes.selected.clone();
    let found = notes.known.iter().find(|file| Some(&file.name) == selected.as_ref()).cloned();
    let Some(file) = found else {
        if notes.creating.as_ref().is_some_and(|(_, at)| now - at <= CHANGE_TIMEOUT) {
            return;
        }
        notes.creating = None;
        match in_list_order(app).first().map(|file| file.name.clone()) {
            Some(first) => choose(app, &first, tx),
            None => {
                leave(app, tx);
                let notes = &mut app.board.notes;
                (notes.selected, notes.shown, notes.loaded, notes.save, notes.editing) = (None, None, None, None, false);
            }
        }
        return;
    };
    let changed = notes.loaded.as_ref().is_some_and(|loaded| loaded.mtime != file.mtime) && !notes.waits();
    if changed || !notes.is_loaded(&file.name) {
        read(app, &file.name);
    }
}

/// The server sent a note: read, saved, or not saved since it changed meanwhile.
pub fn answered(app: &mut Snowkite, note: Note, outcome: &NoteOutcome, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    let chosen = notes.open && notes.selected.as_ref() == Some(&note.name);
    if notes.creating.take_if(|(name, _)| *name == note.name).is_some() {
        if chosen {
            let made = *outcome == NoteOutcome::Saved;
            show(app, note);
            if made {
                app.board.notes.editing = true;
                let end = app.board.notes.text.text.len();
                app.board.notes.text.set_selection(end, end);
                tx.focus_when_shown("board-editor", false);
            }
        }
        return;
    }
    match outcome {
        NoteOutcome::Read => {
            if chosen && !(notes.is_loaded(&note.name) && notes.waits()) {
                show(app, note);
            }
        }
        NoteOutcome::Saved => saved(app, &note),
        _ => refused(app, note, tx),
    }
}

/// The disk holds `note`, which this window wrote.
fn saved(app: &mut Snowkite, note: &Note) {
    let notes = &mut app.board.notes;
    if let Some(loaded) = notes.loaded.as_mut().filter(|loaded| loaded.name == note.name) {
        note.version.clone_into(&mut loaded.version);
        loaded.mtime = note.mtime;
    }
    let Some(left) = notes.left.get_mut(&note.name) else { return };
    if left.text == note.text {
        notes.left.remove(&note.name);
        return;
    }
    note.version.clone_into(&mut left.version);
    (left.sent, left.maybe) = (None, None);
    push(app, &note.name);
}

fn refused(app: &mut Snowkite, note: Note, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    let Some(left) = notes.left.get_mut(&note.name) else { return };
    // written by this window before the connection was lost
    if left.text == note.text || left.maybe.as_ref() == Some(&note.text) {
        saved(app, &note);
        return;
    }
    (left.sent, left.held) = (None, true);
    if notes.open && notes.selected.as_ref() == Some(&note.name) && notes.is_loaded(&note.name) {
        notes.editing = true;
        notes.conflict = Some(note);
    } else {
        say(app, &note.name, t().session.explorer.conflict, tx);
    }
}

pub fn searched(app: &mut Snowkite, tx: &mut Tx) {
    let notes = &mut app.board.notes;
    notes.search_at = (!js::trim(&notes.query.text).is_empty()).then(|| tx.clock() + SEARCH_DELAY);
    if let Some(at) = notes.search_at {
        tx.wake_at(at);
    }
}

pub fn star(app: &mut Snowkite, name: &str, tx: &mut Tx) {
    let mut all = favorites(app).to_vec();
    if all.iter().any(|each| each == name) {
        all.retain(|each| each != name);
    } else {
        all.push(name.to_owned());
    }
    let preferences = Box::new(Preferences { favorite_notes: Some(all), ..Preferences::default() });
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
}

pub fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
    if !app.board.notes.open {
        return false;
    }
    let clock = tx.clock();
    let mut changed = app.board.notes.copied.poll(now);
    if clock >= app.board.notes.list_at {
        app.board.notes.list_at = clock + LIST_EVERY;
        if tx.window_visible() {
            quietly(app, ClientMessage::Notes);
        }
    }
    tx.wake_at(app.board.notes.list_at);
    if app.board.notes.search_at.take_if(|at| clock >= *at).is_some() {
        let query = app.board.notes.query.text.clone();
        quietly(app, ClientMessage::SearchNotes { query });
    }
    if app.board.notes.conflict.is_none()
        && let Some(mut save) = app.board.notes.save.take()
    {
        let text = app.board.notes.text.text.clone();
        changed |= save.poll(&text, tx, |text| saving(app, text));
        app.board.notes.save = Some(save);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// names notes the way the server checks them
    #[test]
    fn names_notes_the_way_the_server_checks_them() {
        assert_eq!(note_file_name(" meadow ").as_deref(), Some("meadow.md"));
        assert_eq!(note_file_name("Daily Thai.md").as_deref(), Some("Daily Thai.md"));
        for title in ["", "../x", "a/b", ".hidden", "é", &"a".repeat(97)] {
            assert_eq!(note_file_name(title), None, "{title}");
        }
        assert_eq!(note_title("atlas.md"), "atlas");
    }

    /// finds text case and accents aside, at its offsets in the text
    #[test]
    fn finds_text_case_and_accents_aside_at_its_place_in_the_text() {
        let text = "Sécurité du serveur : SECURITE";
        let found: Vec<&str> = find_in_note(text, "securite").into_iter().map(|range| &text[range]).collect();
        assert_eq!(found, ["Sécurité", "SECURITE"]);
        let text = "Cafe\u{301} noir";
        assert_eq!(find_in_note(text, "café").into_iter().map(|range| &text[range]).collect::<Vec<_>>(), ["Cafe\u{301}"]);
        assert!(find_in_note("abc", "  ").is_empty());
    }
}
