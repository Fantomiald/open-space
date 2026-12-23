//! The diff: what a session changed, file by file, on the diff view of Rune's kit, with the comments left on its
//! lines.

use std::collections::{HashMap, HashSet};

use atrium_core::Part;
use atrium_core::state::thread::diff::{Changes as Answer, Comments, FileChange, LineComment, LineSide, Status, changes_message, line_key, row_target, rows, session_path};
use atrium_core::state::{Change, desk, store};
use rune::tok::{self, type_};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, auto_grow, col, row, text, text_input};
use rune_kit::Kit;
use rune_kit::diff::{Annotation, DiffLabel, DiffState, DiffView, FileDiff, FileStatus, LineRange, LineRef, Side, parse};
use serde_json::json;

use crate::{Atrium, Panel, Place};

/// Past this many files they start closed, as on the page.
const OPEN_AT_MOST: usize = 3;

#[derive(Default)]
pub struct Changes {
    view: DiffState,
    /// of the session shown: none until the server answered
    changes: Option<Answer>,
    /// the session whose changes were asked and have not come yet
    asked: Option<String>,
    /// the keys of the lines the changes hold
    lines: HashSet<String>,
    // ponytail: in memory, so they end with the window; the state's saved preferences take them when they are written
    comments: Comments,
    /// the one field open
    editing: Option<Editing>,
}

/// The field of a comment: the line it is on (its text is the field's) and what is typed.
struct Editing {
    target: LineComment,
    edit: TextEdit,
}

/// The file as Rune's view draws it. The patch goes under made up names, so that git's quoting of a real one does not
/// matter; the real one is put back after.
fn file_diff(change: &FileChange) -> FileDiff {
    // an escape would be read as a terminal's colour and taken out: the file holds it, so it is shown
    let patch = format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n{}", change.patch.replace('\u{1b}', "␛"));
    // one `diff --git` line is one file
    let mut file = parse(&patch).swap_remove(0);
    file.old_path = (change.status != Status::Added).then(|| change.path.clone());
    file.new_path = (change.status != Status::Deleted).then(|| change.path.clone());
    file.status = match change.status {
        Status::Added => FileStatus::Added,
        Status::Deleted => FileStatus::Deleted,
        Status::Modified | Status::Outside => FileStatus::Modified,
    };
    file.binary = change.binary;
    file
}

/// Asks the server for the changes of the session shown.
fn ask(app: &mut Atrium) {
    let Some(session) = app.state.opened().map(str::to_owned) else { return };
    // not sent when the server is not there: asked again when it is back
    app.outbox.send(&json!({ "t": "changes", "sessionId": session }));
    app.changes.asked = Some(session);
}

/// The keys of the lines of a file's diff, with the side and number of each.
fn targets(file: &FileChange) -> impl Iterator<Item = (String, LineSide, u32)> {
    rows(&file.patch).into_iter().filter_map(|row| row_target(&row)).map(|(side, line)| (line_key(&file.path, side, line), side, line))
}

fn comments_on<'a>(app: &'a Atrium, path: &'a str) -> impl Iterator<Item = &'a LineComment> {
    app.changes.comments.of(app.state.opened().unwrap_or_default()).iter().filter(move |comment| comment.path == path)
}

/// Puts the answer on screen. What was open or closed stays so.
fn show(app: &mut Atrium, changes: Answer) {
    let closed: HashMap<String, bool> = app.changes.view.files().iter().enumerate().map(|(index, file)| (file.path().to_owned(), app.changes.view.collapsed(index))).collect();
    let lines: HashSet<String> = changes.files.iter().flat_map(targets).map(|(key, ..)| key).collect();
    // the line of the field has left the diff: what was typed is kept
    if app.changes.editing.as_ref().is_some_and(|editing| app.changes.lines.contains(&editing.target.key()) && !lines.contains(&editing.target.key())) {
        close_field(app);
    }
    let many = changes.files.len() > OPEN_AT_MOST;
    let collapsed: Vec<bool> = changes.files.iter().map(|file| closed.get(&file.path).copied().unwrap_or_else(|| many && comments_on(app, &file.path).next().is_none())).collect();
    let diff = &mut app.changes;
    diff.view.set_files(changes.files.iter().map(file_diff).collect());
    for (index, closed) in collapsed.into_iter().enumerate() {
        diff.view.set_collapsed(index, closed);
    }
    diff.lines = lines;
    diff.changes = Some(changes);
    diff.asked = None;
    annotate(app);
}

fn side(side: LineSide) -> Side {
    match side {
        LineSide::Old => Side::Old,
        LineSide::New => Side::New,
    }
}

fn line_side(side: Side) -> LineSide {
    match side {
        Side::Old => LineSide::Old,
        Side::New => LineSide::New,
    }
}

/// Puts under their lines the comments, the field, and under a cut diff that it is cut.
fn annotate(app: &mut Atrium) {
    let Some(changes) = &app.changes.changes else { return };
    let editing = app.changes.editing.as_ref().map(|editing| editing.target.key());
    let commented: HashSet<String> = app.changes.comments.of(app.state.opened().unwrap_or_default()).iter().map(LineComment::key).collect();
    let mut notes = Vec::new();
    for (index, file) in changes.files.iter().enumerate() {
        let mut last = None;
        for (key, on, line) in targets(file) {
            let at = LineRef::new(side(on), line);
            if commented.contains(&key) || editing.as_ref() == Some(&key) {
                notes.push(Annotation::new(index, at, format!("{index}-{line}-{}", if on == LineSide::Old { "old" } else { "new" })));
            }
            last = Some(at);
        }
        if let Some(at) = last.filter(|_| file.truncated) {
            notes.push(Annotation::new(index, at, format!("cut-{index}")));
        }
    }
    app.changes.view.set_annotations(notes);
}

/// The field closes on its own: what was typed is kept.
fn close_field(app: &mut Atrium) {
    app.changes.comments.keep_draft();
    app.changes.editing = None;
}

/// Opens the field of a line, with what its comment says.
fn open_field(app: &mut Atrium, mut target: LineComment, tx: &mut Tx) {
    let key = target.key();
    if app.changes.editing.as_ref().is_none_or(|editing| editing.target.key() != key) {
        close_field(app);
        target.text = comments_on(app, &target.path).find(|comment| comment.key() == key).map(|comment| comment.text.clone()).unwrap_or_default();
        let edit = TextEdit::new(target.text.clone());
        app.changes.editing = Some(Editing { target, edit });
        annotate(app);
    }
    tx.focus("comment", false);
}

/// The "+" of a line, or Enter on it: the last of the lines it stands for.
fn comment_on(app: &mut Atrium, lines: LineRange, tx: &mut Tx) {
    let Some(file) = app.changes.changes.as_ref().and_then(|changes| changes.files.get(lines.file)) else { return };
    let at = (line_side(lines.end.side), lines.end.line);
    let Some(code) = rows(&file.patch).into_iter().find(|row| row_target(row) == Some(at)).map(|row| row.text) else { return };
    let target = LineComment { path: file.path.clone(), side: at.0, line: at.1, code, text: String::new() };
    open_field(app, target, tx);
}

fn typed(app: &mut Atrium, _: &mut Tx) {
    let Some(session) = app.state.opened() else { return };
    if let Some(editing) = &app.changes.editing {
        app.changes.comments.type_in(session, LineComment { text: editing.edit.text.clone(), ..editing.target.clone() });
    }
}

/// Keeps what the field says: nothing, and the line has no comment.
fn keep(app: &mut Atrium) {
    let (Some(session), Some(editing)) = (app.state.opened(), app.changes.editing.take()) else { return };
    app.changes.comments.drop_draft();
    app.changes.comments.put(session, LineComment { text: editing.edit.text.to_string(), ..editing.target });
    annotate(app);
}

fn cancel(app: &mut Atrium) {
    app.changes.comments.drop_draft();
    app.changes.editing = None;
    annotate(app);
}

fn remove(app: &mut Atrium, key: &str) {
    let Some(session) = app.state.opened() else { return };
    app.changes.comments.remove(session, key);
    annotate(app);
}

/// Enter keeps the comment (Shift+Enter makes a line), Escape gives it up.
fn field_key(app: &mut Atrium, event: &KeyEvent, _: &mut Tx) -> bool {
    // during a composition, Enter and Escape are its own
    if app.changes.editing.as_ref().is_none_or(|editing| editing.edit.preedit().is_some()) {
        return false;
    }
    match event.key {
        Key::Enter if !event.mods.shift => keep(app),
        Key::Escape => cancel(app),
        _ => return false,
    }
    true
}

/// The folder of the session shown.
fn cwd(app: &Atrium) -> &str {
    let opened = app.state.opened();
    app.state.sessions().iter().find(|session| Some(session.id.as_str()) == opened).and_then(|session| session.rest.get("cwd")?.as_str()).unwrap_or_default()
}

/// A path from the session's folder when it is inside it, from the home otherwise: its folder and its name.
fn shown_path(path: &str, cwd: &str) -> (String, String) {
    let mut shown = session_path(path, cwd);
    for homes in ["/Users/", "/home/"] {
        if let Some((_, inside)) = shown.strip_prefix(homes).and_then(|rest| rest.split_once('/')) {
            shown = format!("~/{inside}");
        }
    }
    let name = shown.rfind('/').map_or(0, |at| at + 1);
    let file = shown.split_off(name);
    (shown, file)
}

fn status_words(status: Status) -> (&'static str, &'static str) {
    match status {
        Status::Modified => ("M", "modified"),
        Status::Added => ("A", "new"),
        Status::Deleted => ("D", "deleted"),
        Status::Outside => ("?", "outside git"),
    }
}

fn counts(added: u64, removed: u64) -> String {
    format!("{added} lines added, {removed} removed")
}

/// The line of a file above its diff: pressed, it opens or closes it.
fn header(app: &Atrium, index: usize, closed: bool, dark: bool) -> El {
    let t = tok::theme(dark);
    let kit = Kit::neutral(dark);
    let Some(file) = app.changes.changes.as_ref().and_then(|changes| changes.files.get(index)) else { return row() };
    let (folder, name) = shown_path(&file.path, cwd(app));
    let (letter, status) = status_words(file.status);
    let counted = file.status != Status::Outside && !file.binary;
    let mut label = format!("{folder}{name}, {status}");
    if counted {
        label += &format!(", {}", counts(file.added, file.removed));
    }
    let commented = comments_on(app, &file.path).count();
    let comments = match commented {
        1 => "1 comment".to_owned(),
        more => format!("{more} comments"),
    };
    if commented > 0 {
        label += &format!(", {comments}");
    }
    let color = match file.status {
        Status::Added => kit.c.success.fg,
        Status::Deleted => kit.c.danger.fg,
        Status::Modified | Status::Outside => t.text_secondary,
    };
    let small = |words: String| text(words).font(type_::LABEL).a11y_hidden();
    let mut line = row()
        .key(format!("file-{index}"))
        .role("button")
        .label(label)
        .expanded(!closed)
        .focusable(true)
        .w_full()
        .h_full()
        .px(10.0)
        .gap(8.0)
        .items_center()
        // held at the top while its lines scroll under it
        .fill(kit.c.layer_01)
        .on_press(move |app: &mut Atrium, tx: &mut Tx| {
            let closed = app.changes.view.collapsed(index);
            app.changes.view.set_collapsed(index, !closed);
            if !closed {
                // pressed on the header held at the top: the view goes back to the file it closed
                app.changes.view.scroll_to_file(index, tx);
            }
        })
        .child(small(if closed { "▸" } else { "▾" }.into()).color(t.text_secondary))
        .child(small(letter.into()).color(color))
        .child(row().min_w(0.0).shrink().child(small(folder).color(t.text_secondary).truncate_head().min_w(0.0).shrink()).child(small(name).color(t.text)))
        .child(row().grow(1.0));
    if commented > 0 {
        line = line.child(small(comments).color(kit.c.info.icon));
    }
    if counted {
        line = line.child(small(format!("+{}", file.added)).color(kit.c.success.fg)).child(small(format!("−{}", file.removed)).color(kit.c.danger.fg));
    }
    line
}

/// What a row of words says, to a screen reader too.
fn note(words: impl Into<String>, dark: bool) -> El {
    let words = words.into();
    let t = tok::theme(dark);
    row().w_full().px(12.0).py(6.0).role("note").label(words.clone()).child(text(words).font(type_::LABEL).color(t.text_secondary).wrap().a11y_hidden())
}

/// A file with no line to show: why.
fn no_lines(app: &Atrium, index: usize, dark: bool) -> El {
    let Some(file) = app.changes.changes.as_ref().and_then(|changes| changes.files.get(index)) else { return row() };
    let why = match file.status {
        Status::Outside => "Not in a git repository: no diff to show.",
        _ if file.binary => "Binary file.",
        _ if file.truncated => "Diff too long to show here.",
        Status::Added | Status::Deleted => "Empty file.",
        Status::Modified => "No changes to show.",
    };
    note(why, dark).key(format!("note-{index}"))
}

fn button(key: &'static str, label: &'static str, dark: bool, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let t = tok::theme(dark);
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .on_press(press)
        .child(text(label).font(type_::LABEL).color(t.text_secondary).a11y_hidden())
}

/// "line 4", or "old line 4" for a removed one.
fn line_label(on: LineSide, line: u32) -> String {
    match on {
        LineSide::Old => format!("old line {line}"),
        LineSide::New => format!("line {line}"),
    }
}

/// A pending comment, or the field to write it. `target`: its line; `place`: what says which one.
fn card(app: &Atrium, target: &LineComment, place: String, dark: bool) -> El {
    let t = tok::theme(dark);
    let key = target.key();
    let small = |words: String| text(words).font(type_::LABEL);
    let mut head = row()
        .key("head")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(small("You".into()).color(t.text))
        .child(small(format!("{place} · pending")).color(t.text_secondary))
        .child(row().grow(1.0));
    let mut card = col().key(format!("card-{key}")).w_full().px(12.0).py(8.0).gap(6.0).fill(t.separator);
    if let Some(editing) = app.changes.editing.as_ref().filter(|editing| editing.target.key() == key) {
        let label = format!("Comment on {}", line_label(target.side, target.line));
        let field = text_input(&editing.edit, type_::BODY)
            .key("comment")
            .label(label)
            .placeholder("What the session should look at here…", t.text_secondary)
            .w_full()
            .on_edit_opt(|app: &mut Atrium| app.changes.editing.as_mut().map(|editing| &mut editing.edit))
            .on_input_change(typed);
        let buttons =
            row()
                .key("buttons")
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(button("cancel", "Cancel", dark, |app, _| cancel(app)))
                .child(button("keep", "Keep", dark, |app, _| keep(app)));
        card = card.child(head).child(col().key("field").w_full().px(8.0).py(6.0).radius(8.0).fill(t.bg).on_key_preview(field_key).child(auto_grow(field, 2, 8))).child(buttons);
    } else {
        let edited = target.clone();
        let removed = key.clone();
        head = head
            .child(button("edit", "Edit", dark, move |app, tx| open_field(app, edited.clone(), tx)))
            .child(button("remove", "Remove", dark, move |app, _| remove(app, &removed)));
        let words = comments_on(app, &target.path).find(|comment| comment.key() == key).map(|comment| comment.text.clone()).unwrap_or_default();
        card = card
            .child(head)
            .child(col().key("words").w_full().role("note").label(words.clone()).child(text(words).font(type_::BODY).color(t.text).selectable(true).wrap().wrap_anywhere()));
    }
    card
}

/// What is under a line: its comment or field, or that the diff stops there.
fn annotation(app: &Atrium, note_: &Annotation, dark: bool) -> El {
    let Some(file) = app.changes.changes.as_ref().and_then(|changes| changes.files.get(note_.file)) else { return col() };
    if note_.id.starts_with("cut") {
        return note("The rest of the diff is cut: too long.", dark);
    }
    let (on, line) = (line_side(note_.at.side), note_.at.line);
    let target = LineComment { path: file.path.clone(), side: on, line, code: String::new(), text: String::new() };
    // the line as it reads now, unless the card only shows what is kept
    let code = app.changes.editing.as_ref().filter(|editing| editing.target.key() == target.key()).map(|editing| editing.target.code.clone());
    let kept = comments_on(app, &file.path).find(|comment| comment.key() == target.key()).map(|comment| comment.code.clone());
    card(app, &LineComment { code: code.or(kept).unwrap_or_default(), ..target }, line_label(on, line), dark)
}

/// The comments whose line is no longer in the diff: still pending, unless taken away.
fn left(app: &Atrium, dark: bool) -> El {
    let t = tok::theme(dark);
    let mut list = col().key("left-cards").w_full().px(12.0).gap(8.0);
    let comments = app.changes.comments.of(app.state.opened().unwrap_or_default());
    let gone: Vec<&LineComment> = comments.iter().filter(|comment| app.changes.changes.is_some() && !app.changes.lines.contains(&comment.key())).collect();
    if !gone.is_empty() {
        list = list.child(text("Comments on lines no longer in the diff").key("left-title").font(type_::LABEL).color(t.text_secondary).wrap());
    }
    for comment in gone {
        let (folder, name) = shown_path(&comment.path, cwd(app));
        list = list.child(card(app, comment, format!("{folder}{name} · {} · no longer in the diff", line_label(comment.side, comment.line)), dark));
    }
    col().key("left").w_full().max_h(220.0).scroll(ScrollSpec::default()).child(list)
}

/// The line above the files: how much changed, and reading it again.
fn summary(app: &Atrium, dark: bool) -> El {
    let t = tok::theme(dark);
    let (shown, said) = match &app.changes.changes {
        // nothing is being worked out while the server does not answer
        _ if app.changes.asked.is_some() && !app.state.gone() => ("Working out the changes…".to_owned(), "Working out the changes…".to_owned()),
        Some(changes) if !changes.files.is_empty() => {
            let files = if changes.files.len() == 1 { "1 file".to_owned() } else { format!("{} files", changes.files.len()) };
            (format!("{files} · +{} −{}", changes.added, changes.removed), format!("{files} · {}", counts(changes.added, changes.removed)))
        }
        _ => Default::default(),
    };
    let refresh = row()
        .key("refresh")
        .role("button")
        .label("Refresh")
        .focusable(true)
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .on_press(|app: &mut Atrium, _: &mut Tx| ask(app))
        .child(text("Refresh").font(type_::LABEL).color(t.text_secondary).a11y_hidden());
    row()
        .key("summary")
        .w_full()
        .h(36.0)
        .px(12.0)
        .items_center()
        .child(col().key("summary-words").grow(1.0).role("status").label(said).child(text(shown).font(type_::LABEL).color(t.text_secondary).a11y_hidden()))
        .child(refresh)
}

/// The files and their lines, or why there are none.
fn body(app: &Atrium, _: &mut Cx<Atrium>) -> El {
    let dark = !app.look.theme.light;
    let area = col().key("body").w_full().grow(1.0).min_h(0.0);
    let empty = match &app.changes.changes {
        _ if app.state.opened().is_none() => Some("No session."),
        None => Some(""),
        Some(changes) if changes.files.is_empty() && changes.touched == 0 => Some("No file written yet. Only files written with its edit tools are tracked."),
        Some(changes) if changes.files.is_empty() => Some("Everything it wrote is already committed, or back as it was."),
        Some(_) => None,
    };
    if let Some(why) = empty {
        return area.child(if why.is_empty() { col() } else { note(why, dark) });
    }
    let view = DiffView::new(|app: &Atrium| &app.changes.view, |app: &mut Atrium| &mut app.changes.view)
        .key("diff-files")
        .focusable(true)
        .scroll_bar(true)
        .file_header(move |app: &Atrium, index, closed| header(app, index, closed, dark))
        .file_note(move |app: &Atrium, index| no_lines(app, index, dark))
        .annotation(move |app: &Atrium, note_| annotation(app, note_, dark))
        .on_comment(comment_on)
        // the header's own name: the status and the server's counts are on the line in it
        .labels(|label| match label {
            DiffLabel::FileSummary { path, .. } => Some(path.to_owned()),
            _ => None,
        })
        .build(app, &Kit::neutral(dark));
    area.child(view)
}

/// What is said under the files: what is not shown, and why.
fn footer(app: &Atrium, dark: bool) -> El {
    let mut footer = col().key("footer").w_full();
    let Some(changes) = app.changes.changes.as_ref().filter(|changes| !changes.files.is_empty()) else { return footer };
    let settled = changes.touched.saturating_sub(changes.files.len() as u64);
    if settled > 0 {
        footer = footer.child(note(
            if settled == 1 {
                "One more file it wrote is already committed or unchanged.".to_owned()
            } else {
                format!("{settled} more files it wrote are already committed or unchanged.")
            },
            dark,
        ));
    }
    footer.child(note("Only files written with its edit tools are tracked, not those changed by a command.", dark))
}

impl Place for Changes {
    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        if app.part != Some(Part::Diff) {
            return;
        }
        match change {
            Change::Desk(desk::Change::Shown) => {
                // another session: the comments stay with theirs
                close_field(app);
                let comments = std::mem::take(&mut app.changes.comments);
                app.changes = Changes { comments, ..Changes::default() };
                ask(app);
            }
            // the server is back: what it last said may be old
            Change::Store(store::Change::Server) if !app.state.gone() => ask(app),
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        match changes_message(message) {
            Some((session, changes)) if app.part == Some(Part::Diff) && app.state.opened() == Some(&session) => show(app, changes),
            _ => {}
        }
    }
}

impl Panel for Changes {
    // ponytail: one diff at a time, the focused session's; a map by session when two are read side by side
    fn of(app: &Atrium, _: &str, cx: &mut Cx<Atrium>) -> El {
        let dark = !app.look.theme.light;
        // the same elements around the files whatever there is to say: a list that moved in the tree would be a new one
        col()
            .key("diff")
            .role("region")
            .label("Changes")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(summary(app, dark))
            .child(body(app, cx))
            .child(left(app, dark))
            .child(footer(app, dark))
    }
}

/// The short diff of one edit, as the conversation and a permission question show it.
pub fn short(_: &Atrium, _path: &str, _before: &str, _after: &str, _: &mut Cx<Atrium>) -> El {
    col()
}

/// Lines added and removed, in two colours.
pub fn line_counts(_added: u64, _removed: u64, _: &mut Cx<Atrium>) -> El {
    col()
}

#[cfg(test)]
mod tests {
    use super::file_diff;
    use crate::{Atrium, app};
    use atrium_core::Part;
    use atrium_core::net::link::{self, Link, News};
    use atrium_core::protocol;
    use atrium_core::state::thread::diff::{Kind, changes_message, rows};
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    use rune_kit::diff::LineKind;
    use serde_json::{Value, json};
    use std::time::Instant;

    type Window = Runtime<Atrium>;

    fn draw(rt: &mut Window) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt.settle_all();
        rt.frame(1.0 / 60.0);
    }

    fn hears(rt: &mut Window, news: News) {
        rt.update(|app, tx| app.hear(news, tx));
        draw(rt);
    }

    fn said(rt: &mut Window, message: Value) {
        hears(rt, News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message"))));
    }

    fn hello(rt: &mut Window) {
        said(rt, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait", "cwd": "/w" }] }));
    }

    /// The part alone, on session "a" whose folder is /w.
    fn window() -> Window {
        let (outbox, _) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_, news) = unbounded();
        let mut rt = app(Atrium::new(outbox, news, None, Some(Part::Diff))).headless_runtime((1000., 800.), Env { system_dark: true, scale: 1.0 });
        rt.set_wheel_glide(false);
        rt.frame(0.0);
        hello(&mut rt);
        rt
    }

    fn file(path: &str, status: &str, added: u64, removed: u64, patch: &str) -> Value {
        json!({ "path": path, "status": status, "added": added, "removed": removed, "patch": patch })
    }

    fn answer(rt: &mut Window, files: Vec<Value>) {
        let (added, removed): (u64, u64) = files.iter().fold((0, 0), |(a, r), file| (a + file["added"].as_u64().unwrap(), r + file["removed"].as_u64().unwrap()));
        let touched = files.len();
        hears(rt, News::Other(json!({ "t": "changes", "sessionId": "a", "changes": { "files": files, "added": added, "removed": removed, "touched": touched } }).to_string()));
    }

    fn tree(rt: &mut Window) -> String {
        rt.accessibility_json().to_string()
    }

    #[track_caller]
    fn says(rt: &mut Window, words: &str) {
        let tree = tree(rt);
        assert!(tree.contains(words), "{words:?} is not said: {tree}");
    }

    #[track_caller]
    fn silent(rt: &mut Window, words: &str) {
        let tree = tree(rt);
        assert!(!tree.contains(words), "{words:?} is said: {tree}");
    }

    const BILLING: &str =
        "@@ -2,3 +2,3 @@ export function total\n   let sum = 0;\n-  sum += item.price;\n+  sum += item.price * item.quantity;\n@@ -40 +40 @@\n export const VAT = 0.2;\n";

    fn billing() -> Value {
        file("/w/shop/billing.ts", "modified", 1, 1, BILLING)
    }

    #[test]
    fn it_says_the_changes_are_being_worked_out_until_the_server_answers() {
        let mut rt = window();
        assert_eq!(rt.state.changes.asked.as_deref(), Some("a"));
        says(&mut rt, "Working out the changes…");
        answer(&mut rt, vec![billing()]);
        silent(&mut rt, "Working out the changes…");
        assert_eq!(rt.state.changes.asked, None);
    }

    #[test]
    fn a_file_is_shown_with_its_counts_and_each_line_said_added_removed_or_unchanged() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        says(&mut rt, "1 file · 1 lines added, 1 removed");
        says(&mut rt, "shop/billing.ts, modified, 1 lines added, 1 removed");
        says(&mut rt, "unchanged line 2:   let sum = 0;");
        says(&mut rt, "removed line 3:   sum += item.price;");
        says(&mut rt, "added line 3:   sum += item.price * item.quantity;");
        says(&mut rt, "unchanged line 40: export const VAT = 0.2;");
        // the folded context, with nothing to press that would do nothing
        says(&mut rt, "36 unchanged lines, then @@ -40 +40 @@");
        silent(&mut rt, "more lines");
        silent(&mut rt, "hidden lines");
    }

    #[test]
    fn what_has_no_diff_says_why_and_a_cut_one_says_it_is_cut() {
        let mut rt = window();
        let mut binary = file("/w/logo.png", "modified", 0, 0, "");
        binary["binary"] = json!(true);
        answer(&mut rt, vec![file("/elsewhere/notes.txt", "outside", 0, 0, ""), binary]);
        says(&mut rt, "Not in a git repository: no diff to show.");
        says(&mut rt, "Binary file.");
        says(&mut rt, "/elsewhere/notes.txt, outside git");
        silent(&mut rt, "logo.png, modified, ");

        let mut long = file("/w/long.sql", "added", 9000, 0, "");
        long["truncated"] = json!(true);
        let mut cut = file("/w/cut.txt", "added", 9000, 0, "@@ -0,0 +1,9000 @@\n+one\n+two\n");
        cut["truncated"] = json!(true);
        answer(&mut rt, vec![long, cut]);
        says(&mut rt, "Diff too long to show here.");
        says(&mut rt, "added line 2: two");
        says(&mut rt, "The rest of the diff is cut: too long.");
        // the server's count, not that of the lines sent
        says(&mut rt, "cut.txt, new, 9000 lines added, 0 removed");
    }

    #[test]
    fn more_than_three_files_start_closed_and_one_opens_when_pressed() {
        let mut rt = window();
        let files = |names: &[&str]| names.iter().map(|name| file(&format!("/w/{name}"), "added", 1, 0, "@@ -0,0 +1 @@\n+in here\n")).collect();
        answer(&mut rt, files(&["a", "b", "c"]));
        says(&mut rt, "added line 1: in here");
        answer(&mut rt, files(&["d", "e", "f", "g"]));
        silent(&mut rt, "added line 1: in here");
        rt.click("file-0");
        draw(&mut rt);
        says(&mut rt, "added line 1: in here");
        // and stays open when the changes are read again
        answer(&mut rt, files(&["d", "e", "f", "g"]));
        says(&mut rt, "added line 1: in here");
    }

    #[test]
    fn nothing_written_and_everything_committed_are_told_apart() {
        let mut rt = window();
        answer(&mut rt, vec![]);
        says(&mut rt, "No file written yet. Only files written with its edit tools are tracked.");
        hears(&mut rt, News::Other(json!({ "t": "changes", "sessionId": "a", "changes": { "files": [], "added": 0, "removed": 0, "touched": 2 } }).to_string()));
        says(&mut rt, "Everything it wrote is already committed, or back as it was.");
    }

    #[test]
    fn the_answer_for_another_session_is_not_shown() {
        let mut rt = window();
        hears(&mut rt, News::Other(json!({ "t": "changes", "sessionId": "b", "changes": { "files": [billing()], "added": 1, "removed": 1, "touched": 1 } }).to_string()));
        silent(&mut rt, "billing.ts");
        says(&mut rt, "Working out the changes…");
    }

    #[test]
    fn the_server_gone_and_back_is_asked_again() {
        let mut rt = window();
        hears(&mut rt, News::Gone);
        says(&mut rt, "The Atrium server is gone. Trying again.");
        silent(&mut rt, "Working out the changes…");
        rt.state.changes.asked = None;
        hello(&mut rt);
        assert_eq!(rt.state.changes.asked.as_deref(), Some("a"));
        says(&mut rt, "Working out the changes…");
    }

    /// The window shows the rows the page shows: the same lines, numbers and text.
    #[test]
    fn the_lines_drawn_are_those_of_the_page() {
        let patch = "@@ -1,4 +1,4 @@ top\n--- a heading\n+++ a title\n \u{1b}[31mred\n same\r\n-end\n\\ No newline at end of file\n+end.\n@@ -9 +9 @@\n-x\n+y\n";
        let (_, changes) = changes_message(
            &json!({ "t": "changes", "sessionId": "a", "changes": { "files": [file("/w/a b\"c.md", "modified", 4, 3, patch)], "added": 4, "removed": 3, "touched": 1 } })
                .to_string(),
        )
        .unwrap();
        let drawn = file_diff(&changes.files[0]);
        assert_eq!(drawn.path(), "/w/a b\"c.md");
        let lines: Vec<_> = drawn
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .map(|line| {
                let kind = match line.kind {
                    LineKind::Added => Kind::Add,
                    LineKind::Removed => Kind::Remove,
                    LineKind::Context => Kind::Context,
                };
                (kind, line.old, line.new, line.text.clone())
            })
            .collect();
        let page: Vec<_> = rows(patch)
            .into_iter()
            .filter(|row| row.kind != Kind::Hunk)
            .map(|row| (row.kind, row.before, row.after, row.text.replace('\u{1b}', "␛").trim_end_matches('\r').to_owned()))
            .collect();
        assert_eq!(lines, page);
    }

    fn press(rt: &mut Window, key: Key, shift: bool) {
        rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
        draw(rt);
    }

    fn type_(rt: &mut Window, text: &str) {
        for letter in text.chars() {
            press(rt, Key::Text(letter.to_string()), false);
        }
    }

    /// The keyboard on the diff, the cursor `down` lines in, then Enter: the field of that line.
    fn comment_line(rt: &mut Window, down: usize) {
        rt.update(|_, tx| tx.focus("diff-files", true));
        draw(rt);
        press(rt, Key::Home, false);
        for _ in 0..down {
            press(rt, Key::Down, false);
        }
        press(rt, Key::Enter, false);
    }

    fn click(rt: &mut Window, key: &str) {
        rt.click(key);
        draw(rt);
    }

    fn pending(rt: &Window) -> Vec<(u32, &str)> {
        rt.state.changes.comments.of("a").iter().map(|comment| (comment.line, comment.text.as_str())).collect()
    }

    #[test]
    fn a_comment_is_written_on_a_line_kept_edited_and_removed() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 1);
        says(&mut rt, "Comment on old line 3");
        type_(&mut rt, "why?");
        press(&mut rt, Key::Enter, false);
        silent(&mut rt, "Comment on old line 3");
        says(&mut rt, "old line 3 · pending");
        says(&mut rt, "why?");
        says(&mut rt, "billing.ts, modified, 1 lines added, 1 removed, 1 comment");
        assert_eq!(pending(&rt), [(3, "why?")]);
        assert_eq!(rt.state.changes.comments.of("a")[0].code, "  sum += item.price;");

        click(&mut rt, "edit");
        type_(&mut rt, " really");
        press(&mut rt, Key::Enter, false);
        assert_eq!(pending(&rt), [(3, "why? really")]);

        click(&mut rt, "remove");
        silent(&mut rt, "pending");
        assert_eq!(pending(&rt), []);
    }

    #[test]
    fn shift_enter_makes_a_line_and_escape_gives_up() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 2);
        says(&mut rt, "Comment on line 3");
        type_(&mut rt, "one");
        press(&mut rt, Key::Enter, true);
        type_(&mut rt, "two");
        press(&mut rt, Key::Enter, false);
        assert_eq!(pending(&rt), [(3, "one\ntwo")]);

        click(&mut rt, "edit");
        type_(&mut rt, "three");
        press(&mut rt, Key::Escape, false);
        silent(&mut rt, "Comment on line 3");
        assert_eq!(pending(&rt), [(3, "one\ntwo")]);

        comment_line(&mut rt, 0);
        type_(&mut rt, "no");
        click(&mut rt, "cancel");
        assert_eq!(pending(&rt), [(3, "one\ntwo")]);
    }

    /// With the pointer: the line hovered, then its "+".
    #[test]
    fn the_plus_of_a_line_opens_its_field_ready_to_type() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        let [left, top, _, bottom] = place(&mut rt, "removed line 3:");
        rt.pointer_move(left + 300.0, (top + bottom) / 2.0);
        draw(&mut rt);
        // after the line numbers, where the "+" shows
        rt.pointer_down(left + 83.0, (top + bottom) / 2.0);
        rt.frame(0.08);
        rt.pointer_up(left + 83.0, (top + bottom) / 2.0);
        draw(&mut rt);
        says(&mut rt, "Comment on old line 3");
        type_(&mut rt, "by hand");
        press(&mut rt, Key::Enter, false);
        assert_eq!(pending(&rt), [(3, "by hand")]);
    }

    #[test]
    fn a_field_left_for_another_line_keeps_what_was_typed() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 1);
        type_(&mut rt, "half a tho");
        comment_line(&mut rt, 2);
        assert_eq!(pending(&rt), [(3, "half a tho")]);
        says(&mut rt, "Comment on line 3");
    }

    #[test]
    fn a_line_that_left_the_diff_keeps_its_comment_and_what_was_being_typed() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 1);
        type_(&mut rt, "kept");
        press(&mut rt, Key::Enter, false);
        comment_line(&mut rt, 2);
        type_(&mut rt, "typing");
        answer(&mut rt, vec![file("/w/shop/billing.ts", "modified", 1, 0, "@@ -90 +90 @@\n+new\n")]);
        silent(&mut rt, "Comment on line 3");
        says(&mut rt, "Comments on lines no longer in the diff");
        says(&mut rt, "shop/billing.ts · old line 3 · no longer in the diff");
        says(&mut rt, "shop/billing.ts · line 3 · no longer in the diff");
        says(&mut rt, "typing");
        // and can still be changed there
        click(&mut rt, "edit");
        type_(&mut rt, "!");
        press(&mut rt, Key::Enter, false);
        assert_eq!(pending(&rt), [(3, "kept!"), (3, "typing")]);
        // nothing at all left to show: they are still there
        answer(&mut rt, vec![]);
        says(&mut rt, "shop/billing.ts · line 3 · no longer in the diff");
    }

    #[test]
    fn what_is_typed_stays_while_the_server_is_gone_and_once_it_is_back() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 1);
        type_(&mut rt, "half");
        hears(&mut rt, News::Gone);
        type_(&mut rt, " and");
        hello(&mut rt);
        answer(&mut rt, vec![billing()]);
        type_(&mut rt, " done");
        press(&mut rt, Key::Enter, false);
        assert_eq!(pending(&rt), [(3, "half and done")]);
    }

    #[test]
    fn a_file_with_a_comment_starts_open_among_many() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        comment_line(&mut rt, 1);
        type_(&mut rt, "here");
        press(&mut rt, Key::Enter, false);
        answer(&mut rt, vec![]);
        let others = ["b", "c", "d"].map(|name| file(&format!("/w/{name}"), "added", 1, 0, "@@ -0,0 +1 @@\n+closed\n"));
        answer(&mut rt, [vec![billing()], others.to_vec()].concat());
        says(&mut rt, "removed line 3:");
        silent(&mut rt, "added line 1: closed");
    }

    /// Where the accessibility tree puts what is named `name`: left, top, right, bottom.
    fn place(rt: &mut Window, name: &str) -> [f32; 4] {
        fn walk(node: &Value, name: &str) -> Option<[f32; 4]> {
            if node["name"].as_str().is_some_and(|said| said.starts_with(name)) {
                let at = |i: usize| node["bounds"][i].as_f64().unwrap() as f32;
                return Some([at(0), at(1), at(0) + at(2), at(1) + at(3)]);
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, name))
        }
        let tree = serde_json::from_str(&tree(rt)).expect("a tree");
        walk(&tree, name).unwrap_or_else(|| panic!("{name:?} is nowhere"))
    }

    #[test]
    fn a_copy_holds_the_code_without_numbers_nor_signs() {
        let mut rt = window();
        answer(&mut rt, vec![billing()]);
        let (from, to) = (place(&mut rt, "unchanged line 2:"), place(&mut rt, "added line 3:"));
        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        // from before the first character of a line to past the end of the last one
        rt.pointer_down(from[0] + 100.0, from[1] + 10.0);
        rt.pointer_move(from[0] + 200.0, to[3] - 10.0);
        rt.pointer_move(to[2] - 4.0, to[3] - 10.0);
        rt.pointer_up(to[2] - 4.0, to[3] - 10.0);
        draw(&mut rt);
        rt.key(KeyEvent { key: Key::Command('c'), mods: Mods::CMD });
        draw(&mut rt);
        let copied = clipboard.text().expect("something copied").to_string();
        assert!(copied.contains("sum") && copied.contains("item.quantity"), "{copied:?}");
        for line in copied.lines() {
            let line = line.trim_start();
            assert!(!line.starts_with(['+', '-', '−']) && !line.starts_with(|c: char| c.is_ascii_digit()), "{copied:?}");
        }
    }

    /// Run in release: `cargo test --release -p atrium-rune`.
    #[test]
    #[cfg_attr(debug_assertions, ignore = "timed in a release build")]
    fn five_thousand_lines_open_and_scroll_without_waiting() {
        let lines: String = (0..5000).map(|i| format!("{}const value{i} = compute({i}, \"a string\") // and a comment\n", ['+', '-', ' '][i % 3])).collect();
        let patch = format!("@@ -1,3333 +1,3334 @@\n{lines}");
        let mut rt = window();
        let start = Instant::now();
        let answered = News::Other(
            json!({ "t": "changes", "sessionId": "a", "changes": { "files": [file("/w/big.ts", "modified", 1667, 1667, &patch)], "added": 1667, "removed": 1667, "touched": 1 } })
                .to_string(),
        );
        rt.update(|app, tx| app.hear(answered, tx));
        rt.frame(1.0 / 60.0);
        let opened = start.elapsed();
        assert!(rt.accessibility_json().to_string().contains("line 1: const value0"));
        let mut slowest = std::time::Duration::ZERO;
        for step in 0..600 {
            rt.wheel(500.0, 400.0, if step < 300 { -700.0 } else { 700.0 });
            let start = Instant::now();
            rt.frame(1.0 / 60.0);
            slowest = slowest.max(start.elapsed());
        }
        println!("opened in {opened:?}, slowest frame {slowest:?}");
        assert!(opened.as_millis() < 100, "opened in {opened:?}");
        assert!(slowest.as_millis() <= 50, "a frame of {slowest:?}");
    }
}
