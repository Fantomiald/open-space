//! The message box of each session, `src/command/Composer.tsx`: what is typed, with its lists of commands, sessions and
//! files, the files that go with it, what waits in the queue, and what the session has to say above it. Enter sends,
//! Shift+Enter breaks the line, and each session has its own draft, found again at the next start.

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

use atrium_core::protocol::{ImageUpload, Session};
use atrium_core::state::store::drafts::LAUNCHER_DRAFT;
use atrium_core::state::thread::dictation::with_dictated;
use atrium_core::state::{Change, desk, rewind, store, teams};
use rune::{Cx, El, TextEdit, Tx, col, el};

use crate::screens::composer::dictation;
use crate::screens::new_session;
use crate::{Atrium, Panel, Place};
use files::Files;
use offers::People;

pub use above::add_menu;
pub use field::field;
pub use files::{attach, choose as choose_files, drop_overlay, follow_computer, strip};
pub use offers::{chosen as suggesting, typed};

const REMOVED: &str = "That session was removed, with the text not sent.";
/// How long a word of a command ("copied") stays in the field.
const SAID: f64 = 2.0;

#[derive(Default)]
pub struct MessageBox {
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
}

impl MessageBox {
    /// The text in the box of `id`.
    pub fn text(&self, id: &str) -> &str {
        self.drafts.get(id).map_or("", |draft| &draft.edit.text)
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
fn edit_of<'a>(app: &'a Atrium, id: &str) -> Option<&'a TextEdit> {
    match id {
        LAUNCHER_DRAFT => Some(new_session::field(app)),
        _ => app.message_box.drafts.get(id).map(|draft| &draft.edit),
    }
}

/// A field that is not a box's own, given the lists, the colours and the paste of one; `id` is the draft its files
/// go in. Its own `on_input_change` calls [`typed`].
pub fn assisted(app: &Atrium, id: &str, input: El) -> El {
    let words = edit_of(app, id).map_or("", |edit| &edit.text);
    let pasted = id.to_owned();
    let input = input.spans(offers::marks(app, id, words)).on_input_paste(move |app: &mut Atrium, content, tx| files::paste(app, &pasted, content, tx));
    match offers::chosen(app, id) {
        Some(line) => input.expanded(true).controls(offers::list_key(id)).active_descendant(line),
        None => input.expanded(false),
    }
}

/// `field` with the keys of its list, and the mark the list is drawn over.
pub fn assisted_box(id: &str, field: El) -> El {
    let keyed = id.to_owned();
    let top = el().key(field::top_key(id)).w_full().h(0.0);
    col().w_full().on_key_preview(move |app: &mut Atrium, event, tx| offers::key(app, &keyed, event, tx)).child(top).child(field)
}

/// Writes what the box of `id` holds, and keeps it for the next start.
fn write(app: &mut Atrium, id: &str, words: &str, tx: &mut Tx) {
    let edit = &mut app.message_box.draft(id).edit;
    if edit.text != words {
        // an undo away, unlike `replace_text`
        edit.set_selection(0, edit.text.len());
        edit.insert(words);
    }
    keep(app, id, tx);
}

/// Keeps what is typed for the next start.
fn keep(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if id == LAUNCHER_DRAFT {
        return new_session::keep(app, tx);
    }
    let effects = app.state.write_draft(id, app.message_box.text(id));
    app.apply(effects, tx);
}

/// Reads the draft of `id` the first time it is needed.
fn open(app: &mut Atrium, id: &str) {
    if !app.message_box.drafts.contains_key(id) {
        let words = app.state.store.drafts().read(id).to_owned();
        app.message_box.draft(id).edit.replace_text(words);
    }
}

/// The draft of `id` was written by a rewind or its undo: its field shows it, with the files that came back.
fn read_again(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let words = app.state.store.drafts().read(id).to_owned();
    write(app, id, &words, tx);
    let attached = app.state.rewind.take_files(id);
    if !attached.is_empty() {
        files::add(app, id, attached.into_iter().map(files::From::Server).collect(), tx);
    }
    // not when the user has gone to another one meanwhile
    if app.state.opened() == Some(id) {
        focus(app, id, tx);
    }
}

fn session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// Says a word in the emptied field, for a moment.
fn say(app: &mut Atrium, id: &str, word: &'static str, tx: &mut Tx) {
    app.message_box.draft(id).said = Some((word, tx.clock() + SAID));
    tx.wake_after(Duration::from_secs_f64(SAID));
}

fn is_run(app: &Atrium, id: &str) -> bool {
    app.state.teams.pipelines().runs.iter().any(|run| run.id == id)
}

/// Gives the keyboard to the field of `id`, in this window.
fn focus(app: &Atrium, id: &str, tx: &mut Tx) {
    if id == LAUNCHER_DRAFT {
        return tx.focus(new_session::FIELD, false);
    }
    // a session's box and the room of a run are both keyed by their id
    if session(app, id).is_some() || is_run(app, id) {
        tx.focus_in(format!("s-{id}"), field::KEY, false);
    }
}

fn wall_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
}

impl Place for MessageBox {
    /// The list of commands, sessions or files, over everything that would cut it.
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        offers::list(app, cx)
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Sessions | store::Change::Session(_) | store::Change::Machines) | Change::Teams(teams::Change::Pipelines) => {
                app.message_box.people.get_mut().clear();
                if *change == Change::Store(store::Change::Sessions) {
                    send::restore(app, tx);
                }
            }
            Change::Store(store::Change::Server) if app.state.gone() => send::give_back(app, None, tx),
            Change::Store(store::Change::Server) => send::again(app),
            Change::Desk(desk::Change::Shown) => follow(app, tx),
            Change::Rewind(rewind::Change::Field(id)) => read_again(app, id, tx),
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, tx: &mut Tx) {
        send::heard(app, message, tx);
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        for id in app.message_box.shown.clone() {
            if let Some(words) = dictation::heard(app, &id) {
                let next = with_dictated(app.message_box.text(&id), &words);
                write(app, &id, &next, tx);
            }
        }
        let mut changed = send::poll(app, tx) | files::poll(app, tx) | offers::poll(app, now, tx);
        for draft in app.message_box.drafts.values_mut() {
            if draft.said.is_some_and(|(_, until)| now >= until) {
                draft.said = None;
                changed = true;
            }
        }
        changed | above::poll(app, tx)
    }
}

/// The sessions shown changed: each has its draft, and what is lost with a session is said.
fn follow(app: &mut Atrium, tx: &mut Tx) {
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
            // left for another: it comes back without what was said above it
            if let Some(draft) = boxes.drafts.get_mut(&left) {
                draft.note = None;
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
fn say_removed(app: &mut Atrium, tx: &mut Tx) {
    match app.state.opened() {
        Some(open) => app.message_box.draft(open).note = Some(REMOVED),
        // no box shows to say it above
        None => app.act(tx, |desk| desk.toast(desk::ToastKind::Error, REMOVED)),
    }
}

impl Panel for MessageBox {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        above::composer(app, id, cx)
    }
}

/// One of Atrium's own commands, typed in the palette; false when it is not one.
pub fn run_own_command(app: &mut Atrium, command: &str, tx: &mut Tx) -> bool {
    let id = app.state.opened().map(str::to_owned);
    let provider = id.as_deref().and_then(|id| session(app, id)).and_then(|session| session.provider.clone());
    let Some(own) = atrium_core::state::thread::commands::own_command(command, provider.as_deref()) else { return false };
    commands::run(app, own.name, &own.argument, id.as_deref(), tx)
}
