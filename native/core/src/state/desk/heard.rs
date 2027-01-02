//! What the server says, as it opens and closes things. The store has heard the message already.

use std::collections::HashSet;

use super::super::layout::docking::{mod_of_slot, mod_slot};
use super::super::layout::stack::{self, FOCUS_TILING as TILING};
use super::tabs::standing_in;
use super::{Change, Click, Desk, PanelView, SearchResults, Studio, ToastKind, TrustRequest, saved_layout};
use crate::protocol::{ClientMessage, LogLevel, Message, Mod, Preferences, Session, SessionState, TypedText};
use crate::rules::app_preferences::{AppPreferences, News, wants_news};
use crate::rules::list_sections::place_session;
use crate::rules::machines::machine_of;
use crate::rules::simulator::SIMULATOR_LANE;
use crate::state::store::Store;
use crate::state::store::machines::place_of;
use crate::words::t;

/// Why a session waits for the user (`attentionKind`, src/state/queue.ts).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Waits {
    Question,
    Permission,
    Finished,
    Error,
}

impl Waits {
    fn news(self) -> News {
        match self {
            Self::Question => News::Question,
            Self::Permission => News::Permission,
            Self::Finished => News::Finished,
            Self::Error => News::Error,
        }
    }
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
    pub(in crate::state) fn before(&mut self, message: &Message, store: &Store) -> Option<Glance> {
        // the store drops a session before its tab closes: it keeps its place in the bar until then
        if matches!(message, Message::Forgotten { .. } | Message::Machine { .. } | Message::Machines { .. }) {
            self.leaving = store.sessions().iter().filter(|session| self.tabs.group_of(&session.id).is_some()).cloned().collect();
        }
        let Message::Session { session } = message else { return None };
        store.sessions().iter().find(|known| known.id == session.id).map(Glance::of)
    }
}

impl Click<'_> {
    pub(in crate::state) fn hear(&mut self, message: &Message, before: Option<Glance>) {
        match message {
            Message::Session { session } => self.note_run(&session.id),
            Message::Hello { .. } | Message::Machine { .. } => {
                let ids: Vec<String> = self.store.sessions().iter().map(|session| session.id.clone()).collect();
                ids.iter().for_each(|id| self.note_run(id));
            }
            Message::Teams { state } => {
                self.desk.run_tags = state.runs.iter().filter_map(|run| Some((run.id.clone(), run.tags.clone()?))).collect();
            }
            _ => {}
        }
        match message {
            Message::Preferences { .. } => self.apply_layout(),
            Message::Hello { absence, simulators, .. } => {
                self.desk.ui.absence = absence.clone();
                // a simulator does not outlive the server: the window it floated in goes with it
                let running = |id: &String| simulators.as_ref().is_some_and(|all| all.contains_key(id));
                if self.desk.ui.pip.as_ref().is_some_and(|pip| pip.lane == SIMULATOR_LANE && !running(&pip.session_id)) {
                    self.close_pip();
                }
                // what was asked before the link broke gets no answer any more: the catalogue offers it again
                self.desk.ui.mods_installing.clear();
                self.desk.ui.mods_asked = 0;
                self.hello();
            }
            Message::Machine { id, .. } => self.machine_spoke(id),
            Message::Machines { .. } => self.machines_listed(),
            Message::Session { session } => self.session_changed(&session.id, before),
            Message::Forgotten { session_id } => self.let_go(std::slice::from_ref(session_id), true),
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
            Message::Simulator { session_id, simulator: None } => {
                if self.desk.ui.pip.as_ref().is_some_and(|pip| pip.lane == SIMULATOR_LANE && pip.session_id == *session_id) {
                    self.close_pip();
                }
            }
            Message::Toast { kind, text, r#ref, machine, back } => {
                let kind = if *kind == LogLevel::Error { ToastKind::Error } else { ToastKind::Info };
                self.server_toast(kind, text, r#ref.as_deref(), machine.as_deref());
                self.give_back(back.as_deref().unwrap_or_default());
            }
            Message::ModCreated { id, .. } => {
                if std::mem::take(&mut self.desk.mod_here) {
                    self.desk.ui.made_here = Some(id.clone());
                    self.desk.ui.mods_in_making.push(id.clone());
                    self.changed(Change::Mods);
                } else if self.desk.ui.mods_asked > 0 {
                    self.desk.ui.mods_asked -= 1;
                    if self.desk.ui.studio == Some(Studio::Sent) {
                        self.desk.ui.studio = Some(Studio::On(id.clone()));
                    }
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
                        Some(found) => {
                            let ui = &mut self.desk.ui;
                            let watched = ui.studio == Some(Studio::On(id));
                            if found.banner && !watched {
                                ui.banner_ready = Some(found.id.clone());
                            }
                            if !found.banner || (ui.settings_open && !watched) {
                                self.toast(ToastKind::Success, &(t().mods.ready)(&found.name));
                            }
                        }
                        None => {}
                    }
                }
                self.installed(mods);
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
            Message::NoteMatches { query, matches } => {
                self.desk.ui.note_matches = Some((query.clone(), matches.clone()));
                self.changed(Change::Answer);
            }
            Message::Absence { absence } => {
                self.desk.ui.absence = Some(absence.clone());
                self.changed(Change::Absence);
            }
            _ => {}
        }
        self.desk.leaving.clear();
    }

    /// The mods asked of the catalogue that are there: put in the dashboard, or beside the one it is a copy of.
    fn installed(&mut self, mods: &[Mod]) {
        let of = |found: &Mod, entry: &str| found.catalog.as_ref().is_some_and(|origin| origin.id == entry);
        self.desk.ui.mods_installing.retain(|entry| !mods.iter().any(|found| of(found, entry)));
        if let Some(found) = self.desk.install_here.as_ref().and_then(|entry| mods.iter().find(|found| of(found, entry))) {
            self.desk.install_here = None;
            self.desk.ui.made_here = Some(found.id.clone());
            self.changed(Change::Mods);
        }
        let Some(asked) = self.desk.beside_of.clone() else { return };
        let Some(copy) = mods.iter().find(|found| of(found, &asked.entry) && !asked.known.contains(&found.id)) else { return };
        self.desk.beside_of = None;
        self.open_mod_page(None);
        let slot = mod_slot(&asked.id);
        if !self.desk.ui.columns.iter().flatten().any(|other| *other == slot) {
            self.close_mod(&asked.id);
            self.open_mod(&asked.id);
        }
        self.open_mod(&copy.id);
    }

    /// What was typed for a session of a machine and did not reach it.
    fn give_back(&mut self, back: &[TypedText]) {
        for TypedText { session_id, text } in back {
            let returned = self.desk.ui.returned.entry(session_id.clone()).or_default();
            if !returned.is_empty() {
                returned.push('\n');
            }
            returned.push_str(text);
            self.changed(Change::Returned(session_id.clone()));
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
        let launch = !std::mem::replace(&mut self.desk.greeted, true);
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
        // in tabs, a window whose session is gone shows another of its tabs, and those not restored are left closed
        let in_tabs = self.desk.tabbed();
        let shown_before: Vec<String> = columns.iter().flatten().chain(free.boxes.keys()).cloned().collect();
        let restore = self.store.preferences().and_then(|preferences| preferences.restore_tabs) != Some(false);
        let held = |id: &str| sessions.contains(id) || self.awaits_machine(id);
        let stays = |id: &str| held(id) && (!launch || restore || shown_before.iter().any(|shown| shown == id));
        let replaced = if in_tabs { self.desk.tabs.stand_ins(&shown_before, |id| mod_of_slot(id).is_some() || (sessions.contains(id) && stays(id))) } else { Vec::new() };
        let kept_tabs = in_tabs.then(|| self.desk.tabs.keeping(stays));
        free = standing_in(free, &replaced);
        free.boxes.retain(|id, _| sessions.contains(id));
        free.order.retain(|id| free.boxes.contains_key(id));
        if let Some(tabs) = kept_tabs {
            self.set_tabs(tabs);
        }
        let waiting = self.desk.tabs.clone();
        let standing = |id: &String| replaced.iter().find(|(gone, _)| gone == id).map_or_else(|| id.clone(), |(_, other)| other.clone());
        let focused = focused.map(|id| standing(&id));
        for id in columns.iter_mut().flatten() {
            *id = standing(id);
        }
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
        // none of them is known yet (another machine's): the tabs wait for it
        if in_tabs && self.desk.open.is_empty() {
            self.set_tabs(waiting);
        }
        let focused = focused.filter(|id| self.is_open(id)).or_else(|| self.desk.open.first().cloned());
        match focused {
            Some(id) => self.focus_again(&id),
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
        self.apply_layout();
    }

    /// Opens again the windows that waited for their machine, now that their sessions are there.
    fn reopen_awaited(&mut self) {
        let back: Vec<String> = self.desk.awaited.keys().filter(|id| self.session(id).is_some()).cloned().collect();
        if back.is_empty() {
            return;
        }
        for id in back {
            let rect = self.desk.awaited.remove(&id).flatten();
            if self.desk.tabbed() {
                if self.desk.open.is_empty() {
                    self.open_tab(&id, true);
                } else if self.desk.tabs.group_of(&id).is_none() {
                    let beside = self.desk.focused.clone().or_else(|| self.desk.open.first().cloned());
                    self.set_tabs(self.desk.tabs.with_tab(&id, beside.as_deref(), false));
                }
                continue;
            }
            match rect {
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

    /// Takes the sessions `gone` out of the windows. `forever`: with what is remembered of them; else their machine is
    /// only closed to this computer for now, and their windows wait for it.
    fn let_go(&mut self, gone: &[String], forever: bool) {
        if forever {
            self.hand_over(gone);
        }
        while let Some(id) = self.desk.open.iter().find(|open| gone.contains(open)).cloned() {
            if !forever {
                self.desk.awaited.insert(id.clone(), self.desk.ui.free.boxes.get(&id).copied());
            }
            if forever || !self.desk.tabbed() {
                self.close(&id);
            } else {
                self.step_aside(&id, gone);
            }
        }
        if forever {
            self.set_tabs(self.desk.tabs.keeping(|id| !gone.iter().any(|gone| gone == id)));
        }
        for id in gone {
            self.forget(id, forever);
        }
    }

    /// What is held by session, of one that is gone.
    fn forget(&mut self, id: &str, forever: bool) {
        let ui = &mut self.desk.ui;
        ui.views.remove(id);
        ui.lanes.remove(id);
        ui.pages.remove(id);
        ui.inspections.remove(id);
        if !forever {
            return;
        }
        ui.returned.remove(id);
        // the window goes back to the session it was taken out for
        ui.alone.retain(|window, shown| window != id && shown != id);
        ui.branch_snoozes.remove(id);
        self.desk.awaited.remove(id);
        self.desk.runs.remove(id);
        if self.desk.ui.pip.as_ref().is_some_and(|pip| pip.session_id == id) {
            self.close_pip();
        }
    }

    fn note_run(&mut self, id: &str) {
        if let Some(run) = self.session(id).and_then(|session| session.team.as_ref()).map(|team| team.run_id.clone()) {
            self.desk.runs.insert(id.to_owned(), run);
        }
    }

    /// The sessions something is held of: in a window, waiting for one, or as a tab, open or closed.
    fn placed(&self) -> impl Iterator<Item = &String> {
        self.desk.open.iter().chain(self.desk.awaited.keys()).chain(self.desk.tabs.groups.iter().flatten()).chain(&self.desk.tabs.closed)
    }

    /// A machine told its sessions anew: its windows that waited open, those of what it no longer has close.
    fn machine_spoke(&mut self, machine: &str) {
        let known = self.placed().chain(self.desk.ui.branch_snoozes.keys());
        let gone: Vec<String> = known.filter(|id| machine_of(id) == Some(machine) && self.session(id).is_none()).cloned().collect();
        self.let_go(&gone, true);
        self.reopen_awaited();
        // the session asked of it may have started while the link was away: then only this says so
        self.open_asked_of(None);
        if let Some(focused) = self.desk.focused.clone().filter(|id| machine_of(id) == Some(machine) && !self.desk.hidden && !self.desk.ui.recap_open) {
            self.mark_seen(&focused);
        }
    }

    fn machines_listed(&mut self) {
        let theirs: Vec<String> = self.placed().filter(|id| machine_of(id).is_some() && !self.store.holds(id)).cloned().collect();
        let of = |id: &String| machine_of(id).and_then(|machine| self.store.machine(machine));
        let removed: Vec<String> = theirs.iter().filter(|id| of(id).is_none()).cloned().collect();
        let shut: Vec<String> = theirs.iter().filter(|id| of(id).is_some_and(|machine| machine.shut())).cloned().collect();
        self.let_go(&removed, true);
        self.let_go(&shut, false);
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
        self.toast(ToastKind::Error, &(t().composer.launcher.may_not_have_started)(&name));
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
        if self.desk.tabbed() {
            self.open_tab(id, true);
        } else if self.desk.open.len() > 1 && stack::add_to(&self.desk.ui.columns, id, self.max_columns(), TILING).is_some() {
            self.toggle_open(id);
        } else {
            self.show(id);
        }
        // it comes up among the others there
        self.open_swarm_panel(None);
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
        // read last: it copies the settings
        let wanted = |news| wants_news(news, &self.store.preferences().map(AppPreferences::of).unwrap_or_default());
        let rings = waits.is_some_and(|waits| waits != Waits::Error && !(waits == Waits::Finished && team) && !hidden);
        let rings = rings && before.as_ref().is_none_or(|before| before.waits(seen) != waits) && waits.is_some_and(|waits| wanted(waits.news()));
        let failed = now.state == SessionState::Error && before.is_some_and(|before| before.state != SessionState::Error) && wanted(News::Error);
        if rings {
            let blocked = matches!(waits, Some(Waits::Permission | Waits::Question));
            self.changed(Change::Chime { blocked });
        }
        if failed {
            self.changed(Change::ErrorChime);
        }
    }

    fn server_toast(&mut self, kind: ToastKind, text: &str, reference: Option<&str>, machine: Option<&str>) {
        let asked = |desk: &Desk| reference.is_some() && desk.ui.machine_start.as_ref().map(|start| start.reference.as_str()) == reference;
        if let Some(machine) = machine {
            // named, so that it does not read as this computer's
            let Some(name) = self.store.machine(machine).map(|machine| machine.listed.name.clone()) else { return };
            if asked(self.desk) {
                self.desk.ui.machine_start = None;
            }
            if kind == ToastKind::Error && self.desk.awaited_on.as_deref() == Some(machine) {
                self.desk.ui.awaiting_new = false;
            }
            self.toast(kind, &format!("{name}: {text}"));
            return;
        }
        // kept by the server among its own lines: not among this window's
        self.put_toast(kind, text);
        if kind == ToastKind::Error {
            self.desk.ui.awaiting_new = false;
            self.desk.beside_of = None;
            if self.desk.ui.studio == Some(Studio::Sent) {
                self.desk.ui.studio = Some(Studio::Ask);
            }
            // what was asked of the mods did not happen
            if !std::mem::take(&mut self.desk.ui.mods_installing).is_empty() | (std::mem::take(&mut self.desk.ui.mods_asked) > 0) {
                self.changed(Change::Mods);
            }
        }
        if asked(self.desk) {
            self.desk.ui.machine_start = None;
        }
    }

    /// A browser was told of, after the workspace heard it. `arrived`: a tester took it to a page.
    pub(in crate::state) fn browser_told(&mut self, session: &str, lane: u64, running: bool, arrived: bool) {
        if !running && self.desk.ui.pip.as_ref().is_some_and(|pip| pip.session_id == session && pip.lane == lane) {
            // its browser closed: nothing left to float
            self.close_pip();
        }
        // out of sight, a tester's page floats; a session's own agent only lights its globe
        let auto = self.store.preferences().and_then(|preferences| preferences.auto_pip).unwrap_or(true);
        if !arrived || !auto || self.desk.ui.pip.is_some() {
            return;
        }
        let Some(state) = self.session(session).map(|session| session.state.clone()) else { return };
        let turning = matches!(state, SessionState::Starting | SessionState::Work | SessionState::Perm);
        let dismissed = turning && self.desk.pip_dismissed.iter().any(|dismissed| dismissed == session);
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
