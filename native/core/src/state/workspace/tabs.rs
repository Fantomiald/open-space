//! The integrated terminal (`src/state/terminals.ts`, shared/terminal.ts): the tabs of every session, the one each
//! session's panel shows, whether its panel is open, and what a code block's Run button pastes into it. The server owns
//! the tabs (`terminalTabs`); the window only keeps which one it shows. A tab's output is not kept here: its view reads
//! it from the messages (`terminal::said`), and draws it with [`super::terminal::Engine`].

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Change, Notice, send};
use crate::protocol::{BackgroundTask, ClientMessage, DevServer, Message, ProjectCommand, TerminalMode, TerminalTab};
use crate::rules::machines::machine_of;
use crate::rules::shortcuts::{KeyPress, ShortcutAction, action_of, combo_of, resolve_shortcuts};
use crate::state::Effects;
use crate::state::store::{Connection, Store};

/// The panels' height, in pixels.
const INITIAL_HEIGHT: f64 = 260.0;
const MIN_HEIGHT: f64 = 120.0;

/// Text for a tab's shell, pasted as the user would (bracketed, so several lines wait together); `run`: Enter after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Paste {
    pub text: String,
    pub run: bool,
}

/// A tab this window asked for (`terminalOpen`), until the server answers its request (`terminalOpened`).
#[derive(Debug, Clone, PartialEq)]
pub struct Opening {
    pub session_id: String,
    /// what to paste into it once made
    pub paste: Option<Paste>,
    /// the project's command it runs, by its name
    pub run: Option<String>,
}

/// The tabs as the window knows them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    pub tabs: Vec<TerminalTab>,
    /// the tab each session's panel shows, by session
    pub active: BTreeMap<String, String>,
    /// the tabs asked for and not answered yet, by request
    pub opening: BTreeMap<String, Opening>,
    /// by tab: what its view has to paste
    pub pastes: BTreeMap<String, Paste>,
}

/// The book once the server lists the tabs again. A tab still there stays shown (a tab another page opened takes
/// nothing from it); a shown tab gone gives way to the one after it, else the one before; a session that had none shown
/// shows its first. A tab this window asked for is shown by [`after_opened`], whichever of the two messages comes first.
pub fn after_tabs(book: Book, tabs: Vec<TerminalTab>) -> Book {
    let ids: HashSet<&str> = tabs.iter().map(|tab| tab.id.as_str()).collect();
    let mut active = BTreeMap::new();
    for tab in &tabs {
        let session = &tab.session_id;
        if active.contains_key(session) {
            continue;
        }
        let current = book.active.get(session);
        let shown = match current {
            Some(current) if ids.contains(current.as_str()) => current.clone(),
            _ => {
                let before: Vec<&str> = tabs_of(&book.tabs, session).map(|tab| tab.id.as_str()).collect();
                let at = current.and_then(|current| before.iter().position(|id| id == current));
                let neighbour = at.and_then(|at| before[at + 1..].iter().chain(before[..at].iter().rev()).find(|id| ids.contains(**id)));
                neighbour.map_or_else(|| tab.id.clone(), |id| (*id).to_owned())
            }
        };
        active.insert(session.clone(), shown);
    }
    let mut pastes = book.pastes;
    pastes.retain(|id, _| ids.contains(id.as_str()));
    Book { tabs, active, opening: book.opening, pastes }
}

/// The book once the server answered one of this window's requests: its tab is shown, with what waited to be pasted in
/// it; refused (no tab), the request is forgotten, so asking again opens one.
pub fn after_opened(mut book: Book, request: &str, terminal: Option<&str>) -> Book {
    let Some(asked) = book.opening.remove(request) else { return book };
    let Some(terminal) = terminal else { return book };
    book.active.insert(asked.session_id, terminal.to_owned());
    if let Some(paste) = asked.paste {
        book.pastes.insert(terminal.to_owned(), paste);
    }
    book
}

/// The request of a tab being opened for the session, if any.
pub fn opening_for<'a>(book: &'a Book, session: &str) -> Option<&'a str> {
    book.opening.iter().find(|(_, asked)| asked.session_id == session).map(|(request, _)| request.as_str())
}

/// A session's tabs, in the server's order.
pub fn tabs_of<'a>(tabs: &'a [TerminalTab], session: &'a str) -> impl Iterator<Item = &'a TerminalTab> {
    tabs.iter().filter(move |tab| tab.session_id == session)
}

/// The shortcut that shows and hides the terminal (Settings > Shortcuts): the one key a focused terminal leaves to the
/// window.
pub fn is_terminal_shortcut(press: &KeyPress, store: &Store) -> bool {
    let own = store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    combo_of(press).is_some_and(|combo| action_of(&combo, &resolve_shortcuts(&own)) == Some(ShortcutAction::Terminal))
}

#[derive(Debug)]
pub struct Tabs {
    book: Book,
    /// false: the server has no pseudo-terminal, the integrated terminal is off
    available: bool,
    /// the sessions whose panel is open
    shown: BTreeSet<String>,
    height: f64,
    /// the size of the last terminal fitted to its panel: a new tab starts at it, before its own view fits it
    size: (u16, u16),
    requests: u64,
    /// what each session's project offers to run
    commands: BTreeMap<String, Vec<ProjectCommand>>,
    servers: Vec<DevServer>,
}

pub fn local_address(port: u16) -> String {
    format!("http://localhost:{port}")
}

pub fn servers_of<'a>(servers: &'a [DevServer], session: &'a str) -> impl Iterator<Item = &'a DevServer> {
    servers.iter().filter(move |server| server.session_id == session)
}

pub fn tasks_beside<'a>(tasks: &'a [BackgroundTask], servers: &[DevServer], session: &str) -> Vec<&'a BackgroundTask> {
    tasks.iter().filter(|task| !servers_of(servers, session).any(|server| server.task_id.as_ref() == Some(&task.id))).collect()
}

impl Default for Tabs {
    fn default() -> Self {
        Self { book: Book::default(), available: false, shown: BTreeSet::new(), height: INITIAL_HEIGHT, size: (80, 24), requests: 0, commands: BTreeMap::new(), servers: vec![] }
    }
}

impl Tabs {
    pub fn book(&self) -> &Book {
        &self.book
    }

    pub fn commands(&self, session: &str) -> &[ProjectCommand] {
        self.commands.get(session).map_or(&[], Vec::as_slice)
    }

    pub fn servers(&self) -> &[DevServer] {
        &self.servers
    }

    /// Whether the project's command of this name runs in a tab of the session.
    pub fn runs(&self, session: &str, name: &str) -> bool {
        tabs_of(&self.book.tabs, session).any(|tab| tab.run.as_deref() == Some(name) && tab.exit_code.is_none())
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn shown(&self, session: &str) -> bool {
        self.shown.contains(session)
    }

    /// Kept between two starts, under `terminalHeight`.
    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn set_height(&mut self, height: f64, effects: &mut Effects) {
        self.height = height.max(MIN_HEIGHT).round();
        effects.changed(Change::Terminals);
    }

    pub fn note_size(&mut self, columns: u16, rows: u16) {
        self.size = (columns, rows);
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::TerminalOpened { request_id, terminal_id, error, machine } => {
                // an answer counts from the computer asked only: a machine says nothing for this one, nor for another
                let asked = self.book.opening.get(request_id).and_then(|asked| machine_of(&asked.session_id));
                if asked != machine.as_deref() {
                    return;
                }
                if let Some(error) = error {
                    effects.changed(Change::Notice(Notice::Server(error.clone())));
                }
                let terminal = terminal_id.as_deref().filter(|_| error.is_none());
                self.book = after_opened(std::mem::take(&mut self.book), request_id, terminal);
                effects.changed(Change::Terminals);
            }
            // each computer lists its own tabs (this one, or a machine): the others' stay
            Message::TerminalTabs { available, tabs, machine } => {
                let others = self.book.tabs.iter().filter(|tab| machine_of(&tab.id) != machine.as_deref()).cloned();
                let all = others.chain(tabs.iter().cloned()).collect();
                self.book = after_tabs(std::mem::take(&mut self.book), all);
                if machine.is_none() {
                    self.available = *available;
                    // without a terminal on the server, nothing asked for will come
                    if !available {
                        self.book.opening.clear();
                    }
                }
                effects.changed(Change::Terminals);
            }
            Message::ProjectCommands { session_id, commands } => {
                self.commands.insert(session_id.clone(), commands.clone());
                effects.changed(Change::Terminals);
            }
            Message::DevServers { servers, machine } => {
                self.servers.retain(|server| machine_of(&server.session_id) != machine.as_deref());
                self.servers.extend(servers.iter().cloned());
                effects.changed(Change::Terminals);
            }
            _ => {}
        }
    }

    /// A connection lost or made again: the answers to what was asked before will not come. Lost, a command still
    /// waiting for its tab is dropped and said: it would run by itself once the server is back.
    pub(super) fn forget_asked(&mut self, store: &Store, effects: &mut Effects) {
        let lost = store.connection() != Connection::Live;
        let unsaid = lost && (!self.book.pastes.is_empty() || self.book.opening.values().any(|asked| asked.paste.is_some()));
        if self.book.opening.is_empty() && !unsaid {
            return;
        }
        self.book.opening.clear();
        if lost {
            self.book.pastes.clear();
        }
        effects.changed(Change::Terminals);
        if unsaid {
            effects.changed(Change::Notice(Notice::NotConnected));
        }
    }

    /// A machine lost: what waited for its terminals (a tab asked for, a command to paste or run) is dropped, and said.
    pub(super) fn drop_waiting(&mut self, lost: &[String], store: &Store, effects: &mut Effects) {
        let there = |id: &str| machine_of(id).filter(|machine| lost.iter().any(|lost| lost == machine)).map(str::to_owned);
        let mut dropped = None;
        self.book.pastes.retain(|terminal, _| {
            let machine = there(terminal);
            dropped = dropped.take().or(machine.clone());
            machine.is_none()
        });
        self.book.opening.retain(|_, asked| {
            let machine = there(&asked.session_id);
            dropped = dropped.take().or(machine.clone());
            machine.is_none()
        });
        let Some(id) = dropped else { return };
        let name = store.machine(&id).map_or(id, |machine| machine.listed.name.clone());
        effects.changed(Change::Terminals);
        effects.changed(Change::Notice(Notice::MachineDropped(name)));
    }

    /// Opens or closes a session's panel; open, it has a tab (a first one is asked for).
    pub fn show(&mut self, session: &str, shown: bool, store: &Store, effects: &mut Effects) {
        if shown {
            self.shown.insert(session.to_owned());
        } else {
            self.shown.remove(session);
        }
        effects.changed(Change::Terminals);
        if shown && tabs_of(&self.book.tabs, session).next().is_none() && opening_for(&self.book, session).is_none() {
            self.open_tab(session, None, None, store, effects);
        }
    }

    /// A new tab in the session's folder, shown once the server made it, `paste` pasted into it.
    pub fn open_tab(&mut self, session: &str, paste: Option<Paste>, run: Option<&ProjectCommand>, store: &Store, effects: &mut Effects) {
        self.requests += 1;
        let request = format!("tab-{}", self.requests);
        let message =
            ClientMessage::TerminalOpen { session_id: session.to_owned(), cols: self.size.0.into(), rows: self.size.1.into(), request_id: request.clone(), run: run.cloned() };
        if send(&message, store, effects) {
            self.book.opening.insert(request, Opening { session_id: session.to_owned(), paste, run: run.map(|run| run.name.clone()) });
            effects.changed(Change::Terminals);
        }
    }

    /// Asks what the session's project offers to run: nothing runs.
    pub fn ask_commands(&self, session: &str, store: &Store, effects: &mut Effects) {
        send(&ClientMessage::ProjectCommands { session_id: session.to_owned() }, store, effects);
    }

    /// Runs a command of the project in a tab of its own: the one it already runs in is shown, one it ended in is
    /// replaced.
    pub fn run_command(&mut self, session: &str, command: &ProjectCommand, store: &Store, effects: &mut Effects) {
        let mine: Vec<(String, bool)> =
            tabs_of(&self.book.tabs, session).filter(|tab| tab.run.as_ref() == Some(&command.name)).map(|tab| (tab.id.clone(), tab.exit_code.is_none())).collect();
        let asked = |book: &Book| book.opening.values().any(|asked| asked.session_id == session && asked.run.as_ref() == Some(&command.name));
        let running = mine.iter().find(|(_, running)| *running);
        if let Some((id, _)) = running {
            self.pick(session, id, effects);
        } else if !asked(&self.book) {
            for (ended, _) in &mine {
                self.close(ended, store, effects);
            }
            self.open_tab(session, None, Some(command), store, effects);
        }
        if running.is_some() || asked(&self.book) {
            self.show(session, true, store, effects);
        }
    }

    pub fn pick(&mut self, session: &str, terminal: &str, effects: &mut Effects) {
        self.book.active.insert(session.to_owned(), terminal.to_owned());
        effects.changed(Change::Terminals);
    }

    /// Ends the tab's shell, and the tab.
    pub fn close(&self, terminal: &str, store: &Store, effects: &mut Effects) {
        send(&ClientMessage::TerminalClose { terminal_id: terminal.to_owned() }, store, effects);
    }

    /// Pastes into the session's shown tab, a new one when it has none still running, and shows the panel.
    pub fn run(&mut self, session: &str, paste: Paste, store: &Store, effects: &mut Effects) {
        // nothing is kept for a computer that is away: it would run by itself once it is back
        let why = match machine_of(session) {
            _ if store.connection() != Connection::Live => Some(Notice::NotConnected),
            Some(machine) if super::reach_of(store, Some(machine)).is_none() => {
                Some(Notice::MachineOffline(store.machine(machine).map_or(machine, |machine| &machine.listed.name).to_owned()))
            }
            _ => None,
        };
        if let Some(why) = why {
            effects.changed(Change::Notice(why));
            return;
        }
        // a tab that runs one command reads no other
        let running: Vec<&String> = tabs_of(&self.book.tabs, session).filter(|tab| tab.exit_code.is_none() && tab.run.is_none()).map(|tab| &tab.id).collect();
        let target = running.iter().find(|id| Some(**id) == self.book.active.get(session)).or(running.first()).map(|id| (*id).clone());
        match target {
            Some(target) => {
                self.book.active.insert(session.to_owned(), target.clone());
                self.book.pastes.insert(target, paste);
            }
            None => match opening_for(&self.book, session).filter(|asked| self.book.opening[*asked].run.is_none()).map(str::to_owned) {
                Some(asked) => {
                    self.book.opening.insert(asked, Opening { session_id: session.to_owned(), paste: Some(paste), run: None });
                }
                None => self.open_tab(session, Some(paste), None, store, effects),
            },
        }
        self.show(session, true, store, effects);
    }

    /// The tab's view made its paste.
    pub fn pasted(&mut self, terminal: &str, effects: &mut Effects) {
        if self.book.pastes.remove(terminal).is_some() {
            effects.changed(Change::Terminals);
        }
    }

    /// The room's screen, Ctrl/Cmd+Alt+T, the palette and a session's menu open a terminal: the session's panel (its
    /// first tab made if it has none, closed if open) when the settings put the terminal in Snowkite and it can, or when
    /// the session is on a machine (no window of this computer reaches it), else a window of the computer in the
    /// session's folder (no session: the default folder). `panel_for`: the session whose panel opens, when it is not the
    /// one whose folder the window opens in (the room's screen is the user's own).
    pub fn open_terminal(&mut self, session: Option<&str>, panel_for: Option<&str>, store: &Store, effects: &mut Effects) {
        let internal = self.available && store.preferences().and_then(|preferences| preferences.terminal_mode.clone()) == Some(TerminalMode::Internal);
        match panel_for.filter(|panel| internal || machine_of(panel).is_some()) {
            Some(panel) => self.show(panel, !self.shown(panel), store, effects),
            None => {
                send(&ClientMessage::OpenTerminal { session_id: session.map(str::to_owned) }, store, effects);
            }
        }
    }
}

#[cfg(test)]
mod tests;
