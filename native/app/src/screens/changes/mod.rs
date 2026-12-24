//! What a session changed (`src/command/Changes.tsx`): the files it and its sub-agents wrote that differ from their last
//! commit, each with its diff, and the comments left on their lines, which wait until sent together as one message.
//! Here, what is kept of each session and what a click does; the drawing is in `view`, the comments' cards in `card`,
//! the short diff of one edit (`src/command/DiffBlock.tsx`) in `short`.

mod card;
mod short;
#[cfg(test)]
mod tests;
mod view;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use atrium_core::Part;
use atrium_core::protocol::{ClientMessage, Event, Session};
use atrium_core::rules::machines::machine_of;
use atrium_core::state::list::machines::{reach_of, window_asks};
use atrium_core::state::thread::diff::{
    Changes as Answer, Comments, DiffRow, FileChange, Kind, LineComment, LineSide, ReviewWords, changes_message, compose_review, line_key, put_comment, row_target, rows,
};
use atrium_core::state::{Change, desk, store};
use atrium_core::words::t;
use rune::{Cx, El, TextEdit, Tx, col};
use serde_json::{Map, Value, json};

use crate::screens::shared::marks::can;
use crate::{Atrium, Panel, Place};

pub use short::{counts, edit, line_counts, short};

/// Past this many files they start closed.
const OPEN_AT_MOST: usize = 3;
/// Where the comments are remembered: the page's key.
const KEPT: &str = "lineComments";

#[derive(Default)]
pub struct Changes {
    /// by session
    views: BTreeMap<String, View>,
    /// the sessions whose panel was drawn: what they changed is asked for
    drawn: RefCell<BTreeSet<String>>,
    comments: Comments,
    /// what was remembered of the comments has been read
    loaded: bool,
    /// the one field open, and its session: the line it is on
    editing: Option<(String, LineComment)>,
    /// what is typed in it
    field: TextEdit,
    /// the last comments sent, until the session is seen to have them
    sent: Option<Sent>,
    /// the short diffs shown whole
    whole: HashSet<String>,
}

/// What is shown of a session.
#[derive(Default)]
struct View {
    /// none until the server answered
    answer: Option<Answer>,
    /// of each file of the answer
    files: Vec<Lines>,
    /// what the list shows, with the key of each
    list: Vec<(String, Shown)>,
    /// the files the user opened or closed, by path
    open: HashMap<String, bool>,
    /// how far each file is scrolled to the right, by path
    across: HashMap<String, f32>,
    /// the connection and the turn it was last asked for
    asked: Option<(u64, u64)>,
}

/// The lines of a file's diff.
struct Lines {
    rows: Vec<DiffRow>,
    /// the line each stands for, none for a hunk
    keys: Vec<Option<String>>,
    /// how many digits the numbers of each side have
    digits: (usize, usize),
    /// how long the longest line is, in characters
    longest: usize,
}

/// A line of the list. The files and their rows are by place in the answer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    /// the machine away, the pull request, or why there is no file
    Top,
    File(usize),
    /// why a file has no line to show
    Note(usize),
    Row(usize, usize),
    /// the comment of a row, or its field
    Thread(usize, usize),
    /// the rest of the diff was not sent
    Cut(usize),
    /// the comments whose line is gone, what is not shown and what is left to finish
    Bottom,
}

/// Comments on their way: put back if the server goes before the session has them.
struct Sent {
    session: String,
    text: String,
    comments: Vec<LineComment>,
    back: bool,
}

impl Lines {
    fn of(file: &FileChange) -> Self {
        let rows = rows(&file.patch);
        let digits = |number: fn(&DiffRow) -> Option<u32>| rows.iter().filter(|row| row.kind != Kind::Hunk).filter_map(number).max().map_or(0, |most| most.to_string().len());
        let digits = (digits(|row| row.before), digits(|row| row.after));
        let longest = rows.iter().map(|row| columns(&row.text)).max().unwrap_or(0);
        let keys = rows.iter().map(|row| row_target(row).map(|(side, line)| line_key(&file.path, side, line))).collect();
        Self { rows, keys, digits, longest }
    }
}

/// How many cells of a fixed font a text takes: a tab goes to the next eighth, a wide character takes two.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |at, letter| match letter {
        '\t' => (at / 8 + 1) * 8,
        letter if u32::from(letter) >= 0x1100 => at + 2,
        _ => at + 1,
    })
}

/// The keys of the panel of a session: several are open side by side.
fn panel(session: &str) -> String {
    format!("changes-{session}")
}

fn session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// Whether the session can be written to from here: without it no line takes a comment.
fn commentable(app: &Atrium, id: &str) -> bool {
    session(app, id).is_some_and(|session| can(&app.state.store, "send", session.machine.as_deref()))
}

fn editing<'a>(app: &'a Atrium, id: &str) -> Option<&'a LineComment> {
    app.changes.editing.as_ref().filter(|(session, _)| session == id).map(|(_, target)| target)
}

/// What a session changed, as last said by the server: for the head of its window.
pub fn answer<'a>(app: &'a Atrium, id: &str) -> Option<&'a Answer> {
    app.changes.views.get(id)?.answer.as_ref()
}

/// Whether a file is open: as the user left it, else when there are few, and always with a comment on it.
fn is_open(app: &Atrium, id: &str, path: &str) -> bool {
    let Some(view) = app.changes.views.get(id) else { return false };
    let few = || view.files.len() <= OPEN_AT_MOST || app.changes.comments.of(id).iter().any(|comment| comment.path == path);
    editing(app, id).is_some_and(|target| target.path == path) || view.open.get(path).copied().unwrap_or_else(few)
}

/// Works out again what the list of a session shows.
fn arrange(app: &mut Atrium, id: &str) {
    let Some(view) = app.changes.views.get(id) else { return };
    let mut list = vec![("top".to_owned(), Shown::Top)];
    let on: HashSet<String> = match commentable(app, id) {
        true => app.changes.comments.of(id).iter().chain(editing(app, id)).map(LineComment::key).collect(),
        false => HashSet::new(),
    };
    for (at, (file, lines)) in view.answer.iter().flat_map(|answer| &answer.files).zip(&view.files).enumerate() {
        list.push((format!("file-{}", file.path), Shown::File(at)));
        if !is_open(app, id, &file.path) {
            continue;
        }
        if view::why_empty(file, lines).is_some() {
            list.push((format!("note-{}", file.path), Shown::Note(at)));
            continue;
        }
        for (row, key) in lines.keys.iter().enumerate() {
            let name = key.clone().unwrap_or_else(|| format!("hunk:{row}:{}", file.path));
            list.push((format!("row-{name}"), Shown::Row(at, row)));
            if on.contains(&name) {
                list.push((format!("thread-{name}"), Shown::Thread(at, row)));
            }
        }
        if file.truncated {
            list.push((format!("cut-{}", file.path), Shown::Cut(at)));
        }
    }
    list.push(("bottom".to_owned(), Shown::Bottom));
    if let Some(view) = app.changes.views.get_mut(id) {
        view.list = list;
    }
}

fn arrange_all(app: &mut Atrium) {
    for id in app.changes.views.keys().cloned().collect::<Vec<_>>() {
        arrange(app, &id);
    }
}

/// The comments whose line is no longer in the diff: the session changed it since.
fn left<'a>(app: &'a Atrium, id: &str) -> Vec<&'a LineComment> {
    let Some(view) = app.changes.views.get(id).filter(|view| view.answer.is_some()) else { return vec![] };
    let shown: HashSet<&String> = view.files.iter().flat_map(|file| file.keys.iter().flatten()).collect();
    app.changes.comments.of(id).iter().filter(|comment| !shown.contains(&comment.key())).collect()
}

/// Asks what a session changed, now.
fn refresh(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let message = ClientMessage::Changes { session_id: id.to_owned() };
    app.act(tx, |desk| desk.send(&message));
}

/// The turn a session is at, on the connection it is reached by: none while its machine does not answer.
fn moment(app: &Atrium, id: &str) -> Option<(u64, u64)> {
    let session = session(app, id)?;
    Some((reach_of(&app.state.store, session.machine.as_deref())?, session.turns))
}

/// Asks for the sessions whose panel is shown, as the page does: when it opens, after each turn, once their machine is
/// back.
fn ask(app: &mut Atrium) {
    if app.state.store.connection() != store::Connection::Live {
        return;
    }
    let drawn = app.changes.drawn.borrow().iter().filter(|id| app.state.desk.held().contains(id)).cloned().collect::<Vec<_>>();
    for id in drawn {
        let Some(now @ (reach, turns)) = moment(app, &id) else { continue };
        let view = app.changes.views.entry(id.clone()).or_default();
        if view.asked != Some(now) && window_asks(&id, Some(reach), Some(turns), false).iter().all(|message| app.outbox.send(message)) {
            view.asked = Some(now);
        }
    }
}

/// Puts the answer on screen. What was open or closed stays so, and what is being typed too.
fn show(app: &mut Atrium, id: &str, answer: Answer, tx: &mut Tx) {
    let files: Vec<Lines> = answer.files.iter().map(Lines::of).collect();
    let there = |key: &str| files.iter().any(|file| file.keys.iter().flatten().any(|line| line == key));
    let gone = editing(app, id).map(LineComment::key).is_some_and(|key| !there(&key) && !left(app, id).iter().any(|comment| comment.key() == key));
    let now = moment(app, id);
    let view = app.changes.views.entry(id.to_owned()).or_default();
    // whoever asked, it is known for now
    view.asked = now;
    view.files = files;
    view.answer = Some(answer);
    if gone {
        // the line of the field has left the diff: what was typed waits with the comments of the lines gone
        close_field(app, tx);
    }
    arrange(app, id);
}

fn side_name(side: LineSide) -> &'static str {
    match side {
        LineSide::Old => "old",
        LineSide::New => "new",
    }
}

/// Remembers the comments, what is being typed with them: a start later it waits as a comment.
fn save(app: &mut Atrium, tx: &mut Tx) {
    let comments = &app.changes.comments;
    let mut all: BTreeMap<&str, Vec<LineComment>> = comments.sessions().map(|id| (id, comments.of(id).to_vec())).collect();
    if let Some((id, draft)) = comments.draft().filter(|(_, draft)| !draft.text.trim().is_empty()) {
        let with = put_comment(comments.of(id), draft.clone());
        all.insert(id, with);
    }
    let written = |comment: &LineComment| json!({ "path": comment.path, "side": side_name(comment.side), "line": comment.line, "code": comment.code, "text": comment.text });
    let all: Map<String, Value> = all.into_iter().map(|(id, comments)| (id.to_owned(), comments.iter().map(written).collect())).collect();
    app.act(tx, |desk| desk.keep(KEPT, Value::Object(all)));
}

/// Reads the comments of the last start, once.
fn load(app: &mut Atrium) {
    if std::mem::replace(&mut app.changes.loaded, true) {
        return;
    }
    let read = |value: &Value| {
        let text = |key: &str| value[key].as_str().map(str::to_owned);
        let side = if value["side"] == "old" { LineSide::Old } else { LineSide::New };
        Some(LineComment { path: text("path")?, side, line: u32::try_from(value["line"].as_u64()?).ok()?, code: text("code")?, text: text("text")? })
    };
    let kept = app.state.desk.kept(KEPT).and_then(Value::as_object).cloned().unwrap_or_default();
    for (id, comments) in &kept {
        for comment in comments.as_array().into_iter().flatten().filter_map(read) {
            app.changes.comments.put(id, comment);
        }
    }
}

/// Lets go of what is kept of sessions that are no more. One of a machine that has not spoken yet is waited for.
fn forget(app: &mut Atrium, tx: &mut Tx) {
    let store = &app.state.store;
    let waited = |id: &str| machine_of(id).and_then(|machine| store.machine(machine)).is_some_and(|machine| machine.heard.is_none() || reach_of(store, machine_of(id)).is_none());
    let there = |id: &str| store.sessions().iter().any(|session| session.id == id) || waited(id);
    app.changes.views.retain(|id, _| there(id));
    app.changes.drawn.borrow_mut().retain(|id| there(id));
    let ids: Vec<String> = app.changes.comments.sessions().map(str::to_owned).collect();
    let kept: Vec<&str> = ids.iter().map(String::as_str).filter(|id| there(id)).collect();
    if app.changes.editing.as_ref().is_some_and(|(id, _)| !there(id)) {
        app.changes.comments.drop_draft();
        app.changes.editing = None;
    }
    if kept.len() < ids.len() {
        app.changes.comments.keep(&kept);
        save(app, tx);
    }
}

/// The field closes on its own: what was typed is kept.
fn close_field(app: &mut Atrium, tx: &mut Tx) {
    app.changes.comments.keep_draft();
    app.changes.editing = None;
    save(app, tx);
}

/// Opens the field of a line, with what its comment says.
fn open_field(app: &mut Atrium, id: &str, target: LineComment, tx: &mut Tx) {
    let key = target.key();
    if editing(app, id).is_none_or(|target| target.key() != key) {
        let before = app.changes.editing.as_ref().map(|(session, _)| session.clone());
        close_field(app, tx);
        let words = app.changes.comments.of(id).iter().find(|comment| comment.key() == key).map(|comment| comment.text.clone()).unwrap_or_default();
        stay_open(app, id, &target.path);
        app.changes.field = TextEdit::new(words);
        app.changes.editing = Some((id.to_owned(), target));
        if let Some(before) = before.filter(|before| before != id) {
            arrange(app, &before);
        }
        arrange(app, id);
    }
    tx.focus_in(panel(id), card::FIELD, false);
}

fn typed(app: &mut Atrium, tx: &mut Tx) {
    if let Some((id, target)) = app.changes.editing.clone() {
        app.changes.comments.type_in(&id, LineComment { text: app.changes.field.text.to_string(), ..target });
        save(app, tx);
    }
}

/// The field is done with: the keyboard goes back to its line.
fn done(app: &mut Atrium, id: &str, key: &str, tx: &mut Tx) {
    app.changes.comments.drop_draft();
    app.changes.editing = None;
    save(app, tx);
    arrange(app, id);
    tx.focus_in(panel(id), format!("comment-{key}"), false);
}

/// Keeps what the field says: nothing, and the line has no comment.
fn keep(app: &mut Atrium, tx: &mut Tx) {
    let Some((id, target)) = app.changes.editing.clone() else { return };
    let key = target.key();
    app.changes.comments.put(&id, LineComment { text: app.changes.field.text.to_string(), ..target });
    done(app, &id, &key, tx);
}

fn cancel(app: &mut Atrium, tx: &mut Tx) {
    if let Some((id, target)) = app.changes.editing.clone() {
        done(app, &id, &target.key(), tx);
    }
}

/// A file worked on is not closed by its last comment leaving.
fn stay_open(app: &mut Atrium, id: &str, path: &str) {
    if is_open(app, id, path)
        && let Some(view) = app.changes.views.get_mut(id)
    {
        view.open.insert(path.to_owned(), true);
    }
}

fn remove(app: &mut Atrium, id: &str, key: &str, tx: &mut Tx) {
    if let Some(path) = app.changes.comments.of(id).iter().find(|comment| comment.key() == key).map(|comment| comment.path.clone()) {
        stay_open(app, id, &path);
    }
    app.changes.comments.remove(id, key);
    save(app, tx);
    arrange(app, id);
}

fn clear(app: &mut Atrium, id: &str, tx: &mut Tx) {
    app.changes.comments.clear(id);
    if editing(app, id).is_some() {
        app.changes.comments.drop_draft();
        app.changes.editing = None;
    }
    save(app, tx);
    arrange(app, id);
}

/// Sends the comments of a session as one message, what is being typed with them. They stay when it cannot leave.
fn send_all(app: &mut Atrium, id: &str, tx: &mut Tx) {
    app.changes.comments.keep_draft();
    let comments = app.changes.comments.of(id).to_vec();
    let Some(cwd) = session(app, id).map(|session| session.cwd.clone()).filter(|_| !comments.is_empty()) else { return };
    let words = &t().session.changes.comments;
    let text = compose_review(&comments, &cwd, &ReviewWords { intro: |count| (t().session.changes.comments.intro)(count as f64), removed_line: words.removed_line });
    let message = ClientMessage::Send { session_id: id.to_owned(), text: text.clone(), images: None, files: None };
    if app.act(tx, |desk| desk.send(&message)) {
        app.changes.sent = Some(Sent { session: id.to_owned(), text, comments, back: false });
        clear(app, id, tx);
    } else {
        save(app, tx);
        arrange(app, id);
    }
}

/// Follows what was sent: seen in the session it is done with; the server gone before, the comments come back.
fn follow(app: &mut Atrium, tx: &mut Tx) {
    let Some(sent) = &app.changes.sent else { return };
    let said = |event: &Event| matches!(event, Event::Start { text, .. } if *text == sent.text);
    let waits = session(app, &sent.session).is_some_and(|session| session.queued.iter().flatten().any(|message| message.text == sent.text));
    let arrived = waits || app.state.store.log(&sent.session).is_some_and(|log| log.events().iter().rev().any(|logged| said(&logged.ev)));
    let (arrived, back) = (arrived, sent.back);
    if !arrived && (back || !app.state.gone()) {
        return;
    }
    let Some(sent) = app.changes.sent.take() else { return };
    let there = app.changes.comments.of(&sent.session).to_vec();
    if arrived && back {
        // it had arrived after all: what was put back and not changed since goes
        for comment in sent.comments.iter().filter(|comment| there.contains(comment)) {
            app.changes.comments.remove(&sent.session, &comment.key());
        }
    } else if !arrived {
        for comment in &sent.comments {
            // one written meanwhile on the same line stays
            if !there.iter().any(|other| other.key() == comment.key()) {
                app.changes.comments.put(&sent.session, comment.clone());
            }
        }
        app.changes.sent = Some(Sent { back: true, ..sent });
    }
    save(app, tx);
    arrange_all(app);
}

impl Place for Changes {
    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        if app.part.is_some_and(|part| part != Part::Diff) {
            return;
        }
        load(app);
        follow(app, tx);
        match change {
            Change::Store(store::Change::Server) if app.state.gone() => {
                // what it last said may be old once it is back
                app.changes.views.values_mut().for_each(|view| view.asked = None);
            }
            Change::Store(store::Change::Server | store::Change::Sessions | store::Change::Machines | store::Change::Device) => {
                if app.state.store.connection() == store::Connection::Live {
                    forget(app, tx);
                }
                ask(app);
                arrange_all(app);
            }
            Change::Store(store::Change::Session(_)) => ask(app),
            Change::Desk(desk::Change::Shown | desk::Change::Out | desk::Change::Grid) => {
                // no window shows its session any more: what was typed waits with its comments
                if app.changes.editing.as_ref().is_some_and(|(id, _)| !app.state.desk.held().contains(id)) {
                    close_field(app, tx);
                    arrange_all(app);
                }
                ask(app);
            }
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, tx: &mut Tx) {
        // read whole only when it can be one: a message may be long
        if message.contains(r#""changes""#)
            && let Some((id, answer)) = changes_message(message)
        {
            show(app, &id, answer, tx);
        }
    }

    fn poll(app: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        // a panel drawn for the first time
        let new = app.changes.drawn.borrow().iter().any(|id| app.changes.views.get(id).is_none_or(|view| view.asked.is_none()));
        if new {
            ask(app);
        }
        false
    }
}

impl Panel for Changes {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        if !app.changes.drawn.borrow().contains(id) {
            app.changes.drawn.borrow_mut().insert(id.to_owned());
            // it is asked for at the next frame
            if let Some(waker) = &app.waker {
                waker();
            }
        }
        col().key("diff").w_full().grow(1.0).min_h(0.0).child(view::panel_of(app, id, cx))
    }
}
