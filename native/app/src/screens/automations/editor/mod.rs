//! The editor of an automation (`src/command/AutomataDialog.tsx`): when it starts, what it starts, what that may do, and
//! what became of its versions. It is in the panel of the board, which opens it ([`board::editing`]) and closes it ([`board::edit`]).
//!
//! An automation that exists saves itself, a new one is created by its button. What could not be saved is kept with its
//! reason, under the automation it is of, until it can be or until the user gives it up.

mod draft;
mod fields;
mod history;
mod keys;
mod schedule;
mod script;
mod view;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};

use rune::{Cx, El, KeyEvent, Mods, TextEdit, Tx, el};
use snowkite_core::protocol::{self, ClientMessage, Message, TriggerInput};
use snowkite_core::state::teams::Change as Teams;
use snowkite_core::state::teams::triggers::schedule_of;
use snowkite_core::state::{Change, Effects, store, teams::triggers::Schedule};
use snowkite_core::words::t;

use crate::kit::{Copied, Typed, Typing};
use crate::screens::automations::board::{self, Editing};
use crate::screens::shared::marks::can;
use crate::{MAIN, Place, Snowkite};

pub use keys::broken_links;

use draft::{Draft, NEW};
use fields::Text;

/// How often the ages and the next starts are worked out again, in milliseconds.
const EVERY: i64 = 30_000;
/// The roles of a folder are asked this long after the last letter of its name, in seconds.
const ROLES: f64 = 0.4;
/// The body of a try, in the window.
const TRY: &str = "auto-test-body";

/// What the open editor keeps from one frame to the next, besides its draft.
#[derive(Default)]
struct Ui {
    texts: HashMap<Text, Typing>,
    folder: TextEdit,
    script_folder: TextEdit,
    at_once: Typed,
    body: TextEdit,
    /// the list that is open
    select: Option<&'static str>,
    /// a cron of one's own was picked
    custom: bool,
    removing: bool,
    copied: Copied,
    keys: Vec<keys::Row>,
    /// the saved keys it may have are shown
    picking: bool,
    /// the versions whose first message is shown
    unfolded: HashSet<u64>,
    /// when the roles of the folder are to be asked
    roles_at: Option<f64>,
    /// opened to try the webhook: that row is still to be brought into view
    tries: bool,
}

impl Ui {
    fn of(input: &TriggerInput) -> Self {
        Self {
            custom: schedule_of(&input.cron) == Schedule::Custom,
            body: TextEdit::new(t().automata.triggers.test_body_default),
            keys: vec![keys::Row::default()],
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub struct Editor {
    /// the key of the draft shown
    on: Option<String>,
    /// by the id of its automation, [`NEW`] for the one not created yet: the one shown, and those not saved
    drafts: BTreeMap<String, Draft>,
    ui: Ui,
    /// the automations of this connection were heard: the server says it is there a moment before
    heard: bool,
    now: i64,
    /// how many places runs may take, once the server said it
    shared: Option<u32>,
    /// where what is typed in a field that is gone goes
    nowhere: TextEdit,
}

impl Editor {
    /// A list is open in it: Escape closes that one first.
    pub fn is_choosing(&self) -> bool {
        self.ui.select.is_some()
    }

    fn draft(&self) -> Option<&Draft> {
        self.drafts.get(self.on.as_ref()?)
    }
}

fn kept(app: &mut Snowkite) -> &mut Ui {
    &mut app.editor.ui
}

/// Changes the draft shown.
fn edited(app: &mut Snowkite, act: impl FnOnce(&mut TriggerInput), tx: &mut Tx) {
    let Editor { on: Some(on), drafts, ui, .. } = &mut app.editor else { return };
    let Some(draft) = drafts.get_mut(on) else { return };
    let mut next = draft.input.clone();
    act(&mut next);
    if next == draft.input {
        return;
    }
    if next.cwd != draft.input.cwd {
        let due = tx.clock() + ROLES;
        ui.roles_at = Some(due);
        tx.wake_at(due);
    }
    draft.change(next, tx);
}

fn typed(app: &mut Snowkite, what: Text, tx: &mut Tx) {
    let Some(words) = kept(app).texts.get(&what).map(|typing| typing.edit.text.clone()) else { return };
    edited(app, |input| what.write(input, &words), tx);
    let Some(value) = app.editor.draft().map(|draft| what.read(&draft.input)) else { return };
    if let Some(typing) = kept(app).texts.get_mut(&what) {
        typing.typed(what.loose(), &value);
    }
}

fn edit_of(app: &mut Snowkite, what: Text) -> &mut TextEdit {
    let Editor { on, drafts, ui, nowhere, .. } = &mut app.editor;
    let Some(draft) = on.as_ref().and_then(|on| drafts.get(on)) else { return nowhere };
    let typing = ui.texts.entry(what).or_default();
    typing.follow(&what.read(&draft.input));
    &mut typing.edit
}

/// An arrow in a number field.
fn counted(app: &mut Snowkite, what: Text, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    let edit = edit_of(app, what);
    let Some(to) = what.stepped(&edit.text, &event.key) else { return false };
    edit.replace_text(to);
    typed(app, what, tx);
    true
}

fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// Does something to a draft with the state at hand, and tells what it changed.
fn on<R>(app: &mut Snowkite, key: &str, tx: &mut Tx, act: impl FnOnce(&mut Draft, &mut Snowkite, &mut Effects, &mut Tx) -> R) -> Option<R> {
    let mut draft = app.editor.drafts.remove(key)?;
    let mut effects = Effects::default();
    let answer = act(&mut draft, app, &mut effects, tx);
    app.editor.drafts.insert(key.to_owned(), draft);
    app.apply(effects, tx);
    Some(answer)
}

/// Sends what waits in a draft, now or when its time has come.
fn save(app: &mut Snowkite, key: &str, now: bool, tx: &mut Tx) -> bool {
    on(app, key, tx, |draft, app, effects, tx| draft.send(&mut app.state, app.editor.heard, now, effects, tx)).unwrap_or_default()
}

fn create(app: &mut Snowkite, tx: &mut Tx) {
    let heard = app.editor.heard;
    on(app, NEW, tx, |draft, app, effects, _| {
        if heard {
            draft.create(&mut app.state, effects);
        } else {
            draft.problem = Some(t().settings.no_server.to_owned());
        }
    });
    if app.editor.draft().is_some_and(|draft| draft.problem.is_some()) {
        show_problem(tx);
    }
}

/// What is wrong is said at the top, wherever the panel was scrolled to.
fn show_problem(tx: &mut Tx) {
    for body in ["auto-settings-body", "auto-advanced-body"] {
        tx.scroll_to_instant(body, 0.0, 0.0);
    }
}

/// Tries the webhook with the body typed, on what is written here.
fn try_hook(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    save(app, id, true, tx);
    let body = kept(app).body.text.clone();
    send(app, &ClientMessage::RunTrigger { id: id.to_owned(), test: Some(true), body: Some(body.into()) }, tx);
}

/// Says that what was changed in this automation is not saved.
fn unsaved(app: &mut Snowkite, name: &str, tx: &mut Tx) {
    let name = if name.trim().is_empty() { t().automata.board.editor.untitled } else { name };
    app.warn(&format!("{name}: {}", t().session.explorer.unsaved), tx);
}

/// The new automation is given up.
fn cancel(app: &mut Snowkite, _: &mut Tx) {
    app.editor.drafts.remove(NEW);
    app.editor.on = None;
    board::edit(app, None);
}

/// The editor left this one: what waits is sent, and what cannot be is kept.
fn left(app: &mut Snowkite, key: &str, tx: &mut Tx) {
    save(app, key, true, tx);
    let Some(draft) = app.editor.drafts.get(key) else { return };
    if key != NEW && !draft.is_saved() {
        let name = draft.input.name.clone();
        unsaved(app, &name, tx);
    }
    app.editor.drafts.retain(|each, draft| each != key || !draft.is_done());
}

/// Shows what the board says is edited.
fn follow(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let shown = app.state.desk.ui().automata_open && can(&app.state.store, "saveTrigger", None);
    let editing = board::editing(app).filter(|_| shown).cloned();
    let key = editing.as_ref().map(|editing| editing.id.clone().unwrap_or_else(|| NEW.to_owned()));
    if key == app.editor.on {
        return false;
    }
    if let Some(before) = app.editor.on.take() {
        left(app, &before, tx);
    }
    let (Some(key), Some(Editing { id, test, from })) = (key, editing) else {
        app.editor.ui = Ui::default();
        return true;
    };
    // a template takes the place of what was begun
    if from.is_some() || !app.editor.drafts.contains_key(&key) {
        let draft = match &id {
            Some(id) => Draft::of(&app.state.teams, id),
            None => Some(Draft::blank(&app.state, from)),
        };
        let Some(draft) = draft else { return false };
        app.editor.drafts.insert(key.clone(), draft);
    }
    app.editor.ui = Ui { tries: test, roles_at: Some(tx.clock()), ..Ui::of(&app.editor.drafts[&key].input) };
    app.editor.on = Some(key);
    app.editor.now = tx.unix_ms();
    // the folders proposed: nothing is said when they cannot be asked
    let _ = app.outbox.send(&serde_json::json!(ClientMessage::Directories { machine: None }));
    true
}

/// The server said its automations, or refused one.
fn told(app: &mut Snowkite, tx: &mut Tx) {
    let error = app.state.teams.trigger_error().is_some();
    for key in app.editor.drafts.keys().cloned().collect::<Vec<_>>() {
        let shown = app.editor.on.as_ref() == Some(&key);
        let there = key == NEW || app.state.teams.automations().triggers.iter().any(|trigger| trigger.id == key);
        let Some(draft) = app.editor.drafts.get_mut(&key) else { continue };
        let name = draft.input.name.clone();
        if !there {
            // removed: what was changed here goes with it, and it is said unless it was removed from here
            let lost = !draft.is_saved() && !(shown && app.editor.ui.removing);
            app.editor.drafts.remove(&key);
            if lost {
                unsaved(app, &name, tx);
            }
            continue;
        }
        if error {
            draft.refused();
            if shown {
                show_problem(tx);
            }
        }
        match (draft.created(&app.state.teams), draft.follow(&app.state.teams)) {
            // it was created as it was asked: what was changed since stays in a new one
            (Some(changed), _) => {
                if changed {
                    unsaved(app, &name, tx);
                } else {
                    app.editor.drafts.remove(&key);
                }
            }
            (None, Some(lost)) => {
                if shown && let Some(draft) = app.editor.drafts.get(&key) {
                    let Ui { tries, keys, picking, body, .. } = std::mem::take(&mut app.editor.ui);
                    app.editor.ui = Ui { tries, keys, picking, body, roles_at: Some(tx.clock()), ..Ui::of(&draft.input) };
                }
                if lost {
                    unsaved(app, &name, tx);
                }
            }
            (None, None) => {
                if !shown && error && app.editor.drafts.get(&key).is_some_and(|draft| draft.is_refused()) {
                    unsaved(app, &name, tx);
                }
            }
        }
    }
    let on = app.editor.on.clone();
    app.editor.drafts.retain(|key, draft| on.as_ref() == Some(key) || !draft.is_done());
}

impl Place for Editor {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        match app.editor.draft() {
            Some(draft) => view::editor(app, draft, cx),
            None => el(),
        }
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Store(store::Change::Server) => {
                app.editor.heard = false;
                app.editor.drafts.values_mut().for_each(Draft::cut);
            }
            Change::Teams(Teams::Automations) => {
                app.editor.heard = true;
                told(app, tx);
            }
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, text: &str, _: &mut Tx) {
        if text.contains("\"t\":\"places\"")
            && let Some(Message::Places { shared, .. }) = protocol::parse(text)
        {
            app.editor.shared = u32::try_from(shared).ok();
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let mut changed = follow(app, tx);
        for key in app.editor.drafts.keys().cloned().collect::<Vec<_>>() {
            changed |= save(app, &key, false, tx);
        }
        if app.editor.on.is_none() {
            return changed;
        }
        changed |= app.editor.ui.copied.poll(now);
        if app.editor.ui.roles_at.is_some_and(|due| tx.clock() >= due) {
            app.editor.ui.roles_at = None;
            let cwd = app.editor.draft().map(|draft| draft.input.cwd.trim().to_owned()).unwrap_or_default();
            if !cwd.is_empty() && can(&app.state.store, "agentRoles", None) {
                let _ = app.outbox.send(&serde_json::json!(ClientMessage::AgentRoles { cwd }));
            }
        }
        if std::mem::take(&mut app.editor.ui.tries) {
            tx.read_presented(TRY, |app: &mut Snowkite, row, tx: &mut Tx| match row {
                Some(_) => tx.scroll_key_to("setting-test-body", 120.0),
                // not drawn yet
                None => kept(app).tries = view::may_try(app),
            });
            changed = true;
        }
        let wall = tx.unix_ms();
        if wall >= app.editor.now + EVERY {
            app.editor.now = wall;
            changed = true;
        }
        tx.wake_after(std::time::Duration::from_millis((app.editor.now + EVERY - wall).max(1) as u64));
        changed
    }
}
