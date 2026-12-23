//! What the server says, as it opens and closes things. The store has heard the message already.

use std::collections::HashSet;

use super::super::layout::docking::mod_of_slot;
use super::super::layout::pip::went_to_page;
use super::super::layout::stack::{self, FOCUS_TILING as TILING};
use super::{Change, Click, Desk, PanelView, SearchResults, TrustRequest, saved_layout};
use crate::protocol::{ClientMessage, LogLevel, Message, Preferences, Session, SessionState};
use crate::rules::list_sections::place_session;
use crate::rules::machines::machine_of;
use crate::state::store::Store;
use crate::state::store::machines::place_of;
use crate::words::t;

const MAX_SERVER_LOG: usize = 500;
/// The lane of the shared browser (`shared/browser.ts`): its own agent drives it, as it drives its own (lane 0).
const SHARED_LANE: u64 = 99;

/// Why a session waits for the user (`attentionKind`, src/state/queue.ts).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Waits {
    Question,
    Permission,
    Finished,
    Error,
}

/// What a session was before a message changed it, to tell what is new.
pub struct Glance {
    state: SessionState,
    /// for its first permission, whether it is a question
    asks: Option<bool>,
    turns: u64,
    paused: bool,
    failed: bool,
    last: u64,
}

impl Glance {
    fn of(session: &Session) -> Self {
        Self {
            state: session.state.clone(),
            asks: session.permissions.first().map(|asked| asked.questions.is_some() || asked.secrets.is_some()),
            turns: session.turns,
            paused: session.state == SessionState::Wait && session.paused_until.is_some(),
            failed: session.turn_failed,
            last: session.quiet_from.unwrap_or(session.last_seq),
        }
    }

    fn waits(&self, seen: u64) -> Option<Waits> {
        let unseen = self.last > seen;
        if self.state == SessionState::Perm || self.asks.is_some() {
            return Some(if self.asks == Some(true) { Waits::Question } else { Waits::Permission });
        }
        if self.state == SessionState::Error {
            return unseen.then_some(Waits::Error);
        }
        let done = self.state == SessionState::Wait && self.turns > 0 && !self.paused && unseen;
        done.then_some(if self.failed { Waits::Error } else { Waits::Finished })
    }
}

/// The folder a session works for (`projectOf`, src/state/projects.ts).
fn project_of(session: &Session) -> String {
    let path = session.worktree.as_ref().map(|worktree| &worktree.home).filter(|home| !home.is_empty()).or(session.checkout.as_ref()).unwrap_or(&session.cwd);
    place_of(session.machine.as_deref(), path)
}

impl Desk {
    /// Asked before the store hears `message`: what the session it is about was until now.
    pub(in crate::state) fn before(message: &Message, store: &Store) -> Option<Glance> {
        let Message::Session { session } = message else { return None };
        store.sessions().iter().find(|known| known.id == session.id).map(Glance::of)
    }
}

impl Click<'_> {
    pub(in crate::state) fn hear(&mut self, message: &Message, before: Option<Glance>) {
        match message {
            Message::Hello { browsers, .. } => {
                self.desk.browsers.clone_from(browsers);
                self.hello();
            }
            Message::Machine { id, hello, .. } => {
                self.desk.browsers.extend(hello.browsers.clone());
                self.machine_spoke(id);
            }
            Message::Machines { .. } => self.machines_listed(),
            Message::Session { session } => self.session_changed(&session.id, before),
            Message::Forgotten { session_id } => self.forget(session_id, true),
            Message::Teams { state } => {
                let runs: HashSet<String> = state.runs.iter().map(|run| run.id.clone()).collect();
                let launching = self.desk.ui.launching.as_ref();
                let launched = state.runs.iter().find(|run| launching == Some(&run.team_id) && !self.desk.runs.contains(&run.id)).cloned();
                self.desk.runs = runs;
                if let Some(run) = launched {
                    self.desk.ui.launching = None;
                    if let Some(lead) = run.lead_session_id.filter(|_| run.ended != Some(true)) {
                        self.select(Some(&lead));
                    }
                }
            }
            Message::TeamError { error } => {
                if let Some(team) = self.desk.ui.launching.take() {
                    self.open_teams(true, Some(&team));
                }
                self.desk.ui.team_error = Some(error.clone());
                self.changed(Change::Pages);
            }
            Message::TrustNeeded { cwd, code, machine } => {
                // only for what was just asked: a machine's answer goes back to it, never to this computer
                let options = match machine {
                    None => self.desk.last_create.clone(),
                    Some(id) => self.desk.ui.machine_start.as_ref().filter(|start| start.machine == *id).map(|start| start.options.clone()),
                };
                if let Some(options) = options {
                    self.desk.ui.trust = Some(TrustRequest { cwd: cwd.clone(), code: code.clone(), options, machine: machine.clone() });
                    self.changed(Change::Dialogs);
                }
            }
            Message::Toast { kind, text, r#ref, machine } => self.server_toast(kind, text, r#ref.as_deref(), machine.as_deref()),
            Message::ModCreated { id, .. } => {
                if std::mem::take(&mut self.desk.mod_here) {
                    self.desk.ui.made_here = Some(id.clone());
                    self.desk.ui.mods_in_making.push(id.clone());
                    self.changed(Change::Mods);
                } else {
                    self.open_mod(id);
                }
            }
            Message::Mods { mods } => {
                let making = std::mem::take(&mut self.desk.ui.mods_in_making);
                for id in making {
                    match mods.iter().find(|found| found.id == id) {
                        Some(found) if found.draft => self.desk.ui.mods_in_making.push(id),
                        Some(found) => self.toast(LogLevel::Info, &(t().mods.ready)(&found.name)),
                        None => {}
                    }
                }
            }
            Message::Logs { entries, cleared } => {
                self.desk.ui.server_logs = Some(entries.clone());
                if *cleared == Some(true) {
                    self.desk.ui.shown_toasts.clear();
                }
                self.changed(Change::Logs);
            }
            // only once the list was asked for: before, the list it asks for will hold this line
            Message::LogEntry { entry } => {
                if let Some(lines) = &mut self.desk.ui.server_logs {
                    lines.push(entry.clone());
                    lines.drain(..lines.len().saturating_sub(MAX_SERVER_LOG));
                    self.changed(Change::Logs);
                }
            }
            // an answer to an older query, overtaken by the one typed since, is dropped
            Message::SearchResults { id, query, hits } if *id == self.desk.search_id => {
                self.desk.ui.search_results = Some(SearchResults { id: *id, query: query.clone(), hits: hits.clone() });
                self.changed(Change::Search);
            }
            Message::Inspection { session_id, inspection } => {
                let answers = self.desk.ui.inspections.entry(session_id.clone()).or_default();
                answers.retain(|answer| std::mem::discriminant(answer) != std::mem::discriminant(inspection));
                answers.push(inspection.clone());
                self.changed(Change::Answer);
            }
            Message::Notes { folder, files } => {
                self.desk.ui.notes = Some((folder.clone(), files.clone()));
                self.changed(Change::Answer);
            }
            Message::Note { note, outcome } => {
                self.desk.ui.last_note = Some((note.clone(), outcome.clone()));
                self.changed(Change::Answer);
            }
            Message::NoteMatches { query, matches } => {
                self.desk.ui.note_matches = Some((query.clone(), matches.clone()));
                self.changed(Change::Answer);
            }
            Message::Browser { session_id, lane, browser } => self.browser_told(session_id, *lane, browser.as_ref()),
            Message::Absence { absence } => {
                self.desk.ui.absence = Some(absence.clone());
                self.changed(Change::Absence);
            }
            _ => {}
        }
    }

    /// Whether a session is here, or of a machine still listed: its windows are kept for it.
    fn awaits_machine(&self, id: &str) -> bool {
        machine_of(id).is_some_and(|machine| self.store.machine(machine).is_some())
    }

    /// The first words of a connection. At the start, the windows come back as they were; after a reconnection they
    /// stay. Those of a session that is gone close, those of a machine not heard yet wait for it.
    fn hello(&mut self) {
        let sessions: HashSet<String> = self.store.sessions().iter().map(|session| session.id.clone()).collect();
        let first_start = !self.desk.remembers && self.desk.ui.columns.is_empty() && self.desk.focused.is_none();
        self.desk.remembers = true;
        let (mut columns, focused) = match self.desk.saved.take() {
            Some(saved) => {
                let (columns, focused) = saved_layout(Some(&saved));
                // the grid of the last start: the sizes set by hand are carried over from it, not dropped
                self.desk.ui.columns.clone_from(&columns);
                (columns, focused)
            }
            None => (self.desk.ui.columns.clone(), self.desk.focused.clone()),
        };
        // the windows of a machine's sessions not known yet wait for it
        self.desk.awaited.retain(|id, _| machine_of(id).is_some_and(|machine| self.store.machine(machine).is_some()));
        let mut free = std::mem::take(&mut self.desk.ui.free);
        for id in columns.iter().flatten().chain(free.boxes.keys()) {
            if mod_of_slot(id).is_none() && !sessions.contains(id) && self.awaits_machine(id) {
                self.desk.awaited.insert(id.clone(), free.boxes.get(id).copied());
            }
        }
        free.boxes.retain(|id, _| sessions.contains(id));
        free.order.retain(|id| free.boxes.contains_key(id));
        let open_mods = &self.desk.ui.open_mods;
        let keeps = |id: &String| match mod_of_slot(id) {
            Some(found) => open_mods.iter().any(|open| open == found),
            None => sessions.contains(id) && !free.boxes.contains_key(id),
        };
        for column in &mut columns {
            column.retain(&keeps);
        }
        columns.retain(|column| !column.is_empty());
        self.arrange(columns, Some(free));
        let focused = focused.filter(|id| self.is_open(id)).or_else(|| self.desk.open.first().cloned());
        match focused {
            Some(id) => self.focus(&id),
            None => self.desk.focused = None,
        }
        if self.desk.ui.pip.as_ref().is_some_and(|pip| !sessions.contains(&pip.session_id) && !self.awaits_machine(&pip.session_id)) {
            self.close_pip();
        }
        self.reopen_awaited();
        // nothing was ever left: the first session that is not at rest, so that the window says something
        if first_start
            && self.desk.open.is_empty()
            && let Some(first) = self.store.sessions().iter().find(|session| !session.resting).map(|session| session.id.clone())
        {
            self.show(&first);
        }
        // asked of a machine: there already, or the link that held the request went with the connection
        self.open_asked_of(None);
        self.give_up_start(|_| true);
        self.desk.ui.awaiting_new = false;
    }

    /// Opens again the windows that waited for their machine, now that their sessions are there.
    fn reopen_awaited(&mut self) {
        let back: Vec<String> = self.desk.awaited.keys().filter(|id| self.session(id).is_some()).cloned().collect();
        if back.is_empty() {
            return;
        }
        for id in back {
            match self.desk.awaited.remove(&id).flatten() {
                Some(rect) => self.place_window(&id, rect),
                None => {
                    if let Some(columns) = stack::add_to(&self.desk.ui.columns, &id, self.max_columns(), TILING) {
                        self.arrange(columns, None);
                    }
                }
            }
        }
        if self.desk.focused.is_none()
            && let Some(first) = self.desk.open.first().cloned()
        {
            self.focus(&first);
        }
    }

    /// Takes the windows of a session away. `forever`: with what is remembered of them; else its machine is only closed
    /// to this computer for now, and its window waits for it.
    fn forget(&mut self, id: &str, forever: bool) {
        if self.is_open(id) {
            if !forever {
                self.desk.awaited.insert(id.to_owned(), self.desk.ui.free.boxes.get(id).copied());
            }
            self.close(id);
        }
        let ui = &mut self.desk.ui;
        ui.views.remove(id);
        ui.lanes.remove(id);
        ui.pages.remove(id);
        ui.inspections.remove(id);
        if !forever {
            return;
        }
        ui.branch_snoozes.remove(id);
        self.desk.awaited.remove(id);
        if self.desk.ui.pip.as_ref().is_some_and(|pip| pip.session_id == id) {
            self.close_pip();
        }
    }

    /// A machine told its sessions anew: its windows that waited open, those of what it no longer has close.
    fn machine_spoke(&mut self, machine: &str) {
        let known: Vec<String> = self.desk.open.iter().chain(self.desk.awaited.keys()).chain(self.desk.ui.branch_snoozes.keys()).cloned().collect();
        for id in known {
            if machine_of(&id) == Some(machine) && self.session(&id).is_none() {
                self.forget(&id, true);
            }
        }
        self.reopen_awaited();
        // the session asked of it may have started while the link was away: then only this says so
        self.open_asked_of(None);
        if let Some(focused) = self.desk.focused.clone().filter(|id| machine_of(id) == Some(machine) && !self.desk.hidden && !self.desk.ui.recap_open) {
            self.mark_seen(&focused);
        }
    }

    fn machines_listed(&mut self) {
        let theirs: Vec<String> = self.desk.open.iter().chain(self.desk.awaited.keys()).filter(|id| machine_of(id).is_some()).cloned().collect();
        for id in theirs {
            if self.store.holds(&id) {
                continue;
            }
            let machine = machine_of(&id).and_then(|machine| self.store.machine(machine));
            match machine {
                None => self.forget(&id, true),
                Some(machine) if machine.shut() && self.is_open(&id) => self.forget(&id, false),
                Some(_) => {}
            }
        }
        let lost = self.desk.ui.machine_start.as_ref().is_some_and(|start| self.store.machine(&start.machine).is_none_or(|machine| machine.shut()));
        if lost {
            self.give_up_start(|_| true);
        }
    }

    /// The session asked of a machine, when it is among those told (`only`: that one), told by the request's id.
    fn open_asked_of(&mut self, only: Option<&str>) {
        let Some(start) = &self.desk.ui.machine_start else { return };
        let found = self.store.sessions().iter().filter(|session| only.is_none_or(|id| session.id == id));
        let found = found.into_iter().find(|session| session.machine.as_ref() == Some(&start.machine) && session.r#ref.as_ref() == Some(&start.reference));
        let Some(id) = found.map(|session| session.id.clone()) else { return };
        self.desk.ui.machine_start = None;
        self.changed(Change::Started);
        self.open_awaited(&id);
    }

    /// Stops waiting for a session asked of a machine that can no longer say whether it started.
    fn give_up_start(&mut self, lost: impl Fn(&str) -> bool) {
        let Some(start) = self.desk.ui.machine_start.take_if(|start| lost(&start.machine)) else { return };
        let name = self.store.machine(&start.machine).map(|machine| machine.listed.name.clone()).unwrap_or_default();
        self.changed(Change::Dialogs);
        self.toast(LogLevel::Error, &(t().composer.launcher.may_not_have_started)(&name));
    }

    /// The session the user asked for showed up: it opens, in the section of the list and the project it belongs to.
    fn open_awaited(&mut self, id: &str) {
        let Some(project) = self.session(id).map(project_of) else { return };
        self.desk.ui.launcher_open = false;
        self.changed(Change::Dialogs);
        if let Some(section) = self.desk.ui.new_session_section.take()
            && let Some(sections) = self.store.preferences().and_then(|preferences| preferences.list_sections.as_ref())
            && sections.sections.iter().any(|known| known.id == section)
        {
            let list_sections = Some(place_session(sections, id, Some(&section)));
            self.send(&ClientMessage::Preferences { preferences: Box::new(Preferences { list_sections, ..Preferences::default() }) });
        }
        // started in another project than the one in sight: the filter follows it
        if !self.desk.ui.project.is_empty() {
            self.set_project(&project);
        }
        if self.desk.open.len() > 1 && stack::add_to(&self.desk.ui.columns, id, self.max_columns(), TILING).is_some() {
            self.toggle_open(id);
        } else {
            self.show(id);
        }
    }

    fn session_changed(&mut self, id: &str, before: Option<Glance>) {
        let Some(session) = self.session(id) else { return };
        let (now, machine) = (Glance::of(session), session.machine.clone());
        let team = session.team.as_ref().is_some_and(|team| team.member != "lead");
        let hidden = session.hidden && !matches!(now.state, SessionState::Perm | SessionState::Error);
        if before.is_none() && self.desk.ui.awaiting_new && machine == self.desk.awaited_on {
            self.desk.ui.awaiting_new = false;
            self.open_awaited(id);
        }
        self.open_asked_of(Some(id));
        // only the window the user is in: another that finishes still rings and waits to be seen
        if self.desk.focused.as_deref() == Some(id) && !self.desk.hidden && !self.desk.ui.recap_open {
            self.mark_seen(id);
        }
        if self.desk.ui.muted {
            return;
        }
        let seen = self.store.seen().get(id).copied().unwrap_or(0);
        let waits = now.waits(seen);
        let rings = waits.is_some_and(|waits| waits != Waits::Error && !(waits == Waits::Finished && team) && !hidden);
        if rings && before.as_ref().is_none_or(|before| before.waits(seen) != waits) {
            self.changed(Change::Chime);
        }
        if now.state == SessionState::Error && before.is_some_and(|before| before.state != SessionState::Error) {
            self.changed(Change::ErrorChime);
        }
    }

    fn server_toast(&mut self, kind: &LogLevel, text: &str, reference: Option<&str>, machine: Option<&str>) {
        let asked = |desk: &Desk| reference.is_some() && desk.ui.machine_start.as_ref().map(|start| start.reference.as_str()) == reference;
        if let Some(machine) = machine {
            // named, so that it does not read as this computer's
            let Some(name) = self.store.machine(machine).map(|machine| machine.listed.name.clone()) else { return };
            if asked(self.desk) {
                self.desk.ui.machine_start = None;
            }
            self.toast(kind.clone(), &format!("{name}: {text}"));
            return;
        }
        // kept by the server among its own lines: not among this window's
        self.put_toast(kind.clone(), text);
        if *kind == LogLevel::Error {
            self.desk.ui.awaiting_new = false;
        }
        if asked(self.desk) {
            self.desk.ui.machine_start = None;
        }
    }

    fn browser_told(&mut self, session: &str, lane: u64, browser: Option<&crate::protocol::BrowserState>) {
        let id = if lane == 0 { session.to_owned() } else { format!("{session}.{lane}") };
        let previous = self.desk.browsers.remove(&id);
        if let Some(browser) = browser {
            self.desk.browsers.insert(id, browser.clone());
        } else if self.desk.ui.pip.as_ref().is_some_and(|pip| pip.session_id == session && pip.lane == lane) {
            // its browser closed: nothing left to float
            self.close_pip();
        }
        // a tester takes its browser to a page out of sight: it floats. A session's own agent only lights its globe
        let testing = lane != 0 && lane != SHARED_LANE;
        let auto = self.store.preferences().and_then(|preferences| preferences.auto_pip).unwrap_or(true);
        if !auto || !testing || self.desk.ui.pip.is_some() || !went_to_page(previous.as_ref(), browser) {
            return;
        }
        let Some(state) = self.session(session).map(|session| session.state.clone()) else { return };
        let running = matches!(state, SessionState::Starting | SessionState::Work | SessionState::Perm);
        let dismissed = running && self.desk.pip_dismissed.iter().any(|dismissed| dismissed == session);
        let shown = self.desk.focused.as_deref() == Some(session) || self.is_open(session);
        if !dismissed && !(shown && self.desk.ui.panel(session) == PanelView::Browser) {
            self.open_pip(session, lane);
        }
    }

    /// Whether the window is in front, and whether the user is at the computer.
    pub fn presence(&mut self, visible: bool, here: bool) {
        let was = !self.desk.hidden && !self.desk.away;
        (self.desk.hidden, self.desk.away) = (!visible, !here);
        // what happened in the open session meanwhile is seen once the user is back
        if !was
            && visible
            && here
            && !self.desk.ui.recap_open
            && let Some(focused) = self.desk.focused.clone()
        {
            self.mark_seen(&focused);
        }
    }
}
