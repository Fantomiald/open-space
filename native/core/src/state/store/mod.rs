//! What the server says: the connection, the sessions and their logs, the messages being written, the settings, the
//! folders, what was seen, and the machines this computer drives, each kept apart from it. The half of
//! `src/state/sessions.ts` that hears the server.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use serde_json::json;

use super::Effects;
use crate::protocol::{
    AppUpdate, Aside, BranchRow, ClaudeDefaults, Conversation, CrewMember, DeviceScope, EditorChoice, FolderRepo, Logged, MachineLinking, Message, Mod, OwnDevice, Preferences,
    RootSuggestion, Session, SlashCommand, StartPoints,
};
use crate::rules::machines::machine_of;

pub mod drafts;
pub mod log;
pub mod machines;
mod partials;
pub mod scope;

use drafts::Drafts;
pub use log::Log;
use log::{Live, Logs};
use machines::{Home, Machine, place_of, told_by};
use partials::Partials;

/// The agent whose messages make the conversation; a sub-agent's are shown apart.
pub(super) const MAIN: &str = "chef";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the server is gone, refuses, or is back
    Server,
    /// sessions added or removed, or all of them sent again
    Sessions,
    /// one session changed
    Session(String),
    /// the text being written in this session changed
    Writing(String),
    Mods,
    Crew,
    /// the settings, the folders chosen, the first start
    Preferences,
    /// the commands of this computer and of its folders
    Commands,
    Models,
    /// what was asked about folders: listed, searched, their conversations and branches
    Folders,
    Aside(String),
    /// Claude Code on this computer, the app and its editors
    Claude,
    /// the quota and the agents signed in
    Usage,
    /// this window as a linked device, and what it may do
    Device,
    /// the machines listed, and what each said of itself
    Machines,
    /// what was seen: to be remembered
    Seen,
    /// what is typed and not sent: to be remembered
    Drafts,
}

/// Where the connection stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Connection {
    /// not spoken to yet
    #[default]
    Connecting,
    Live,
    /// the server does not answer
    Stopped,
    /// it answers and no longer takes the pair link
    Unpaired,
}

/// The conversations of a folder, to go on with one: the last asked.
#[derive(Debug)]
pub struct Conversations {
    /// by [`place_of`]
    pub cwd: String,
    pub query: String,
    pub everywhere: bool,
    pub list: Vec<Conversation>,
}

#[derive(Debug)]
pub struct Branches {
    pub root: String,
    pub rows: Vec<BranchRow>,
    pub failed: Vec<String>,
}

#[derive(Default)]
pub struct Store {
    connection: Connection,
    sessions: Vec<Session>,
    mods: Vec<Mod>,
    logs: Logs,
    partials: Partials,
    asides: BTreeMap<String, Aside>,
    crew: Vec<CrewMember>,
    /// this computer
    here: Home,
    machines: BTreeMap<String, Machine>,
    linking: Option<MachineLinking>,
    /// how many times a machine spoke
    snapshots: u64,
    onboarded: bool,
    roots_locked: bool,
    claude_defaults: Option<Box<ClaudeDefaults>>,
    app_update: Option<AppUpdate>,
    editors: Vec<EditorChoice>,
    root_suggestions: Option<Vec<RootSuggestion>>,
    folder_repos: BTreeMap<String, Option<FolderRepo>>,
    start_points: BTreeMap<String, StartPoints>,
    conversations: Option<Conversations>,
    branches: BTreeMap<String, Branches>,
    device: Option<Box<OwnDevice>>,
    scope: Option<DeviceScope>,
    seen: BTreeMap<String, u64>,
    drafts: Drafts,
}

/// Asks the server for what a log is missing.
fn ask(session: &str, after: u64, effects: &mut Effects) {
    effects.send.push(json!({ "t": "log", "sessionId": session, "after": after }));
}

/// A machine not heard yet offers nothing: never what this computer offers.
static UNHEARD: LazyLock<Home> = LazyLock::new(Home::default);

impl Store {
    pub fn connection(&self) -> Connection {
        self.connection
    }

    /// The server was there, or was tried, and is not.
    pub fn gone(&self) -> bool {
        matches!(self.connection, Connection::Stopped | Connection::Unpaired)
    }

    /// Those of this computer and of its machines.
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn mods(&self) -> &[Mod] {
        &self.mods
    }

    /// The log of a session shown, or closed not long ago.
    pub fn log(&self, session: &str) -> Option<&Log> {
        self.logs.get(session)
    }

    /// The text a session's agent is writing.
    pub fn writing(&self, session: &str) -> Option<&str> {
        self.writing_by(session, MAIN)
    }

    /// The text one of its agents is writing, by the id its events give it.
    pub fn writing_by(&self, session: &str, who: &str) -> Option<&str> {
        self.partials.get(session, who)
    }

    /// The side question of a session and its answer, while shown.
    pub fn aside(&self, session: &str) -> Option<&Aside> {
        self.asides.get(session)
    }

    pub fn crew(&self) -> &[CrewMember] {
        &self.crew
    }

    /// What this computer (none) or a machine offers.
    pub fn home(&self, machine: Option<&str>) -> &Home {
        match machine {
            None => &self.here,
            Some(id) => self.machines.get(id).map_or(&UNHEARD, |machine| &machine.home),
        }
    }

    /// The commands offered in a session folder (those of no folder until it was probed), or with no folder.
    pub fn commands_in(&self, cwd: Option<&str>, machine: Option<&str>) -> &[SlashCommand] {
        let home = self.home(machine);
        cwd.and_then(|cwd| home.folder_commands.get(&place_of(machine, cwd))).unwrap_or(&home.commands)
    }

    pub fn machine(&self, id: &str) -> Option<&Machine> {
        self.machines.get(id)
    }

    pub fn machines(&self) -> impl Iterator<Item = &Machine> {
        self.machines.values()
    }

    /// The link to a machine being made.
    pub fn linking(&self) -> Option<&MachineLinking> {
        self.linking.as_ref()
    }

    /// This computer's settings, once the server told them.
    pub fn preferences(&self) -> Option<&Preferences> {
        self.here.preferences.as_deref()
    }

    pub fn onboarded(&self) -> bool {
        self.onboarded
    }

    pub fn roots_locked(&self) -> bool {
        self.roots_locked
    }

    pub fn claude_defaults(&self) -> Option<&ClaudeDefaults> {
        self.claude_defaults.as_deref()
    }

    pub fn app_update(&self) -> Option<&AppUpdate> {
        self.app_update.as_ref()
    }

    pub fn editors(&self) -> &[EditorChoice] {
        &self.editors
    }

    /// The sessions of this computer whose process runs another Claude Code than the one installed.
    pub fn outdated(&self) -> impl Iterator<Item = &Session> {
        let installed = self.here.claude.as_ref().and_then(|claude| claude.version.as_deref());
        self.sessions
            .iter()
            .filter(move |session| installed.is_some() && session.machine.is_none() && session.claude_version.is_some() && session.claude_version.as_deref() != installed)
    }

    pub fn root_suggestions(&self) -> Option<&[RootSuggestion]> {
        self.root_suggestions.as_deref()
    }

    /// What a folder asked about is in git, by [`place_of`]: the inner none for one in no repository.
    pub fn folder_repo(&self, place: &str) -> Option<Option<&FolderRepo>> {
        self.folder_repos.get(place).map(Option::as_ref)
    }

    /// What else a session can start from in a folder's repository, by [`place_of`].
    pub fn start_points(&self, place: &str) -> Option<&StartPoints> {
        self.start_points.get(place)
    }

    pub fn conversations(&self) -> Option<&Conversations> {
        self.conversations.as_ref()
    }

    /// The branches of a folder's repository, by [`place_of`].
    pub fn branches(&self, place: &str) -> Option<&Branches> {
        self.branches.get(place)
    }

    /// This window as a linked device of the computer.
    pub fn device(&self) -> Option<&OwnDevice> {
        self.device.as_deref()
    }

    /// What it may send ([`scope::can`]); none for a computer: everything.
    pub fn scope(&self) -> Option<&DeviceScope> {
        self.scope.as_ref()
    }

    /// Up to where each session was seen, here or on another screen: kept between two starts, under `seen`.
    pub fn seen(&self) -> &BTreeMap<String, u64> {
        &self.seen
    }

    /// Kept between two starts, under `drafts`.
    pub fn drafts(&self) -> &Drafts {
        &self.drafts
    }

    /// What was remembered at the last start, given back before the server speaks.
    pub fn restore(&mut self, seen: BTreeMap<String, u64>, drafts: Drafts) {
        (self.seen, self.drafts) = (seen, drafts);
    }

    pub(super) fn write_draft(&mut self, session: &str, words: &str, effects: &mut Effects) {
        if self.drafts.write(session, words) {
            effects.changed(Change::Drafts);
        }
    }

    /// The user is looking at this session: what it shows now is no longer news. `here`: they are at the computer;
    /// `opened`: they just went to it, which is what one marked as unread waits for.
    pub(super) fn mark_seen(&mut self, id: &str, here: bool, opened: bool, effects: &mut Effects) {
        let Some(session) = self.sessions.iter().find(|session| session.id == id) else { return };
        let seen = if session.unread { !opened } else { self.seen.get(id).copied().unwrap_or(0) >= session.last_seq };
        if !here || seen {
            return;
        }
        self.seen.insert(id.to_owned(), session.last_seq);
        effects.changed(Change::Seen);
        // the user's other screens count it as seen too
        if session.unread || session.seen_seq.unwrap_or(0) < session.last_seq {
            effects.send.push(json!({ "t": "seen", "sessionId": id, "seq": session.last_seq }));
        }
    }

    /// Raised to what the user saw on another screen.
    fn adopt_seen(&mut self, sessions: &[Session], effects: &mut Effects) {
        for session in sessions {
            let seen = session.seen_seq.unwrap_or(0);
            if seen > self.seen.get(&session.id).copied().unwrap_or(0) {
                self.seen.insert(session.id.clone(), seen);
                effects.changed(Change::Seen);
            }
        }
    }

    /// Whether a session is still there: one of a machine that has not spoken yet is waited for.
    pub(super) fn holds(&self, id: &str) -> bool {
        self.sessions.iter().any(|session| session.id == id) || self.away(id)
    }

    fn away(&self, id: &str) -> bool {
        machine_of(id).and_then(|machine| self.machines.get(machine)).is_some_and(|machine| machine.heard.is_none() && !machine.shut())
    }

    pub(super) fn logs(&self) -> impl Iterator<Item = (&String, &Log)> {
        self.logs.iter()
    }

    /// Holds the logs of the sessions shown and of the last ones closed: a new one is asked from its start.
    pub(super) fn keep(&mut self, shown: &[String], effects: &mut Effects) {
        for id in self.logs.keep(shown) {
            ask(id, 0, effects);
        }
    }

    pub(super) fn load_earlier(&mut self, session: &str, effects: &mut Effects) {
        if let Some(before) = self.logs.get_mut(session).and_then(Log::ask_earlier) {
            effects.send.push(json!({ "t": "log", "sessionId": session, "after": 0, "before": before }));
        }
    }

    pub(super) fn lost(&mut self, connection: Connection, effects: &mut Effects) {
        if std::mem::replace(&mut self.connection, connection) != connection {
            effects.changed(Change::Server);
        }
        // the answers on their way went with it
        for (_, log) in self.logs.iter_mut() {
            log.wait(false);
        }
    }

    /// Takes the sessions `gone` names out. `forever`: with what is remembered of them; else their machine is only
    /// closed to this computer for now.
    fn let_go(&mut self, gone: impl Fn(&str) -> bool, forever: bool, effects: &mut Effects) {
        let before = self.sessions.len();
        self.sessions.retain(|session| !gone(&session.id));
        if self.sessions.len() != before {
            effects.changed(Change::Sessions);
        }
        for id in self.partials.retain(|id| !gone(id)) {
            effects.changed(Change::Writing(id));
        }
        self.logs.retain(|id| !gone(id));
        self.asides.retain(|id, _| {
            let gone = gone(id);
            if gone {
                effects.changed(Change::Aside(id.clone()));
            }
            !gone
        });
        if !forever {
            return;
        }
        if self.drafts.keep(|id| !gone(id)) {
            effects.changed(Change::Drafts);
        }
        let before = self.seen.len();
        self.seen.retain(|id, _| !gone(id));
        if self.seen.len() != before {
            effects.changed(Change::Seen);
        }
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Some(machine) = told_by(message) {
            self.heard_from(machine, message, effects);
            return;
        }
        match message {
            Message::Hello { .. } => self.hello(message, effects),
            Message::Session { session } => {
                self.adopt_seen(std::slice::from_ref(session), effects);
                match self.sessions.iter_mut().find(|known| known.id == session.id) {
                    Some(known) => {
                        *known = (**session).clone();
                        effects.changed(Change::Session(session.id.clone()));
                    }
                    None => {
                        self.sessions.push((**session).clone());
                        effects.changed(Change::Sessions);
                    }
                }
            }
            Message::Forgotten { session_id } => {
                self.let_go(|id| id == session_id, true, effects);
            }
            Message::Ev { session_id, seq, at, ev } => {
                // whether or not its log is held: the draft has its whole message, or none is coming
                if self.partials.after(session_id, ev) {
                    effects.changed(Change::Writing(session_id.clone()));
                }
                let Some(log) = self.logs.get_mut(session_id) else { return };
                if let Live::Missed(after) = log.live(Logged { seq: *seq, at: *at, ev: ev.clone() }) {
                    ask(session_id, after, effects);
                }
            }
            Message::Log { session_id, events, before, .. } => {
                if let Some(log) = self.logs.get_mut(session_id) {
                    match before {
                        Some(_) => {
                            log.put_before(events);
                            effects.changed(Change::Session(session_id.clone()));
                        }
                        None => log.merge(events),
                    }
                }
            }
            Message::Partial { session_id, who, text } => {
                self.partials.put(session_id, who, text);
                effects.changed(Change::Writing(session_id.clone()));
            }
            Message::Aside { session_id, aside } => {
                match aside {
                    Some(aside) => {
                        self.asides.insert(session_id.clone(), aside.clone());
                    }
                    None => {
                        self.asides.remove(session_id);
                    }
                }
                effects.changed(Change::Aside(session_id.clone()));
            }
            Message::Teams { state } => {
                if self.drafts.keep_runs(|run| state.runs.iter().any(|each| each.id == run)) {
                    effects.changed(Change::Drafts);
                }
            }
            Message::Mods { mods } => {
                self.mods.clone_from(mods);
                effects.changed(Change::Mods);
            }
            Message::Crew { crew } => {
                self.crew.clone_from(crew);
                effects.changed(Change::Crew);
            }
            Message::Preferences { preferences, roots, onboarded, claude_defaults, .. } => {
                self.here.roots.clone_from(roots);
                self.onboarded = *onboarded;
                self.claude_defaults = Some(claude_defaults.clone());
                self.set_preferences(preferences, effects);
            }
            Message::Machines { machines, linking } => self.machines_listed(machines, linking.as_ref(), effects),
            // its sessions stay: nothing is sent to it until it speaks again
            Message::MachineCut { id } => {
                if let Some(machine) = self.machines.get_mut(id) {
                    machine.heard = None;
                    effects.changed(Change::Machines);
                }
            }
            Message::Machine { id, sessions, hello } => {
                self.adopt_seen(sessions, effects);
                let theirs: HashSet<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
                let of_it = |key: &str| machine_of(key) == Some(id);
                self.let_go(|key| of_it(key) && !theirs.contains(key), true, effects);
                self.sessions.retain(|session| !of_it(&session.id));
                self.sessions.extend(sessions.iter().cloned());
                effects.changed(Change::Sessions);
                // what was being written is said again if it still is
                for gone in self.partials.retain(|key| !of_it(key)) {
                    effects.changed(Change::Writing(gone));
                }
                self.snapshots += 1;
                let machine = self.machines.entry(id.clone()).or_default();
                if machine.listed.id.is_empty() {
                    (machine.listed.id, machine.listed.name) = (id.clone(), id.clone());
                }
                machine.listed.state = "online".into();
                machine.home.greeted(id, hello);
                machine.scope = Some(hello.device.scope.clone());
                machine.heard = Some(self.snapshots);
                effects.changed(Change::Machines);
                // what was missed while it was away
                for (session, log) in self.logs.iter_mut().filter(|(session, _)| of_it(session)) {
                    log.wait(true);
                    ask(session, log.last_seq(), effects);
                }
            }
            Message::DeviceScope { scope } => {
                self.scope = Some(scope.clone());
                effects.changed(Change::Device);
            }
            Message::RootSuggestions { suggestions } => {
                self.root_suggestions = Some(suggestions.clone());
                effects.changed(Change::Folders);
            }
            Message::AppUpdate { update } => {
                self.app_update = Some(update.clone());
                effects.changed(Change::Claude);
            }
            _ => {
                if let Some(change) = self.here.said(message, None) {
                    effects.changed(change);
                } else {
                    self.folders(message, None, effects);
                }
            }
        }
    }

    /// A message a machine sent about its own computer: kept apart, under its id or its folders' places, and what is
    /// not kept there is dropped, never read as this computer's.
    fn heard_from(&mut self, id: &str, message: &Message, effects: &mut Effects) {
        let Some(machine) = self.machines.get_mut(id) else { return };
        if let Message::Preferences { preferences, roots, .. } = message {
            machine.home.preferences = Some(preferences.clone());
            machine.home.roots.clone_from(roots);
            effects.changed(Change::Machines);
        } else if machine.home.said(message, Some(id)).is_some() {
            effects.changed(Change::Machines);
        } else {
            self.folders(message, Some(id), effects);
        }
    }

    /// What was asked about a folder, of this computer or of a machine.
    fn folders(&mut self, message: &Message, machine: Option<&str>, effects: &mut Effects) {
        match message {
            Message::Conversations { cwd, query, conversations, everywhere, .. } => {
                self.conversations =
                    Some(Conversations { cwd: place_of(machine, cwd), query: query.clone().unwrap_or_default(), everywhere: *everywhere, list: conversations.clone() });
            }
            Message::FolderInfo { cwd, repo, .. } => {
                self.folder_repos.insert(place_of(machine, cwd), repo.clone());
            }
            Message::StartPoints { cwd, points, .. } => {
                self.start_points.insert(place_of(machine, cwd), points.clone());
            }
            Message::Branches { cwd, root, branches, failed, .. } => {
                let found = Branches { root: root.clone(), rows: branches.clone(), failed: failed.clone().unwrap_or_default() };
                self.branches.insert(place_of(machine, cwd), found);
            }
            _ => return,
        }
        effects.changed(Change::Folders);
    }

    /// The settings as just told. The words follow the language chosen, the system's when none is.
    fn set_preferences(&mut self, preferences: &Preferences, effects: &mut Effects) {
        let chosen = |preferences: Option<&Preferences>| preferences.and_then(|preferences| preferences.language.clone());
        let language = chosen(Some(preferences));
        // only on a change: the app starts in the system's
        if chosen(self.preferences()) != language {
            crate::words::follow(language.as_ref().map(|language| language.as_str()));
        }
        self.here.preferences = Some(Box::new(preferences.clone()));
        effects.changed(Change::Preferences);
    }

    /// The machines as just listed, each keeping what it already said of itself.
    fn listed(&mut self, machines: &[crate::protocol::Machine]) {
        let mut known = std::mem::take(&mut self.machines);
        for listed in machines {
            let mut machine = known.remove(&listed.id).unwrap_or_default();
            machine.listed = crate::protocol::Machine { sessions: vec![], ..listed.clone() };
            self.machines.insert(listed.id.clone(), machine);
        }
    }

    fn machines_listed(&mut self, machines: &[crate::protocol::Machine], linking: Option<&MachineLinking>, effects: &mut Effects) {
        let before: Vec<String> = self.machines.keys().cloned().collect();
        self.listed(machines);
        self.linking = linking.cloned();
        effects.changed(Change::Machines);
        let removed: Vec<String> = before.into_iter().filter(|id| !self.machines.contains_key(id)).collect();
        let shut: Vec<String> = self.machines.iter().filter(|(_, machine)| machine.shut()).map(|(id, _)| id.clone()).collect();
        let among = |ids: &[String], session: &str| machine_of(session).is_some_and(|machine| ids.iter().any(|id| id == machine));
        self.let_go(|session| among(&removed, session), true, effects);
        self.let_go(|session| among(&shut, session), false, effects);
    }

    /// The first message of a connection: everything is said again, each log is asked from where it stopped.
    fn hello(&mut self, message: &Message, effects: &mut Effects) {
        let Message::Hello {
            sessions,
            machines,
            mods,
            crew,
            preferences,
            roots,
            onboarded,
            roots_locked,
            claude_defaults,
            claude,
            commands,
            folder_commands,
            models,
            quota,
            worker_status,
            worker_details,
            needs_node,
            browser_available,
            app_update,
            editors,
            device,
            ..
        } = message
        else {
            return;
        };
        if std::mem::replace(&mut self.connection, Connection::Live) != Connection::Live {
            effects.changed(Change::Server);
        }
        // a machine has not spoken to this connection yet: nothing of its own is let go of before it says its sessions
        let machines = machines.as_deref().unwrap_or_default();
        self.listed(machines);
        for machine in self.machines.values_mut() {
            machine.heard = None;
        }
        // the sessions of each machine: as this computer's server last knew them, else as they are here
        let mut all = sessions.clone();
        for listed in machines {
            if self.machines.get(&listed.id).is_none_or(Machine::shut) {
                continue;
            }
            if listed.sessions.is_empty() {
                all.extend(self.sessions.iter().filter(|session| session.machine.as_ref() == Some(&listed.id)).cloned());
            } else {
                all.extend(listed.sessions.iter().cloned());
            }
        }
        self.sessions = all;
        let held: HashSet<String> = self.sessions.iter().map(|session| session.id.clone()).collect();
        let waited: HashSet<&str> = self.machines.keys().map(String::as_str).collect();
        let kept = |id: &str| held.contains(id) || machine_of(id).is_some_and(|machine| waited.contains(machine));
        for id in self.partials.retain(|_| false) {
            effects.changed(Change::Writing(id));
        }
        self.logs.retain(kept);
        self.asides.retain(|id, _| {
            if !kept(id) {
                effects.changed(Change::Aside(id.clone()));
            }
            kept(id)
        });
        if self.drafts.keep(kept) {
            effects.changed(Change::Drafts);
        }
        let all = std::mem::take(&mut self.sessions);
        self.adopt_seen(&all, effects);
        self.sessions = all;

        self.mods.clone_from(mods);
        self.crew.clone_from(crew);
        // a part that could not be read leaves what was known
        if let Some(preferences) = preferences {
            // the system's language becomes the setting until one is chosen: the server speaks it too (a device may not set it)
            let unset = preferences.language.is_none() && device.is_none();
            self.set_preferences(preferences, effects);
            if unset {
                effects.send.push(json!({ "t": "preferences", "preferences": { "language": crate::words::language() } }));
            }
        }
        self.here = Home {
            models: models.clone(),
            commands: commands.clone(),
            folder_commands: folder_commands.clone(),
            roots: roots.clone(),
            directories: std::mem::take(&mut self.here.directories),
            browser_available: *browser_available,
            worker_status: worker_status.clone().unwrap_or_default(),
            worker_details: worker_details.clone().unwrap_or_default(),
            needs_node: needs_node.clone().unwrap_or_default(),
            claude: Some(claude.clone()),
            quota: quota.clone(),
            preferences: self.here.preferences.take(),
        };
        self.onboarded = *onboarded;
        self.roots_locked = *roots_locked;
        self.claude_defaults.clone_from(claude_defaults);
        self.app_update.clone_from(app_update);
        self.editors = editors.clone().unwrap_or_default();
        self.scope = device.as_ref().map(|device| device.scope.clone());
        self.device.clone_from(device);
        for change in
            [Change::Sessions, Change::Mods, Change::Crew, Change::Commands, Change::Models, Change::Folders, Change::Claude, Change::Usage, Change::Device, Change::Machines]
        {
            effects.changed(change);
        }

        // a machine's log is asked once it speaks
        for (id, log) in self.logs.iter_mut() {
            let here = held.contains(id) && machine_of(id).is_none();
            log.wait(here);
            if here {
                ask(id, log.last_seq(), effects);
            }
        }
    }
}

#[cfg(test)]
mod tests;
