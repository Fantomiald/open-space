//! The board of automations and their runs (`src/command/AutomataBoard.tsx`).
//!
//! The editor of one is drawn in the board's place by `automations::editor`: it reads what it edits in [`editing`] and
//! closes with [`edit`].

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use rune::{Cx, El, LiveRegion, Tx};
use snowkite_core::protocol::{ClientMessage, Preferences, RunSource, Session, SessionState, Trigger, TriggerRun, TriggersState};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::teams::board::{FILTERS, needs_check, script_run_of, tone_of};
use snowkite_core::state::teams::triggers::{RunStatus, run_action, run_status};
use snowkite_core::state::teams::{self, NotSaved};
use snowkite_core::state::thread::search::fold_query;
use snowkite_core::state::{Change, desk, store};
use snowkite_core::words::t;

use crate::kit::Copied;
use crate::screens::shared::filed;
use crate::screens::shared::marks::can;
use crate::theme::Theme;
use crate::{MAIN, Place, Snowkite};

pub mod clock;
mod inspector;
mod list;
mod outside;
mod runs;

pub use list::{author, trigger_tile};
#[cfg(test)]
mod tests;

use clock::Clock;

/// How often the ages are written again, in milliseconds.
const EVERY: i64 = 30_000;
/// The alerts put aside, under the page's key.
const DISMISSED: &str = "automata-dismissed";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum View {
    #[default]
    List,
    History,
    /// the runs of another program
    Outside,
}

/// What the editor is open on.
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    /// none: a new one
    pub id: Option<String>,
    /// opened to try its webhook
    pub test: bool,
}

/// A line of a long list of runs.
enum Line {
    Day {
        title: String,
        count: usize,
    },
    /// by its place in what the server said; `bare`: no row of its list has a button
    Run {
        at: usize,
        bare: bool,
    },
}

#[derive(Default)]
pub struct Automations {
    open: bool,
    view: View,
    /// one of `FILTERS`
    filter: usize,
    by_name: bool,
    /// the list of the sorts is open
    sorting: bool,
    editing: Option<Editing>,
    /// the one picked; without it, the first one is shown where there is room
    chosen: Option<String>,
    /// the inspector shows every run
    all_runs: bool,
    /// the history shows only what went wrong
    failed: bool,
    /// the runs whose script's output is open
    outputs: HashSet<String>,
    /// its deletion waits for a second press
    copied: Copied,
    /// the runs shown, all of them or those of the one inspected
    lines: Vec<Line>,
    known: HashSet<String>,
    /// the connection came back, and the automations are not said again yet: a change would write over what was saved
    /// meanwhile
    stale: bool,
    outside: outside::Outside,
    /// what the ages are written from, in milliseconds
    now: i64,
}

/// What the board is drawn from, read once a frame.
struct Board<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    clock: Clock<'static>,
    state: &'a TriggersState,
    sessions: HashMap<&'a str, &'a Session>,
}

impl<'a> Board<'a> {
    fn of(app: &'a Snowkite) -> Self {
        let sessions = app.state.sessions().iter().map(|session| (session.id.as_str(), session)).collect();
        Self { app, theme: &app.look.theme, clock: Clock::at(app, app.automations.now), state: app.state.teams.automations(), sessions }
    }

    fn preferences(&self) -> Option<&'a Preferences> {
        self.app.state.store.preferences()
    }

    fn paused(&self) -> bool {
        self.preferences().and_then(|preferences| preferences.automata_paused).unwrap_or_default()
    }

    fn session(&self, run: &TriggerRun) -> Option<&'a Session> {
        self.sessions.get(run.session_id.as_deref()?).copied()
    }

    fn status(&self, run: &TriggerRun) -> RunStatus {
        run_status(run, self.session(run))
    }

    fn runs(&self, trigger: &str) -> impl Iterator<Item = &'a TriggerRun> {
        self.state.runs.iter().filter(move |run| run.trigger_id == trigger)
    }

    /// Its last run, tests left out.
    fn last(&self, trigger: &str) -> Option<&'a TriggerRun> {
        self.runs(trigger).find(|run| run.source != RunSource::Test)
    }

    /// The sessions it started that are at work, the first one waiting for a go before the others.
    fn working(&self, trigger: &str) -> Vec<&'a Session> {
        let busy = self.runs(trigger).filter(|run| matches!(self.status(run), RunStatus::Working | RunStatus::Asking));
        let mut working: Vec<_> = busy.filter_map(|run| self.session(run)).collect();
        if let Some(at) = working.iter().position(|session| asks(session)) {
            working.swap(0, at);
        }
        working
    }

    /// The run whose script is at work, when no session is.
    fn script(&self, trigger: &str) -> Option<&'a TriggerRun> {
        script_run_of(&self.state.runs, trigger)
    }

    fn next(&self, trigger: &Trigger) -> Option<i64> {
        clock::next_start(&trigger.input, self.clock.now, self.clock.zone).filter(|_| trigger.input.enabled)
    }

    fn sorted(&self) -> Vec<&'a Trigger> {
        // those that never start after those that will, the paused ones last
        let rank = |trigger: &Trigger| match (self.app.automations.by_name, trigger.input.enabled) {
            (true, _) => 0,
            (_, false) => i64::MAX,
            _ => self.next(trigger).unwrap_or(i64::MAX - 1),
        };
        let mut ranked: Vec<_> = self.state.triggers.iter().map(|trigger| ((rank(trigger), fold_query(&trigger.input.name)), trigger)).collect();
        ranked.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(Ordering::Equal));
        ranked.into_iter().map(|(_, trigger)| trigger).collect()
    }

    /// The one inspected: the one picked, or the first one where there is room for both.
    fn picked(&self, narrow: bool) -> Option<&'a Trigger> {
        let chosen = self.app.automations.chosen.as_ref().and_then(|id| self.state.triggers.iter().find(|trigger| trigger.id == *id));
        chosen.or_else(|| {
            let sorted = self.sorted();
            let first = filed::first(self.app, &sorted.iter().map(|trigger| trigger.id.as_str()).collect::<Vec<_>>());
            sorted.into_iter().find(|trigger| !narrow && first.as_ref() == Some(&trigger.id))
        })
    }

    fn can(&self, kind: &str) -> bool {
        can(&self.app.state.store, kind, None)
    }

    /// Whether the runs of another program have their view.
    fn outside(&self) -> bool {
        let state = self.app.state.teams.automata();
        let folder = self.preferences().and_then(|preferences| preferences.automata_folder.as_deref()).unwrap_or_default();
        (!folder.is_empty() || !state.running.is_empty() || !state.recent.is_empty()) && self.can("automatonLog")
    }
}

fn asks(session: &Session) -> bool {
    session.state == SessionState::Perm
}

/// What the editor is open on, while it takes the board's place.
pub fn editing(app: &Snowkite) -> Option<&Editing> {
    app.automations.editing.as_ref()
}

/// Opens the editor, or closes it.
pub fn edit(app: &mut Snowkite, on: Option<Editing>) {
    if on.is_some() && app.automations.view == View::Outside {
        app.automations.view = View::List;
    }
    app.automations.editing = on;
    relist(app);
}

/// Works out the runs listed: only the rows in view are built, from these.
fn relist(app: &mut Snowkite) {
    if !app.automations.open {
        return;
    }
    let board = Board::of(app);
    let page = &app.automations;
    let cancels = board.can("cancelTriggerRun");
    // the lists there are, each with its title when it has one
    let mut lists: Vec<(Option<String>, Vec<usize>)> = vec![];
    let runs = board.state.runs.iter().enumerate();
    if page.view == View::History {
        for (at, run) in runs.filter(|(_, run)| !page.failed || needs_check(Some(tone_of(board.status(run))))) {
            let day = Some(board.clock.heading(run.at as i64));
            match lists.last_mut() {
                Some((title, list)) if *title == day => list.push(at),
                _ => lists.push((day, vec![at])),
            }
        }
    } else if page.all_runs
        && let Some(trigger) = board.picked(false)
    {
        lists.push((None, runs.filter(|(_, run)| run.trigger_id == trigger.id).map(|(at, _)| at).collect()));
    }
    let mut lines = vec![];
    for (title, list) in lists {
        lines.extend(title.map(|title| Line::Day { title, count: list.len() }));
        let bare = list.iter().all(|&at| run_action(&board.state.runs[at], board.session(&board.state.runs[at]), cancels).is_none());
        lines.extend(list.into_iter().map(|at| Line::Run { at, bare }));
    }
    app.automations.lines = lines;
}

/// The one inspected once the page is open.
pub fn choose(app: &mut Snowkite, id: &str) {
    app.automations.chosen = Some(id.to_owned());
}

fn pick(app: &mut Snowkite, id: &str, all_runs: bool, tx: &mut Tx) {
    let page = &mut app.automations;
    page.chosen = Some(id.to_owned());
    page.editing = None;
    page.all_runs = all_runs;
    page.copied = Copied::default();
    if page.view == View::Outside {
        page.view = View::List;
    }
    tx.scroll_to_instant("auto-body", 0.0, 0.0);
    relist(app);
}

fn show_view(app: &mut Snowkite, view: View, tx: &mut Tx) {
    app.automations.editing = None;
    app.automations.view = view;
    relist(app);
    outside::ensure(app, tx);
}

/// Shows a session in place of the page.
fn follow(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_automata(false, None, None, false));
    app.show(session, tx);
}

fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) {
    // refused: the reason is said
    app.act(tx, |desk| desk.send(message));
}

fn run_now(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    send(app, &ClientMessage::RunTrigger { id: id.to_owned(), test: None, body: None }, tx);
}

fn cancel(app: &mut Snowkite, run: &str, tx: &mut Tx) {
    send(app, &ClientMessage::CancelTriggerRun { id: run.to_owned() }, tx);
}

fn interrupt(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    send(app, &ClientMessage::Interrupt { session_id: session.to_owned() }, tx);
}

fn remove(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    send(app, &ClientMessage::DeleteTrigger { id: id.to_owned() }, tx);
}

pub fn restore(app: &mut Snowkite, id: &str, at: u64, tx: &mut Tx) {
    let message = ClientMessage::RestoreTrigger { id: id.to_owned(), at };
    let (sent, effects) = app.state.edit(|state, effects| state.teams.tell(&state.store, message, effects));
    app.apply(effects, tx);
    if !sent {
        app.act(tx, |desk| desk.toast(ToastKind::Error, t().common.notices.not_connected));
    }
}

/// Turns an automation on or off.
fn toggle(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(trigger) = app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == id) else { return };
    let mut input = trigger.input.clone();
    input.enabled = !input.enabled;
    let read_at = app.state.teams.trigger_revision(id);
    let (saved, effects) = if app.automations.stale {
        (Err(NotSaved::NoServer), Default::default())
    } else {
        app.state.edit(|state, effects| state.teams.save_trigger(&state.store, Some(id), read_at, &input, effects))
    };
    app.apply(effects, tx);
    let errors = &t().automata.triggers.errors;
    let why = match saved {
        Ok(()) => return,
        Err(NotSaved::NoServer) => t().common.notices.not_connected,
        Err(NotSaved::Trigger(error)) => errors.get(error.as_str()).unwrap_or(errors.invalid),
        Err(_) => errors.unknown,
    };
    app.act(tx, |desk| desk.toast(ToastKind::Error, why));
}

fn pause_all(app: &mut Snowkite, paused: bool, tx: &mut Tx) {
    let preferences = Preferences { automata_paused: Some(paused), ..Preferences::default() };
    send(app, &ClientMessage::Preferences { preferences: Box::new(preferences) }, tx);
}

/// The address another program calls to start it, its key included.
fn copy_hook(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let state = app.state.teams.automations();
    let Some(trigger) = state.triggers.iter().find(|trigger| trigger.id == id) else { return };
    let public = app.state.store.preferences().and_then(|preferences| preferences.hooks_address.as_deref()).filter(|address| !address.is_empty());
    let base = public.map_or_else(|| state.hook_base.clone(), |address| format!("{address}/hooks"));
    let address = format!("{base}/{}/{}", trigger.id, *trigger.token);
    tx.copy_then(address, |app: &mut Snowkite, copied, tx| {
        if copied.is_ok() {
            app.automations.copied.trigger_tx(1.5, tx);
            tx.announce(t().automata.board.detail.hook_copied, LiveRegion::Polite);
        }
    });
}

/// The page opened or closed, or was asked for a run.
fn moved(app: &mut Snowkite, tx: &mut Tx) {
    let ui = app.state.desk.ui();
    let (open, run, fresh) = (ui.automata_open, ui.automaton_id.is_some(), ui.automata_fresh);
    if open && !app.automations.open {
        let reads = can(&app.state.store, "automatonLog", None);
        let manages = can(&app.state.store, "saveTrigger", None);
        let outside = run && reads;
        app.automations = Automations {
            open: true,
            now: tx.unix_ms(),
            view: if outside { View::Outside } else { View::List },
            editing: (fresh && manages && !outside).then_some(Editing { id: None, test: false }),
            known: app.state.teams.automations().triggers.iter().map(|trigger| trigger.id.clone()).collect(),
            stale: app.automations.stale,
            ..Automations::default()
        };
        relist(app);
    } else if !open {
        app.automations = Automations { stale: app.automations.stale, ..Automations::default() };
        return;
    }
    outside::ensure(app, tx);
}

/// The server said what the automations are, or what became of a run.
fn told(app: &mut Snowkite) {
    let triggers = &app.state.teams.automations().triggers;
    let page = &mut app.automations;
    if !page.open {
        return;
    }
    let added = triggers.iter().find(|trigger| !page.known.contains(&trigger.id)).map(|trigger| trigger.id.clone());
    page.known = triggers.iter().map(|trigger| trigger.id.clone()).collect();
    if added.is_some() {
        (page.chosen, page.editing, page.all_runs) = (added, None, false);
    }
    let gone = |id: &Option<String>| id.as_ref().is_some_and(|id| !page.known.contains(id));
    if page.editing.as_ref().is_some_and(|editing| gone(&editing.id)) {
        page.editing = None;
    }
    if gone(&page.chosen) {
        (page.chosen, page.all_runs) = (None, false);
    }
    relist(app);
}

impl Place for Automations {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        list::page(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Pages) => moved(app, tx),
            Change::Store(store::Change::Server) => {
                app.automations.stale = true;
                app.automations.outside.again = true;
            }
            Change::Teams(teams::Change::Automations) => {
                app.automations.stale = false;
                told(app);
            }
            Change::Teams(teams::Change::Automata) => outside::ensure(app, tx),
            Change::Teams(teams::Change::RunLog(run)) => outside::heard(app, run),
            // a run is what its session is doing
            Change::Store(_) => relist(app),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if !app.automations.open || tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let mut changed = app.automations.copied.poll(now);
        let wall = tx.unix_ms();
        if wall - app.automations.now >= EVERY {
            app.automations.now = wall;
            relist(app);
            changed = true;
        }
        tx.wake_after(std::time::Duration::from_millis((EVERY - (wall - app.automations.now)).clamp(1, EVERY).unsigned_abs()));
        changed
    }
}

/// The filter chosen.
fn filter(app: &Snowkite) -> snowkite_core::state::teams::board::BoardFilter {
    FILTERS[app.automations.filter]
}
