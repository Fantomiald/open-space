//! The message box of each session, `src/command/Composer.tsx`: what is typed, with its lists of commands, sessions and
//! files, the files that go with it, what waits in the queue, and what the session has to say above it. Enter sends
//! and Shift+Enter breaks the line, or Enter breaks it and sends with the modifier, as the settings say. Each session has
//! its own draft, found again at the next start.

mod above;
mod commands;
mod field;
mod files;
mod offers;
mod send;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Key, KeyEvent, PointerEvent, TextEdit, Tx, col};
use snowkite_core::protocol::{ImageUpload, SendKey, Session, TeamRun};
use snowkite_core::state::store::drafts::{LAUNCHER_DRAFT, run_draft};
use snowkite_core::state::thread::recall::{Recall, recall, sent_messages};
use snowkite_core::state::{Change, desk, rewind, store, teams};

use crate::screens::composer::dictation;
use crate::screens::new_session;
use crate::{Panel, Place, Snowkite};
use files::Files;
use offers::People;

pub use above::{add_menu, dock, over, tools};
pub use field::{field, grown};
pub use files::{attach, attach_numbered, choose as choose_files, drop_overlay, follow_computer, strip, thumbnail};
pub use offers::{chosen as suggesting, typed};
pub use send::reply;

const REMOVED: &str = "That session was removed, with the text not sent.";
/// How long a word of a command ("copied") stays in the field.
const SAID: f64 = 2.0;
/// Longer than a click is held, in seconds.
const LET_GO: f64 = 0.4;

#[derive(Default)]
pub struct MessageBox {
    /// the press that gave a field the keyboard, until it is let go
    waking: Option<Waking>,
    /// by the id of the session, or of whatever else is being written to; "" while no session is shown
    drafts: HashMap<String, Draft>,
    /// the sessions that had a box on screen at the last change
    shown: Vec<String>,
    /// what was sent and is not known to have arrived
    sent: Vec<send::Sent>,
    /// what was held when the window last quit, whose session is not there yet; none until it was read
    waiting: Option<Vec<serde_json::Value>>,
    /// whom "@" can name from each box, until the sessions change
    people: RefCell<HashMap<String, Rc<People>>>,
    /// the tools "@" names were asked for on this connection
    tools_asked: bool,
    /// the time of the lines above the box, in milliseconds
    now: f64,
}

/// Files that left a box with its message.
#[derive(Default)]
pub struct Attached(Vec<files::File>);

#[derive(Default)]
struct Draft {
    /// the text, with its undo
    edit: TextEdit,
    files: Files,
    /// a line above the box: why what was typed did not go
    note: Option<&'static str>,
    /// a word from a command, in the emptied field for a moment: until when, on the window's clock
    said: Option<(&'static str, f64)>,
    offers: offers::State,
    /// the details of the cache are open
    cache_open: bool,
    /// the steps of the plan are shown
    plan_open: bool,
    /// what waits for the end of the turn is only counted
    queue_folded: bool,
    fold: Fold,
    recalled: Option<usize>,
}

/// A press in a field without the keyboard: it puts the caret there. A hand that shakes on it, or words that move under
/// it, select nothing: only a drag does.
struct Waking {
    id: String,
    from: (f32, f32),
    caret: usize,
    dragged: bool,
}

/// How far the pointer goes for a drag, from a press that gave the keyboard.
const DRAGGED: f32 = 8.0;

/// Heard from the whole window: a drag may leave the field at once.
pub fn pointer_moved(app: &mut Snowkite, at: PointerEvent, tx: &mut Tx) {
    tx.live_only();
    let Some(waking) = &mut app.message_box.waking else { return };
    let at = at.window();
    waking.dragged |= (at.x - waking.from.0).hypot(at.y - waking.from.1) >= DRAGGED;
}

/// Under a panel, a field without the keyboard is one line. It opens at once, and folds a moment after it lost the
/// keyboard: what was pressed for it must not move away before the pointer is let go.
// ponytail: a moment, where the page waits for the release: Rune does not tell a window of one that ended elsewhere
#[derive(Default)]
struct Fold {
    open: bool,
    /// when it folds, on the clock of the window it is in
    due: Option<(Option<String>, f64)>,
}

impl Fold {
    fn focused(&mut self, within: bool, tx: &mut Tx) {
        self.open |= within;
        self.due = (!within).then(|| (tx.window_key().map(str::to_owned), tx.clock() + LET_GO));
        tx.wake_after(Duration::from_secs_f64(LET_GO));
    }

    /// True when it folded.
    fn poll(&mut self, now: f64, tx: &Tx) -> bool {
        let folds = self.due.take_if(|(window, due)| window.as_deref() == tx.window_key() && now >= *due).is_some();
        self.open &= !folds;
        folds
    }
}

impl MessageBox {
    /// The text in the box of `id`.
    pub fn text(&self, id: &str) -> &str {
        self.drafts.get(id).map_or("", |draft| &draft.edit.text)
    }

    /// The text of the box of `id`, for a field that shows it elsewhere, once `open` has read it.
    pub fn edit(&self, id: &str) -> Option<&TextEdit> {
        self.drafts.get(id).map(|draft| &draft.edit)
    }

    pub fn edit_mut(&mut self, id: &str) -> &mut TextEdit {
        &mut self.draft(id).edit
    }

    /// Empties the box of `id`: what it held was sent.
    pub fn clear(&mut self, id: &str) {
        if let Some(draft) = self.drafts.get_mut(id) {
            draft.edit.clear();
            draft.note = None;
        }
    }

    /// Whether a file of the box of `id` is not ready: the message waits for it.
    pub fn preparing(&self, id: &str) -> bool {
        self.drafts.get(id).is_some_and(|draft| draft.files.preparing())
    }

    /// What a message says of the files of `id`: its pictures, and the numbers of its other files.
    pub fn attached(&self, id: &str) -> (Option<Vec<ImageUpload>>, Option<Vec<String>>) {
        let (images, files) = self.drafts.get(id).map(|draft| draft.files.sent()).unwrap_or_default();
        (Some(images).filter(|images| !images.is_empty()), Some(files).filter(|files| !files.is_empty()))
    }

    /// Whether files wait in the box of `id`, ready or not.
    pub fn has_files(&self, id: &str) -> bool {
        self.drafts.get(id).is_some_and(|draft| !draft.files.is_empty() || draft.files.preparing())
    }

    /// The files of `id` left with its message: they are given back to be put there again if it did not arrive.
    pub fn detach(&mut self, id: &str) -> Attached {
        Attached(self.drafts.get_mut(id).map(|draft| draft.files.take()).unwrap_or_default())
    }

    /// Puts back what left the box of `id`.
    pub fn reattach(&mut self, id: &str, attached: Attached) {
        if !attached.0.is_empty() {
            self.draft(id).files.put_back(attached.0);
        }
    }

    /// The numbers of the files ready in the box of `id`, to take away just those later.
    pub fn numbers(&self, id: &str) -> Vec<u64> {
        self.drafts.get(id).map(|draft| draft.files.numbers()).unwrap_or_default()
    }

    pub fn pictures(&self, id: &str) -> Vec<u64> {
        self.drafts.get(id).map(|draft| draft.files.pictures()).unwrap_or_default()
    }

    pub fn remove_files(&mut self, id: &str, numbers: &[u64]) {
        if let Some(draft) = self.drafts.get_mut(id) {
            draft.files.remove(numbers);
        }
    }

    fn draft(&mut self, id: &str) -> &mut Draft {
        if !self.drafts.contains_key(id) {
            self.drafts.insert(id.to_owned(), Draft::default());
        }
        self.drafts.get_mut(id).expect("just put there")
    }

    #[cfg(test)]
    fn replace(&mut self, id: &str, words: &str) {
        self.draft(id).edit.replace_text(words);
    }

    /// As if what was sent had been so for longer.
    #[cfg(test)]
    fn age(&mut self, by: Duration) {
        self.sent.iter_mut().for_each(|sent| sent.age(by));
    }

    /// The files that wait in the box of `id`, by number.
    #[cfg(test)]
    fn files(&self, id: &str) -> Vec<u64> {
        self.numbers(id)
    }
}

/// The field "@" and "/" are typed in for `id`: the launcher keeps its own.
pub(super) fn edit_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a TextEdit> {
    match id {
        LAUNCHER_DRAFT => Some(new_session::field(app)),
        _ => app.message_box.drafts.get(id).map(|draft| &draft.edit),
    }
}

/// Whether Enter alone breaks the line: the settings keep sending for Enter with the modifier.
fn enter_breaks(app: &Snowkite) -> bool {
    app.state.store.preferences().is_some_and(|preferences| preferences.send_key == Some(SendKey::Mod))
}

/// Whether this key sends whatever the settings say and whatever is offered over the field of `id`: Enter with Command or
/// Control, where Rune knows only one of the two on a Mac.
pub fn sends(app: &Snowkite, id: &str, event: &KeyEvent) -> bool {
    let mods = event.mods;
    event.key == Key::Enter && !mods.shift && (mods.cmd || mods.ctrl) && !edit_of(app, id).is_some_and(TextEdit::is_composing)
}

pub(super) fn cuts(app: &Snowkite, id: &str, event: &KeyEvent) -> bool {
    let mods = event.mods;
    let asked = event.key == Key::Enter && mods.shift && (mods.cmd || mods.ctrl) && !edit_of(app, id).is_some_and(TextEdit::is_composing);
    asked && session(app, id).is_some_and(|session| send::chooses(app, session))
}

fn go_through(app: &mut Snowkite, id: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    let back = match event.key {
        Key::Up => true,
        Key::Down => false,
        _ => return false,
    };
    if mods.shift || mods.alt || mods.cmd || mods.ctrl || session(app, id).is_none() {
        return false;
    }
    let Some(draft) = app.message_box.drafts.get(id).filter(|draft| !draft.edit.is_composing() && draft.edit.anchor == draft.edit.focus) else { return false };
    let found = recall(&sent_messages(app.state.items(id)), draft.recalled, &draft.edit.text, draft.edit.focus, back);
    let (at, text) = match found {
        Some(Recall::Message(at, text)) => (Some(at), text),
        Some(Recall::Empty) => (None, String::new()),
        None => return false,
    };
    let caret = if back && text.contains('\n') { 0 } else { text.len() };
    write(app, id, &text, tx);
    offers::dismiss(app, id);
    let draft = app.message_box.draft(id);
    draft.recalled = at;
    draft.edit.set_caret(caret);
    true
}

/// A field that is not a box's own, given the lists and the paste of one; `id` is the draft its files go in. Its own
/// `on_input_change` calls [`typed`], and [`grown`] draws what it names.
pub fn assisted(app: &Snowkite, id: &str, input: El) -> El {
    let pasted = id.to_owned();
    let input = input.return_inserts_newline(enter_breaks(app)).on_input_paste(move |app: &mut Snowkite, content, tx| files::paste(app, &pasted, content, tx));
    match offers::chosen(app, id) {
        Some(line) => input.expanded(true).controls(offers::list_key(id)).active_descendant(line),
        None => input.expanded(false),
    }
}

/// `field` with the keys of its list, and the mark the list is drawn beside.
pub fn assisted_box(id: &str, field: El) -> El {
    let keyed = id.to_owned();
    col().w_full().on_key_preview(move |app: &mut Snowkite, event, tx| offers::key(app, &keyed, event, tx)).child(field::over(id)).child(field)
}

/// Writes what the box of `id` holds, and keeps it for the next start.
fn write(app: &mut Snowkite, id: &str, words: &str, tx: &mut Tx) {
    let edit = &mut app.message_box.draft(id).edit;
    if edit.text != words {
        // an undo away, unlike `replace_text`
        edit.set_selection(0, edit.text.len());
        edit.insert(words);
    }
    keep(app, id, tx);
}

/// Writes dictated words in the box of `id`, its caret at `caret`.
pub(super) fn dictated(app: &mut Snowkite, id: &str, words: &str, caret: usize, tx: &mut Tx) {
    write(app, id, words, tx);
    app.message_box.draft(id).edit.set_caret(caret);
}

/// Sends what the box of `id` holds, as Enter does in it.
pub(super) fn submit(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    send::submit(app, id, tx);
}

/// Keeps what is typed for the next start.
pub fn keep(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if id == LAUNCHER_DRAFT {
        return new_session::keep(app, tx);
    }
    let effects = app.state.write_draft(id, app.message_box.text(id));
    app.apply(effects, tx);
}

/// Reads the draft of `id` the first time it is needed.
pub fn open(app: &mut Snowkite, id: &str) {
    if !app.message_box.drafts.contains_key(id) {
        let words = app.state.store.drafts().read(id).to_owned();
        app.message_box.draft(id).edit.replace_text(words);
    }
}

/// The draft of `id` was written by a rewind, its undo or the panel of the simulator: its field shows it, with the files that came back.
fn read_again(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let words = app.state.store.drafts().read(id).to_owned();
    write(app, id, &words, tx);
    let attached = app.state.rewind.take_files(id);
    if !attached.is_empty() {
        files::add(app, id, attached.into_iter().map(files::From::Server).collect(), tx);
    }
    // not when the user has gone to another one meanwhile
    if app.state.opened() == Some(id) || is_run(app, id) {
        focus(app, id, tx);
    }
}

/// Words from elsewhere in the window go in the box of `id`, after those typed, and it takes the keyboard.
pub fn fill(app: &mut Snowkite, id: &str, words: &str, tx: &mut Tx) {
    open(app, id);
    let typed = app.message_box.text(id).trim_end();
    let next = if typed.is_empty() || words.is_empty() { format!("{typed}{words}") } else { format!("{typed}\n\n{words}") };
    write(app, id, &next, tx);
    focus(app, id, tx);
}

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// Says a word in the emptied field, for a moment.
fn say(app: &mut Snowkite, id: &str, word: &'static str, tx: &mut Tx) {
    app.message_box.draft(id).said = Some((word, tx.clock() + SAID));
    tx.wake_after(Duration::from_secs_f64(SAID));
}

/// The run whose room the box `id` is in: it has the key of the run's draft.
pub fn run_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a TeamRun> {
    app.state.teams.pipelines().runs.iter().find(|run| run_draft(&run.id) == id)
}

pub(super) fn is_run(app: &Snowkite, id: &str) -> bool {
    run_of(app, id).is_some()
}

/// Gives the keyboard to the field of `id`, in this window.
pub fn focus(app: &Snowkite, id: &str, tx: &mut Tx) {
    if id == LAUNCHER_DRAFT {
        return tx.focus(new_session::FIELD, false);
    }
    // a session's box is keyed by its id, the room of a run by its draft
    if session(app, id).is_some() || is_run(app, id) {
        tx.focus_in(format!("s-{id}"), field::KEY, false);
    }
}

fn wall_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

impl Place for MessageBox {
    /// The list of commands, sessions or files, over everything that would cut it.
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        offers::list(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        offers::ask_tools(app, tx);
        match change {
            Change::Store(store::Change::Sessions | store::Change::Session(_) | store::Change::Machines | store::Change::Preferences)
            | Change::Teams(teams::Change::Pipelines)
            | Change::Tools(_) => {
                app.message_box.people.get_mut().clear();
                if *change == Change::Store(store::Change::Sessions) {
                    send::restore(app, tx);
                    send::take_back(app, tx);
                }
            }
            Change::Desk(desk::Change::Returned(_)) => send::take_back(app, tx),
            Change::Store(store::Change::Server) if app.state.gone() => send::give_back(app, None, tx),
            Change::Store(store::Change::Server) => send::again(app),
            Change::Desk(desk::Change::Shown) => follow(app, tx),
            Change::Rewind(rewind::Change::Field(id)) => read_again(app, id, tx),
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
        send::heard(app, message, tx);
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let mut changed = send::poll(app, tx) | files::poll(app, tx) | offers::poll(app, now, tx);
        let dictated: Vec<String> = app.message_box.drafts.keys().filter(|id| dictation::busy(app, id)).cloned().collect();
        for (id, draft) in &mut app.message_box.drafts {
            // folded, it would take the microphone away from the one who speaks
            if let Some((_, due)) = draft.fold.due.as_mut().filter(|_| dictated.contains(id)) {
                *due = now + LET_GO;
                tx.wake_after(Duration::from_secs_f64(LET_GO));
            }
            changed |= draft.fold.poll(now, tx);
            if draft.said.is_some_and(|(_, until)| now >= until) {
                draft.said = None;
                changed = true;
            }
        }
        changed | above::poll(app, tx)
    }
}

/// The sessions shown changed: each has its draft, and what is lost with a session is said.
fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let shown = app.state.desk.held().to_vec();
    for id in &shown {
        open(app, id);
    }
    // what was typed while there was no session is for the first one, after what its box already held
    if let Some(first) = app.state.opened().map(str::to_owned)
        && let Some(early) = app.message_box.drafts.remove("")
    {
        open(app, &first);
        let kept = app.message_box.draft(&first);
        if kept.edit.text.is_empty() {
            let files = kept.files.take();
            *kept = early;
            kept.files.put_back(files);
        } else if !early.edit.text.trim().is_empty() {
            let words = format!("{}\n{}", kept.edit.text, early.edit.text);
            write(app, &first, &words, tx);
        }
        keep(app, &first, tx);
    }
    let boxes = &mut app.message_box;
    let mut lost = false;
    for left in std::mem::replace(&mut boxes.shown, shown.clone()) {
        if shown.contains(&left) {
            continue;
        }
        if app.state.sessions().iter().any(|session| session.id == left) {
            // left for another: it comes back without what was said above it, nor the plan open
            if let Some(draft) = boxes.drafts.get_mut(&left) {
                (draft.note, draft.plan_open) = (None, false);
            }
        } else {
            lost |= boxes.drafts.remove(&left).is_some_and(|draft| !draft.edit.text.trim().is_empty() || !draft.files.is_empty());
        }
    }
    if lost {
        say_removed(app, tx);
    }
}

/// Says that a session went with text that was not sent.
fn say_removed(app: &mut Snowkite, tx: &mut Tx) {
    match app.state.opened() {
        Some(open) => app.message_box.draft(open).note = Some(REMOVED),
        // no box shows to say it above
        None => app.act(tx, |desk| desk.toast(desk::ToastKind::Error, REMOVED)),
    }
}

impl Panel for MessageBox {
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        above::composer(app, id, cx)
    }
}

/// One of Snowkite's own commands, typed in the palette; false when it is not one.
pub fn run_own_command(app: &mut Snowkite, command: &str, tx: &mut Tx) -> bool {
    let id = app.state.opened().map(str::to_owned);
    let provider = id.as_deref().and_then(|id| session(app, id)).and_then(|session| session.provider.clone());
    let Some(own) = snowkite_core::state::thread::commands::own_command(command, provider.as_deref()) else { return false };
    commands::run(app, own.name, &own.argument, id.as_deref(), tx)
}
