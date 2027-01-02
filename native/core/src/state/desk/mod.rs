//! What is open and shown: the windows side by side, what each shows, the pages and dialogs over them, the toasts,
//! and what is remembered of all this between two starts. The other half of `src/state/sessions.ts`.
//!
//! A screen reads it from `state.desk` (`shown`, `focused`, `ui`) and changes it through `state.act`, which gives a
//! [`Click`] with a function for each thing the user can do. What the window must do for it comes back in the changes:
//! `PopOut`, `Chime`, and `Keep(key)`, to write `state.remembered(key)` under that key. A screen with something of
//! its own to remember (a width, a fold) reads it with `desk.kept(key)` and writes it with `keep(key, value)`.

mod ask;
mod heard;
mod page_tabs;
mod pages;
mod tabs;
mod toasts;
mod windows;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Value, json};

use super::layout::out::{OutTarget, parse_out};
use super::layout::stack::Columns;
pub use super::layout::windows::GridSizes;
use super::layout::windows::{FreeLayout, sanitize_windows};
use super::store::drafts::Drafts;
use super::store::{self, Store};
use super::tabs::Tabs;
pub use super::teams::NoticeKind as ToastKind;
use super::workspace::{self, Notice};
use super::{Effects, State};
use super::{list, teams};
use crate::protocol::{Absence, FolderCode, InspectView, Inspection, LogLevel, NoteFile, NoteMatch, SearchHit, Secret, Session, SessionOptions, Ticket, Trust};
use crate::words::t;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// which sessions are shown, or which has the keyboard
    Shown,
    /// where the windows are: columns, floating ones, sizes, the one enlarged
    Grid,
    /// the sessions open as tabs: their groups, those closed lately, the sections folded
    Tabs,
    /// what the sessions' panels show: the tab, the browser's lane, the published page
    Views,
    /// the page shown: the view, pipelines, automations, the recap, the tools, the mods, a mod's page
    Pages,
    /// a dialog or a panel over the window: settings, palette, usage, board, launcher, trust, keys, branches, mods
    Dialogs,
    Search,
    /// the list of sessions is hidden, or shown again
    List,
    /// the mods' windows, those being made or installed, the one being connected
    Mods,
    /// what was typed for a session of a machine comes back in its field
    Returned(String),
    Pip,
    /// a window left the main one, or came back
    Out,
    /// open the window of this key, or bring it to the front
    PopOut(String),
    Project,
    Toasts,
    Absence,
    /// what a dialog asked the server for has arrived: notes, a view of Claude Code
    Answer,
    /// the session asked of a machine is there: the launcher may let go of what was typed
    Started,
    /// ring: a session finished or needs the user
    /// `blocked`: a permission or a question waits, which rings twice.
    Chime {
        blocked: bool,
    },
    ErrorChime,
    /// this session came up by itself after an answer: give it the keyboard and say its name
    WentOn(String),
    /// to be remembered: `state.remembered(key)`
    Keep(String),
}

/// The keys of what is remembered that the desk writes; `seen` and `drafts` are the store's.
const KEYS: [&str; 13] = ["layout", "tabs", "pageTabs", "windows", "listHidden", "awaited", "view", "project", "mods-open", "mod-page", "pip", "sound", "branchSnoozes"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    Dashboards,
    Swarm,
    #[default]
    Focus,
}

impl View {
    fn as_str(self) -> &'static str {
        match self {
            Self::Dashboards => "dashboards",
            Self::Swarm => "swarm",
            Self::Focus => "focus",
        }
    }
}

/// What slides over the Swarm page: the session that has the keyboard, or the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmPanel {
    Session,
    New,
}

/// What the files of the open session are searched for: their name, or a text in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSearch {
    Files,
    Text,
}

/// What a session's window shows: its conversation, what it changed, its browser, or a view of Claude Code.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum PanelView {
    #[default]
    Thread,
    Changes,
    Browser,
    Simulator,
    Computer,
    Files,
    Pages,
    Flow,
    Inspect(InspectView),
}

impl PanelView {
    /// Left on screen when another window takes the keyboard; the others go back to the conversation.
    fn kept(&self) -> bool {
        matches!(self, Self::Files | Self::Browser | Self::Simulator | Self::Computer | Self::Pages | Self::Changes)
    }
}

/// Whether a pipeline run's window shows what its agents say together, or one agent's conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TeamView {
    #[default]
    Salon,
    Agent,
}

/// The pages of what is added to Snowkite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonsPage {
    /// the MCP servers
    Tools,
    Mods,
}

/// The parts of the settings, in the order of its menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    General,
    Office,
    Sessions,
    Memory,
    Claude,
    Browser,
    Tags,
    Folders,
    Worktrees,
    Git,
    Accounts,
    Connections,
    /// the phones and the other computers
    Devices,
    Keys,
    Usage,
    Shortcuts,
    Logs,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 18] = [
        Self::General,
        Self::Office,
        Self::Sessions,
        Self::Memory,
        Self::Claude,
        Self::Browser,
        Self::Tags,
        Self::Folders,
        Self::Worktrees,
        Self::Git,
        Self::Accounts,
        Self::Connections,
        Self::Devices,
        Self::Keys,
        Self::Usage,
        Self::Shortcuts,
        Self::Logs,
        Self::About,
    ];
}

/// Where a banner of the user's own is made (`src/command/BannerStudio.tsx`).
#[derive(Debug, Clone, PartialEq)]
pub enum Studio {
    Ask,
    /// asked for, its folder is not made yet
    Sent,
    On(String),
}

/// What was last asked of a banner already made.
#[derive(Debug, Clone, PartialEq)]
pub struct BannerChange {
    pub id: String,
    pub text: String,
    pub at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKind {
    Window,
    Banner,
}

/// A tagging rule being written from a session.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleDraft {
    pub repo: Option<String>,
    pub branch: Option<String>,
    pub tags: Vec<String>,
}

/// What the launcher starts with: a command in its field, a folder whose conversations it lists, a folder or a
/// section it starts in; `machine`: the computer of the folder (none: this one).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewSessionDraft {
    pub command: Option<String>,
    pub resume_in: Option<String>,
    pub folder: Option<String>,
    pub section: Option<String>,
    pub machine: Option<String>,
    /// what the session is for
    pub ticket: Option<Ticket>,
}

/// The session asked of a machine and not there yet.
#[derive(Debug, Clone, PartialEq)]
pub struct MachineStart {
    pub machine: String,
    /// names the request: the machine tells it back
    pub reference: String,
    pub options: SessionOptions,
}

/// A folder that runs code of its own and was never trusted, waiting for the user's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct TrustRequest {
    pub cwd: String,
    pub code: FolderCode,
    pub options: SessionOptions,
    pub machine: Option<String>,
}

/// The floating picture: a session's own browser (lane 0), one of its testers', or its simulator (`SIMULATOR_LANE`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipTarget {
    pub session_id: String,
    pub lane: u64,
}

/// One more copy of an installed mod, asked for beside it: the mod, its entry in the catalogue, and those there were.
#[derive(Debug, Clone, PartialEq)]
struct Beside {
    id: String,
    entry: String,
    known: Vec<String>,
}

/// What lay under the recap: the view, the automations, the pipelines, the tools or the mods.
#[derive(Debug, Clone, Copy)]
struct UnderRecap {
    view: View,
    automata: bool,
    teams: bool,
    addons: Option<AddonsPage>,
}

/// The latest answer of the search over every session's thread.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchResults {
    pub id: u64,
    pub query: String,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    /// when it goes by itself; set by the first `tick`
    pub until: Option<f64>,
}

/// What the screens draw from. Only the desk writes it.
#[derive(Debug, Default)]
pub struct Ui {
    /// the windows docked in the grid, in columns: sessions, and `mod:<id>` for the mods docked there
    pub columns: Columns,
    /// the windows placed by hand, in fractions of the area
    pub free: FreeLayout,
    pub grid_sizes: Option<GridSizes>,
    /// one of several sessions shown alone for a while, the others kept in their place
    pub zoomed: Option<String>,
    pub view: View,
    swarm_panel: Option<SwarmPanel>,
    /// the folder whose sessions are kept in sight; empty for all
    pub project: String,
    /// no ding when a session finishes or needs the user
    pub muted: bool,
    views: BTreeMap<String, PanelView>,
    /// the browser a session's panel shows, when not its own
    pub lanes: BTreeMap<String, u64>,
    /// the page a session's Pages view shows, by its claude.ai address
    pub pages: BTreeMap<String, String>,
    /// the keys window: the session, and a name already typed
    pub secrets: Option<(String, String)>,
    team_views: BTreeMap<String, TeamView>,
    /// the mods whose window is open, the last one touched last (on top)
    pub open_mods: Vec<String>,
    pub mod_page: Option<String>,
    /// the page of the tools or of the mods
    pub addons: Option<AddonsPage>,
    pub mod_settings: Option<String>,
    /// the mod whose dialog connects it to its service
    pub mod_connecting: Option<String>,
    /// how many times a mod was connected here: the pages of the mods connected ask again each time
    pub mod_connections: u64,
    /// the mods described on their page whose folder is not made yet
    pub mods_asked: u64,
    /// the entries of the catalogue being installed
    pub mods_installing: Vec<String>,
    /// a mod just made where the user asked for it, to be placed there
    pub made_here: Option<String>,
    pub mods_in_making: Vec<String>,
    pub studio: Option<Studio>,
    pub banner_ready: Option<String>,
    pub banner_change: Option<BannerChange>,
    pub pip: Option<PipTarget>,
    /// the keys of the windows taken out: shown in their own window, not here
    pub out: Vec<String>,
    /// the session each of the windows taken out shows, by the one it was taken out for: another agent of its run
    alone: BTreeMap<String, String>,
    /// the list of sessions is hidden, where there is a button to show it again
    pub list_hidden: bool,
    /// the pages open as tabs beside those of the sessions
    pub page_tabs: Vec<String>,
    /// by session: what was typed for a machine and did not reach it, until its field takes it back
    pub returned: BTreeMap<String, Secret>,
    /// the search palette, with what its field starts with
    pub palette: Option<String>,
    /// the search in the files of the open session
    pub project_search: Option<ProjectSearch>,
    pub usage_open: bool,
    pub whats_new_open: bool,
    pub settings_open: bool,
    pub settings_section: SettingsSection,
    /// the row of the settings to bring into view and light up
    pub settings_row: Option<String>,
    pub rule_draft: Option<RuleDraft>,
    pub board_open: bool,
    /// the journal folder and its notes, as last listed
    pub notes: Option<(String, Vec<NoteFile>)>,
    pub note_matches: Option<(String, Vec<NoteMatch>)>,
    pub automata_open: bool,
    /// opened on a new trigger's page
    pub automata_fresh: bool,
    pub automaton_id: Option<String>,
    pub automaton_agent: Option<String>,
    pub recap_open: bool,
    pub teams_open: bool,
    pub team_id: Option<String>,
    /// the pipeline whose launch is asked, and when
    pub team_ask: Option<(String, f64)>,
    /// the search bar of the thread that has the keyboard, and what it starts with
    pub search_open: bool,
    pub search_seed: String,
    pub search_results: Option<SearchResults>,
    /// the launcher beside the open sessions
    pub launcher_open: bool,
    pub new_session: Option<NewSessionDraft>,
    pub new_session_section: Option<String>,
    /// the section of the list whose name is being written
    pub naming_section: Option<String>,
    /// a session was asked for: the next new one opens
    pub awaiting_new: bool,
    pub machine_start: Option<MachineStart>,
    pub trust: Option<TrustRequest>,
    /// the branches panel: the folder, and its machine
    pub branches_for: Option<(String, Option<String>)>,
    /// the branch cards put off, by session: the branch's state then
    pub branch_snoozes: BTreeMap<String, String>,
    pub inspections: BTreeMap<String, Vec<Inspection>>,
    /// when the user was away, as the server last said
    pub absence: Option<Absence>,
    pub toasts: Vec<Toast>,
}

impl Ui {
    /// What a session's window shows.
    pub fn panel(&self, session: &str) -> PanelView {
        self.views.get(session).cloned().unwrap_or_default()
    }

    pub fn team_view(&self, run: &str) -> TeamView {
        self.team_views.get(run).copied().unwrap_or_default()
    }

    /// The session shown by the window taken out for `session`.
    pub fn alone<'a>(&'a self, session: &'a str) -> &'a str {
        self.alone.get(session).map_or(session, String::as_str)
    }

    /// Whether a page lies over the sessions.
    pub fn sessions_covered(&self) -> bool {
        self.mod_page.is_some() || self.addons.is_some() || self.view != View::Focus || self.automata_open || self.teams_open || self.recap_open
    }

    /// What is open over the Swarm page, while it is the one shown.
    pub fn swarm_panel(&self) -> Option<SwarmPanel> {
        self.swarm_panel.filter(|_| self.view == View::Swarm && self.mod_page.is_none())
    }

    /// Whether no session can be written in: a page lies over them all, without one of them beside it.
    pub fn sessions_away(&self) -> bool {
        self.sessions_covered() && self.swarm_panel().is_none()
    }

    /// Whether Escape is the session's: not while Settings or a page lies over it.
    pub fn escape_reaches_sessions(&self) -> bool {
        !self.settings_open && !self.sessions_covered()
    }
}

#[derive(Debug, Default)]
pub struct Desk {
    ui: Ui,
    /// the docked sessions in the grid's order, then the floating ones from back to front
    open: Vec<String>,
    /// the open ones and those in a window of their own
    held: Vec<String>,
    focused: Option<String>,
    /// the layout of the last start, until the server says which sessions are there
    saved: Option<Value>,
    /// the windows were once left some way, even with none open: they come back so. A first start shows a session
    remembers: bool,
    /// the windows of sessions of a machine not heard of yet, each with its box when it floated
    awaited: BTreeMap<String, Option<super::layout::Rect>>,
    /// everything remembered, as last told: the desk's own values and those of the screens
    kept: BTreeMap<String, Value>,
    /// the width the grid is laid out in; none until the window said
    width: Option<f64>,
    /// the window is behind, or the user is not at it
    hidden: bool,
    away: bool,
    search_id: u64,
    toast_id: u64,
    answered_at: Option<f64>,
    last_create: Option<SessionOptions>,
    /// the machine the session asked for is on
    awaited_on: Option<String>,
    mod_here: bool,
    /// the entry of the catalogue being installed for the dashboard shown
    install_here: Option<String>,
    beside_of: Option<Beside>,
    tabs: Tabs,
    /// the sessions that were in a window since the start: their conversation may still be in memory
    followed: BTreeSet<String>,
    /// while a message is heard: the sessions of the tabs as they were before it, for those it drops
    leaving: Vec<Session>,
    /// the run of each session of a pipeline, still known once the session is gone
    runs: BTreeMap<String, String>,
    /// what each pipeline run is tagged, which places its tab
    run_tags: BTreeMap<String, Vec<String>>,
    /// the fields with a file waiting
    files: BTreeSet<String>,
    /// the pipeline or session answered, and when the next one waiting may take its place
    go_on: Option<(String, f64)>,
    /// the server has spoken once: what it says next is after a reconnection, not a launch
    greeted: bool,
    /// when the tabs left alone were last looked for, and for how many days
    quiet_looked: Option<(f64, u64)>,
    /// the time the tabs are dated with, in place of the computer's: for tests
    clock: Option<f64>,
    pip_dismissed: Vec<String>,
    under_recap: Option<UnderRecap>,
    /// the toasts raised and not yet in the logs: the next tick says when
    unlogged: Vec<(ToastKind, String)>,
}

impl Desk {
    /// The user closed the browser of this session that floated.
    pub fn pip_dismissed(&self, session: &str) -> bool {
        self.pip_dismissed.iter().any(|dismissed| dismissed == session)
    }

    /// The sessions on screen, in the order they are drawn.
    pub fn shown(&self) -> &[String] {
        &self.open
    }

    /// The sessions some window draws: their logs are held. A window of its own counts, whatever the main one shows.
    pub fn held(&self) -> &[String] {
        &self.held
    }

    /// The session that has the keyboard.
    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The sessions open as tabs.
    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    /// What is remembered under `key`.
    pub fn kept(&self, key: &str) -> Option<&Value> {
        self.kept.get(key)
    }

    fn hold(&mut self) {
        let out = self.ui.out.iter().filter_map(|key| match parse_out(key) {
            Some(OutTarget::Session { session_id }) => Some(self.ui.alone(&session_id).to_owned()),
            _ => None,
        });
        self.held = self.open.iter().cloned().chain(out.filter(|id| !self.open.contains(id))).collect();
    }

    fn remembered(&self, key: &str) -> Value {
        match key {
            "layout" => match &self.saved {
                Some(saved) => saved.clone(),
                None if self.ui.columns.is_empty() && self.focused.is_none() => Value::Null,
                None => json!({ "columns": self.ui.columns, "selectedId": self.focused }),
            },
            "windows" => json!({ "version": 3, "free": self.ui.free, "sizes": self.ui.grid_sizes }),
            "tabs" => json!(self.tabs),
            "listHidden" => json!(self.ui.list_hidden),
            "pageTabs" => json!(self.ui.page_tabs),
            "awaited" => json!(self.awaited),
            "view" => json!(self.ui.view.as_str()),
            "project" => json!(self.ui.project),
            "mods-open" => json!(self.ui.open_mods),
            "mod-page" => json!(self.ui.mod_page),
            "pip" => json!(self.ui.pip),
            "sound" => json!(!self.ui.muted),
            "branchSnoozes" => json!(self.ui.branch_snoozes),
            _ => Value::Null,
        }
    }

    fn restore(&mut self, kept: BTreeMap<String, Value>) {
        self.kept = kept;
        let read = |key: &str| self.kept.get(key).cloned();
        fn as_read<T: serde::de::DeserializeOwned + Default>(value: Option<Value>) -> T {
            value.and_then(|value| serde_json::from_value(value).ok()).unwrap_or_default()
        }
        let layout = read("layout");
        self.remembers = layout.is_some();
        self.saved = layout.filter(Value::is_object);
        let (columns, _) = saved_layout(self.saved.as_ref());
        let docked: Vec<&str> = columns.iter().flatten().map(String::as_str).collect();
        if let Some(windows) = read("windows") {
            let windows = sanitize_windows(&windows, &docked);
            (self.ui.free, self.ui.grid_sizes) = (windows.free, windows.sizes);
        }
        self.tabs = read("tabs").map(|tabs| Tabs::parse(&tabs)).unwrap_or_default();
        self.ui.list_hidden = as_read(read("listHidden"));
        self.ui.page_tabs = as_read(read("pageTabs"));
        self.awaited = as_read(read("awaited"));
        self.ui.view = match read("view").as_ref().and_then(Value::as_str) {
            Some("dashboards") => View::Dashboards,
            Some("swarm") => View::Swarm,
            _ => View::Focus,
        };
        self.ui.project = as_read(read("project"));
        self.ui.open_mods = as_read(read("mods-open"));
        self.ui.mod_page = as_read(read("mod-page"));
        self.ui.pip = as_read(read("pip"));
        self.ui.muted = read("sound") == Some(Value::Bool(false));
        self.ui.branch_snoozes = as_read(read("branchSnoozes"));
    }
}

/// The columns and the focused session of a layout as it was remembered, without what is broken in it.
fn saved_layout(saved: Option<&Value>) -> (Columns, Option<String>) {
    let columns = saved.and_then(|saved| saved.get("columns")).and_then(Value::as_array);
    let ids = |column: &Value| column.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    let focused = saved.and_then(|saved| saved.get("selectedId")).and_then(Value::as_str);
    (columns.into_iter().flatten().map(ids).collect(), focused.map(str::to_owned))
}

/// One thing the user does: the desk, what the server said, and what comes of it.
pub struct Click<'a> {
    pub(super) desk: &'a mut Desk,
    pub(super) store: &'a mut Store,
    pub(super) effects: &'a mut Effects,
}

impl Click<'_> {
    fn changed(&mut self, change: Change) {
        self.effects.changed(change);
    }

    /// Remembers what a screen keeps of its own. The keys the desk and the store write are theirs.
    pub fn keep(&mut self, key: &str, value: Value) {
        if KEYS.contains(&key) || key == "seen" || key == "drafts" || self.desk.kept.get(key) == Some(&value) {
            return;
        }
        self.desk.kept.insert(key.to_owned(), value);
        self.changed(Change::Keep(key.to_owned()));
    }
}

impl State {
    /// What the user does. The screens call it with one of the functions of [`Click`].
    pub fn act<R>(&mut self, click: impl FnOnce(&mut Click) -> R) -> (R, Effects) {
        let mut effects = Effects::default();
        let answer = click(&mut Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects });
        self.follow(&mut effects);
        self.settle(&mut effects);
        (answer, effects)
    }

    /// Shows a session: brought forward if it is open, else beside the open ones while there is room, else in the
    /// place of the one that has the keyboard.
    pub fn show(&mut self, id: &str) -> Effects {
        self.act(|desk| {
            desk.show(id);
            desk.follow_in_swarm(id);
        })
        .1
    }

    /// The same: a session is shown beside the others whenever there is room.
    pub fn show_beside(&mut self, id: &str) -> Effects {
        self.show(id)
    }

    pub fn close(&mut self, id: &str) -> Effects {
        self.act(|desk| desk.close(id)).1
    }

    /// The time, in milliseconds, for what goes by itself.
    pub fn tick(&mut self, now: f64) -> Effects {
        let mut effects = Effects::default();
        Click { desk: &mut self.desk, store: &mut self.store, effects: &mut effects }.expire(now);
        self.quiet_tabs_due(now, &mut effects);
        for (kind, text) in std::mem::take(&mut self.desk.unlogged) {
            let level = if kind == ToastKind::Error { LogLevel::Error } else { LogLevel::Info };
            self.accounts.keep_toast(level, &text, now, &mut effects);
        }
        self.settle(&mut effects);
        effects
    }

    /// What the user does in another piece of state: its functions are called here, on the whole state, so that what
    /// they change is told, said and remembered.
    pub fn edit<R>(&mut self, act: impl FnOnce(&mut Self, &mut Effects) -> R) -> (R, Effects) {
        let mut effects = Effects::default();
        let answer = act(self, &mut effects);
        self.follow(&mut effects);
        self.settle(&mut effects);
        (answer, effects)
    }

    /// Launches a pipeline: its page closes, and its lead's window opens once the run is there.
    pub fn launch_team(&mut self, team: &str, task: &str, account: Option<&str>) -> (bool, Effects) {
        self.edit(|state, effects| {
            let sent = state.teams.launch_team(&state.store, team, task, account, effects);
            if sent {
                Click { desk: &mut state.desk, store: &mut state.store, effects }.open_teams(false, None);
            }
            sent
        })
    }

    /// Asks an agent to write or change a pipeline, or to make an automation. What was asked is kept: a folder not trusted yet asks, then it goes again.
    pub fn describe_team(&mut self, team: &str, request: &str, mut options: SessionOptions) -> (bool, Effects) {
        options.extras.background = Some(super::teams::background_of(team));
        self.edit(|state, effects| {
            let asked = state.teams.describe_team(&state.store, team, request, options.clone(), effects);
            if asked {
                state.desk.last_create = Some(options);
            }
            asked
        })
    }

    /// The answer to the folder that asked for trust (none: give up).
    pub fn answer_trust(&mut self, choice: Option<Trust>) -> Effects {
        let here = self.desk.ui.trust.as_ref().is_some_and(|request| request.machine.is_none());
        self.edit(|state, effects| {
            let refused = here && choice.is_none();
            Click { desk: &mut state.desk, store: &mut state.store, effects: &mut *effects }.answer_trust(choice);
            // a pipeline being written for that folder will not start
            if refused {
                state.teams.give_up_writing(effects);
            }
        })
        .1
    }

    /// Whether the window is in front, and whether the user is at the computer.
    pub fn presence(&mut self, visible: bool, here: bool) -> Effects {
        self.act(|desk| desk.presence(visible, here)).1
    }

    /// What was remembered at the last start, given back before the server speaks: each value under its key.
    pub fn restore(&mut self, kept: BTreeMap<String, Value>) {
        let read = |key: &str| kept.get(key).cloned();
        let seen = read("seen").and_then(|seen| serde_json::from_value(seen).ok()).unwrap_or_default();
        let drafts: Drafts = read("drafts").and_then(|drafts| serde_json::from_value(drafts).ok()).unwrap_or_default();
        self.store.restore(seen, drafts);
        if let Some(height) = read("terminalHeight").as_ref().and_then(Value::as_f64) {
            self.workspace.tabs.set_height(height, &mut Effects::default());
        }
        self.list.restore(read("pendingLater").and_then(|later| serde_json::from_value(later).ok()).unwrap_or_default());
        self.desk.restore(kept);
    }

    /// What to keep under `key` (a `Keep` change asks for it).
    pub fn remembered(&self, key: &str) -> Value {
        match key {
            "seen" => json!(self.store.seen()),
            "drafts" => json!(self.store.drafts()),
            _ if KEYS.contains(&key) => self.desk.remembered(key),
            _ => self.desk.kept.get(key).cloned().unwrap_or_default(),
        }
    }

    /// What the other pieces ask to be said, on screen.
    fn say_notices(&mut self, effects: &mut Effects) {
        let words = &t().common.notices;
        let said = effects.changes.iter().filter_map(|change| match change {
            super::Change::Workspace(workspace::Change::Notice(notice)) => Some((
                ToastKind::Error,
                match notice {
                    Notice::NotConnected => words.not_connected.to_owned(),
                    Notice::NotFromPhone => words.not_from_phone.to_owned(),
                    Notice::MachineOffline(name) => (words.machine_offline)(name),
                    Notice::NotOnMachine(name) => (words.not_on_machine)(name),
                    Notice::MachineDropped(name) => (t().focus.machine_dropped)(name),
                    Notice::Server(said) => said.clone(),
                },
            )),
            super::Change::Teams(teams::Change::Notice(kind, text)) => Some((*kind, text.clone())),
            _ => None,
        });
        let said: Vec<(ToastKind, String)> = said.collect();
        for (kind, text) in said {
            Click { desk: &mut self.desk, store: &mut self.store, effects: &mut *effects }.toast(kind, &text);
        }
    }

    /// Says what could not be done and what is to be remembered anew, and tells each change once.
    pub(super) fn settle(&mut self, effects: &mut Effects) {
        self.say_notices(effects);
        // the terminal's height is kept beside the desk's own values
        let chosen = self.workspace.tabs.height() != workspace::tabs::Tabs::default().height() || self.desk.kept("terminalHeight").is_some();
        if chosen && effects.changes.contains(&workspace::Change::Terminals.into()) {
            let height = json!(self.workspace.tabs.height());
            Click { desk: &mut self.desk, store: &mut self.store, effects: &mut *effects }.keep("terminalHeight", height);
        }
        if effects.changes.contains(&list::Change::PutOff.into()) {
            let later = json!(self.list.later());
            Click { desk: &mut self.desk, store: &mut self.store, effects: &mut *effects }.keep("pendingLater", later);
        }
        if let Some(tabs) = page_tabs::with_page(&self.desk.ui.page_tabs, self.desk.ui.page_shown().as_deref()) {
            self.desk.ui.page_tabs = tabs;
        }
        let mut told = HashSet::new();
        effects.changes.retain(|change| told.insert(change.clone()));
        for (change, key) in [(store::Change::Seen, "seen"), (store::Change::Drafts, "drafts")] {
            if told.contains(&change.into()) {
                effects.changed(Change::Keep(key.to_owned()));
            }
        }
        for key in KEYS {
            let value = self.desk.remembered(key);
            let before = self.desk.kept.get(key).cloned().unwrap_or_else(|| Desk::default().remembered(key));
            if value != before {
                self.desk.kept.insert(key.to_owned(), value);
                effects.changed(Change::Keep(key.to_owned()));
            }
        }
    }
}
