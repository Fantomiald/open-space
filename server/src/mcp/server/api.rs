//! What the tools reach of Snowkite, and the values only they exchange. The server is
//! given one by the part that plugs it in; a test gives it `fake::FakeApi`.

use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use shared::types::{
    AccountInfo, AccountsBrowser, Agent, AgentRole, AppLog, CatalogMod, Dashboard, Effort, FollowMode, LaunchChoice, LibraryAgent, ListSections, MachineKnown, ModAnswer, ModInfo,
    ModSettings, PermissionDecision, Preferences, PullRequestLink, ResultCheck, RunTune, SessionInfo, SessionOptions, SessionSender, SimulatorApp, SimulatorDevice, SimulatorFold,
    SimulatorSettings, SimulatorSettingsAction, SimulatorState, SpawnedPolicy, Team, TeamError, TeamRun, Trigger, TriggerAuthor, TriggerError, TriggerRun, TuneChange, WorkerCli,
    WorkerInfo,
};

use super::Caller;
use crate::base::json::{Json, Value};
use crate::claude::stream::result_card::{ResultRefusal, ResultRequest};
use crate::sessions::manager::RewindPreview;
use crate::sessions::session::Hold;
use crate::sessions::store::shared_memory::SharedNotes;
use crate::simulators::Error as SimulatorError;
use crate::simulators::manager::Picture;

/// What an `async` method answers: `Err` holds the words of what went wrong, which the agent reads.
pub type ApiFuture<'a, T> = LocalBoxFuture<'a, Result<T, String>>;

/// The Claude accounts the sessions can run on, the main one first, and the default one's id.
#[derive(Debug, Clone, Default)]
pub struct Accounts {
    pub list: Vec<AccountInfo>,
    pub default_id: String,
}

/// How many sessions may be alive at once, how many of them runs and pipeline agents may take, how many are, and who sets
/// the number.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Places {
    pub max: u32,
    pub for_runs: u32,
    pub live: u32,
    /// "settings" or "OFFICE_MAX_LIVE"
    pub set_by: &'static str,
}

/// A session to start, like the page does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StartOptions {
    pub cwd: String,
    pub prompt: String,
    pub name: Option<String>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub isolate: bool,
    pub resume_id: Option<String>,
    pub permission_mode: Option<String>,
    pub role: Option<String>,
    /// Remote Control on
    pub remote: bool,
    pub account: Option<String>,
    /// the session that asks
    pub spawned_by: Option<String>,
    /// what becomes of the new session once done
    pub afterwards: Option<SpawnedPolicy>,
    pub provider: Option<WorkerCli>,
    pub from_run: bool,
}

pub use crate::agents::tasks::registry::{DelegateRequest, Delegated};
pub use crate::automation::teams::{Lot, TeamGone, TeamSaid};
pub use crate::automation::watch::session_agent::SessionAgent;

/// A bot of the user, as a tool names it.
#[derive(Debug, Clone, PartialEq)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
}

/// The pull request a session names: its address, or its number in the origin repository of its folder.
#[derive(Debug, Clone, PartialEq)]
pub enum PullRequestAsked {
    Url(String),
    Number(u64),
}

#[derive(Debug, Clone)]
pub struct CreatedMod {
    pub r#mod: ModInfo,
    /// the session that writes it, when one was started
    pub session_id: Option<String>,
}

/// Whether a session is on that browser already, or goes on with it once its turn ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrowserSwitch {
    Switching,
    Same,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SendBackRefusal {
    Unknown,
    Ended,
    Own,
    NotDone,
    TooMany,
    ByVerdict,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VerdictRefusal {
    NotInTeam,
    Ended,
    Lead,
    Done,
    /// a KO that names none of the recruits it judges, whose names these are
    Unnamed(Vec<String>),
}

/// Names that no pipeline knows, and those it does.
#[derive(Debug, Clone)]
pub struct LostTags {
    pub tags: Vec<String>,
    pub names: Vec<String>,
}

/// What use_mac_apps came to, the user's yes given.
#[derive(Debug, Clone, PartialEq)]
pub enum MacApps {
    /// the yes was not given at the Mac: nothing is turned on
    Unconfirmed,
    /// the session has them
    Same,
    /// turned on, with the permissions of macOS still missing
    Missing(Vec<String>),
}

/// Why show_result shows nothing; `Missing`: the files the session may not send, or that are not there.
#[derive(Debug, Clone, PartialEq)]
pub enum CardRefused {
    Refused(ResultRefusal),
    Missing(Vec<String>),
}

/// A simulator's own call, which goes on when the agent's answer does not wait for it.
pub type Device<T> = LocalBoxFuture<'static, Result<T, SimulatorError>>;

/// The phones of the sessions, iOS and Android, and the app of a session's folder run on them (crate::simulators), as the
/// sessions' agent drives them.
pub trait SimulatorApi {
    fn states(&self) -> Vec<(String, SimulatorState)>;
    fn devices(&self) -> Device<Vec<SimulatorDevice>>;
    fn start(&self, id: &str, udid: &str) -> Device<()>;
    /// None: the session has no place left
    fn start_beside(&self, id: &str, udid: &str) -> Device<Option<String>>;
    fn stop(&self, id: &str) -> Device<()>;
    fn touch(&self, id: &str, x: f64, y: f64, held: Duration) -> Device<()>;
    fn swipe(&self, id: &str, from: (f64, f64), to: (f64, f64), over: Duration) -> Device<()>;
    fn write(&self, id: &str, text: &str) -> Device<()>;
    fn home(&self, id: &str) -> Device<()>;
    fn back(&self, id: &str) -> Device<()>;
    fn rotate(&self, id: &str) -> Device<()>;
    fn fold(&self, id: &str, to: SimulatorFold) -> Device<()>;
    fn look(&self, id: &str) -> Device<Picture>;
    /// the size of the picture the agent is given
    fn agent_size(&self, id: &str) -> Result<(u32, u32), SimulatorError>;
    fn list_elements(&self, id: &str) -> Device<String>;
    fn touch_element(&self, id: &str, element: &str, long: bool) -> Device<String>;
    /// waits until the screen is still, and says what changed
    fn settle(&self, id: &str) -> Device<String>;

    /// the app as it runs, else the apps of the folder; None for a session that may not run the code of its folder
    fn app_state(&self, session_id: &str) -> Option<SimulatorApp>;
    fn app_look(&self, session_id: &str) -> Option<SimulatorApp>;
    fn app_choose(&self, session_id: &str, app: &str) -> LocalBoxFuture<'static, Result<(), String>>;
    fn app_launch(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>>;
    fn app_reload(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>>;
    /// ends once no launch is under way
    fn app_ended(&self, session_id: &str) -> LocalBoxFuture<'static, ()>;
    fn app_stop(&self, session_id: &str);
    fn app_logs(&self, session_id: &str) -> Vec<AppLog>;

    fn settings_act(&self, id: &str, action: SimulatorSettingsAction) -> LocalBoxFuture<'static, Result<(), String>>;
    fn settings_read(&self, id: &str) -> LocalBoxFuture<'static, Result<SimulatorSettings, String>>;
}

/// What the tools reach of Snowkite (index.ts). A method that answers a `Result` fails where today's throws, such as for a
/// session that is unknown.
pub trait OpenSpaceApi {
    fn triggers(&self) -> Vec<Trigger>;
    fn last_runs(&self) -> Vec<TriggerRun>;
    /// `by`: who changes it; the version it replaces goes in its history, and the user is told
    fn save_trigger<'a>(&'a self, id: Option<&'a str>, raw: Json, by: TriggerAuthor) -> ApiFuture<'a, Result<Trigger, TriggerError>>;
    fn run_trigger<'a>(&'a self, id: &'a str, tune: RunTune) -> ApiFuture<'a, TriggerRun>;
    /// removes the trigger and its keys, kept among the deleted ones (restorable) and told to the user; false when there is
    /// no such trigger
    fn delete_trigger<'a>(&'a self, id: &'a str, by: TriggerAuthor) -> ApiFuture<'a, bool>;
    /// whether a trigger's runs are given keys (only their names are known here)
    fn trigger_has_keys(&self, id: &str) -> bool;
    /// starts a session like the page (crew name, trust rules)
    fn start_session(&self, options: StartOptions) -> ApiFuture<'_, SessionInfo>;
    fn accounts(&self) -> Accounts;
    /// the agents a session may run on besides Claude, each with why it cannot start one now
    fn session_agents(&self) -> Vec<SessionAgent>;
    /// the agent something new works on when nobody says, "claude" or another
    fn usual_agent(&self) -> String;
    fn claude_found(&self) -> bool;
    /// the models Claude Code lists, empty until it did
    fn claude_models(&self) -> Vec<String>;
    /// the session goes on on another account (its next message starts on it); false when it cannot
    fn set_account(&self, session_id: &str, account: &str) -> Result<bool, String>;
    /// what that switch waits for before a message starts on the new account
    fn account_waits(&self, session_id: &str) -> Option<Hold>;
    fn agents(&self) -> Vec<LibraryAgent>;
    /// `fields.id` is empty: the library gives one; None when it is full
    fn create_agent(&self, fields: Agent) -> ApiFuture<'_, Option<LibraryAgent>>;
    fn roles<'a>(&'a self, cwd: &'a str) -> ApiFuture<'a, Vec<AgentRole>>;
    fn settings(&self) -> Preferences;
    fn places(&self) -> Places;
    /// whether a run may start one more session now (it may let an idle one go to make it room)
    fn place_for_run(&self) -> bool;
    fn change_settings(&self, changes: Json) -> ApiFuture<'_, ()>;
    /// The settings of the look, the user's own styles and pictures among them.
    fn change_look(&self, changes: Json) -> ApiFuture<'_, ()>;
    /// Copies a picture of this computer among those shown behind Snowkite: its id, or None when it is not one.
    fn keep_wallpaper<'a>(&'a self, file: &'a str) -> ApiFuture<'a, Option<String>>;
    /// the folder of the calling session, for what is created without one
    fn caller_folder(&self, caller: &Caller) -> Option<String>;
    fn sessions(&self) -> Vec<SessionInfo>;
    /// the name SendMessage reaches the session by, when it is not its `name`
    fn address(&self, session_id: &str) -> Option<String>;
    /// what the session said last, "" when nothing yet
    fn last_words(&self, session_id: &str) -> String;
    fn send(&self, session_id: &str, text: &str, caller: &Caller) -> Result<(), String>;
    fn send_from(&self, session_id: &str, sender: SessionSender, text: &str) -> Result<(), String>;
    /// a bot's words as its relay passes them on
    fn relay(&self, _bot_id: &str, words: &str) -> String {
        words.to_owned()
    }
    fn answer(&self, session_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), String>;
    /// `answers`: question text to the label of the option chosen, strings only
    fn reply(&self, session_id: &str, request_id: &str, answers: Json) -> Result<(), String>;
    fn interrupt(&self, session_id: &str) -> Result<(), String>;
    /// puts the session to rest (like Rest in Snowkite): its process and browser go, it no longer counts among the live ones
    fn rest<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, ()>;
    fn remote(&self, session_id: &str, enabled: bool) -> Result<(), String>;
    fn rename(&self, session_id: &str, name: &str) -> Result<(), String>;
    fn set_tags(&self, session_id: &str, tags: &[String]) -> Result<(), String>;
    fn dismiss_suggested_tag(&self, session_id: &str) -> Result<(), String>;
    /// renames a tag everywhere: the sessions, the pipeline runs, Your tags and the sections filed by tag
    fn rename_tag<'a>(&'a self, from: &'a str, to: &'a str) -> ApiFuture<'a, ()>;
    /// changes the model, effort or permission mode of a session, at once if its process runs
    fn tune<'a>(&'a self, session_id: &'a str, change: TuneChange) -> ApiFuture<'a, ()>;
    /// a copy of the session's conversation, as Duplicate in Snowkite
    fn duplicate<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, SessionInfo>;
    /// replaces what the session leaves pending with these lines, untrusted (shared pending tidies them); returns those
    /// the user removed before, left out
    fn set_pending(&self, session_id: &str, items: &[Value]) -> Result<Vec<String>, String>;
    /// closes the session once its turn ends (`quiet`: nothing in it for the user, the bots are not told it finished)
    fn finish(&self, session_id: &str, quiet: bool);
    /// switch_browser, the user's yes given: the session goes on with that browser once its turn ends
    fn switch_browser(&self, session_id: &str, browser: AccountsBrowser) -> Result<BrowserSwitch, String>;
    /// keep_signed_in, the user's yes given: adds the site to the shared browser's kept ones (Preferences.kept_sites)
    fn keep_site<'a>(&'a self, site: &'a str) -> ApiFuture<'a, ()>;
    /// the user's bots, to name in a trigger's `messengers`
    fn bots(&self) -> Vec<Bot>;
    fn mods(&self) -> Vec<ModInfo>;
    /// a new mod's folder, and the session that writes it as the Mods panel makes them unless `by_session` is false (the
    /// caller writes it)
    fn create_mod<'a>(&'a self, request: &'a str, by_session: bool, by_run: Option<&'a str>) -> ApiFuture<'a, CreatedMod>;
    /// the rules for writing a mod (the mods folder's CLAUDE.md)
    fn mod_guide(&self) -> String;
    /// the change asked of a mod, to its open session or a new one in its folder (that session's id); None when there is no
    /// such mod
    fn edit_mod<'a>(&'a self, id: &'a str, request: &'a str, by_run: Option<&'a str>) -> ApiFuture<'a, Option<String>>;
    /// keeps these dashboards of mods (Preferences.dashboards), every page shown them at once
    fn save_dashboards(&self, dashboards: Vec<Dashboard>) -> ApiFuture<'_, ()>;
    fn save_list_sections(&self, sections: ListSections) -> ApiFuture<'_, ()>;
    /// The sections of the Pipelines and Automations pages.
    fn save_automation_sections(&self, sections: ListSections) -> ApiFuture<'_, ()>;
    /// the mod's name, icon and pace as the settings of its window change them; `env` as given (a name with "" keeps its
    /// value)
    fn configure_mod<'a>(&'a self, id: &'a str, settings: ModSettings) -> ApiFuture<'a, ()>;
    /// puts the mod's folder in the Trash; false when there is no such mod
    fn delete_mod<'a>(&'a self, id: &'a str) -> ApiFuture<'a, bool>;
    /// sends a file of an allowed folder to a bot's chat
    fn send_file<'a>(&'a self, bot_id: &'a str, file: &'a str, caption: &'a str) -> ApiFuture<'a, ()>;
    /// the model a bot's agent answers with from its next message on, its conversation kept
    fn set_bot_model(&self, bot_id: &str, model: &str);
    /// `session_id`: the session that writes, whose name leads the text and whose reply comes back to it; None from the
    /// external program: plain text, no session to answer
    fn notify<'a>(&'a self, bot_id: &'a str, session_id: Option<&'a str>, text: &'a str) -> ApiFuture<'a, ()>;
    fn follow(&self, bot_id: &str, session_id: &str, mode: FollowMode);
    /// reads a pull request from its forge and links it to the session, or updates it
    fn link_pull_request<'a>(&'a self, session_id: &'a str, asked: PullRequestAsked, watch: bool) -> ApiFuture<'a, PullRequestLink>;
    /// watches a pull request linked to the session, or stops; None when it is not linked
    fn watch_pull_request(&self, session_id: &str, url: &str, watched: bool) -> Option<PullRequestLink>;

    // the external agents a session delegates to
    fn workers_available(&self) -> Vec<WorkerCli>;
    /// the available agents that draw, first one first
    fn image_workers(&self) -> Vec<WorkerCli>;
    fn delegate(&self, session_id: &str, request: DelegateRequest) -> Result<Delegated, String>;
    fn list_workers(&self, session_id: &str) -> Vec<WorkerInfo>;
    /// false when the session has no such worker
    fn stop_worker(&self, session_id: &str, id: &str) -> bool;

    // going back in a conversation, as the actions on a message do
    /// what the user asked in the conversation as it stands: the `seq` a fork or a rewind names it by, when, the text
    fn messages<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, Vec<(f64, f64, String)>>;
    fn fork<'a>(&'a self, session_id: &'a str, before: Option<f64>) -> ApiFuture<'a, SessionInfo>;
    fn preview_rewind<'a>(&'a self, session_id: &'a str, before: f64) -> ApiFuture<'a, RewindPreview>;
    fn rewind<'a>(&'a self, session_id: &'a str, before: f64, files: bool) -> ApiFuture<'a, ()>;
    fn undo_rewind<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, ()>;
    fn retry<'a>(&'a self, session_id: &'a str, model: Option<&'a str>) -> ApiFuture<'a, ()>;
    fn mark_unread(&self, session_id: &str);

    /// the other computers this one drives, each with its sessions
    fn machines(&self) -> Vec<MachineKnown>;
    fn start_on_machine<'a>(&'a self, machine: &'a str, options: SessionOptions) -> ApiFuture<'a, SessionInfo>;

    /// the notes the agents of the project share, for a session on another agent than Claude, which has its own tools
    fn shared_notes(&self, session_id: &str) -> Option<SharedNotes>;

    /// whether the session may be given the Mac's apps
    fn mac_apps_offered(&self, session_id: &str) -> bool;
    /// use_mac_apps, the user's yes given
    fn turn_on_mac_apps<'a>(&'a self, session_id: &'a str) -> ApiFuture<'a, MacApps>;
    /// connect_tool, the user's yes given: true when it is connected already, else its sign-in is opened and the session
    /// goes on by itself once it is over
    fn connect_tool(&self, session_id: &str, tool: &str) -> Result<bool, String>;

    /// shows a result card in the session's thread: its checks as the session's commands really ended
    fn show_result<'a>(&'a self, session_id: &'a str, request: ResultRequest) -> ApiFuture<'a, Result<Vec<ResultCheck>, CardRefused>>;
    /// what a session thinks of a pull request's points; how many were kept
    fn report_points(&self, session_id: &str, url: &str, points: &Value) -> Result<usize, String>;
    /// what its review points at, of a pull request or with "" of its own changes; how many were kept
    fn report_review<'a>(&'a self, session_id: &'a str, url: &'a str, points: &'a Value) -> ApiFuture<'a, usize>;

    fn catalog(&self) -> Vec<CatalogMod>;
    /// None: no such mod in the catalogue
    fn install_mod(&self, entry: &str, another: bool) -> Result<Option<ModInfo>, String>;
    /// asks a mod's service for one of its operations, as its page does; `acts`: the mod's windows then refresh
    fn call_mod<'a>(&'a self, r#mod: &'a ModInfo, operation: &'a str, args: Json, acts: bool) -> ApiFuture<'a, ModAnswer>;
    /// the names a mod's page saved something under, and what is there
    fn saved_names(&self, id: &str) -> Vec<String>;
    fn saved_in_mod(&self, id: &str, name: &str) -> Value;
    /// false when the mod keeps too many names already
    fn save_in_mod(&self, id: &str, name: &str, value: Value) -> bool;

    /// whether the session is offered the simulator tools: its folder holds an app for a phone, or it has a device
    fn simulator_offered(&self, session_id: &str) -> bool;
    fn simulator(&self) -> Rc<dyn SimulatorApi>;

    // pipelines
    fn teams(&self) -> Vec<Team>;
    fn team_runs(&self) -> Vec<TeamRun>;
    fn save_team<'a>(&'a self, id: Option<&'a str>, raw: Json) -> ApiFuture<'a, Result<Team, TeamError>>;
    /// `auto`: an automation's run launches it, it closes by itself once done
    fn launch_team<'a>(&'a self, id: &'a str, task: &'a str, account: Option<&'a str>, choices: Vec<LaunchChoice>, by_run: Option<&'a str>) -> ApiFuture<'a, TeamRun>;
    /// the team run a session belongs to, and who it is in it (the lead, or a member id)
    fn team_of(&self, session_id: &str) -> Option<(TeamRun, String)>;
    fn team_status(&self, run_id: &str) -> Value;
    fn start_teammate<'a>(&'a self, run_id: &'a str, member_id: &'a str) -> ApiFuture<'a, bool>;
    fn team_lost_tags(&self, _run_id: &str, _text: &str) -> Option<LostTags> {
        None
    }
    fn team_say<'a>(&'a self, session_id: &'a str, text: &'a str, news: bool) -> ApiFuture<'a, Result<TeamSaid, TeamGone>>;
    /// sends a done member back to work with a note, from a session of its run
    fn team_send_back<'a>(&'a self, run_id: &'a str, member_id: &'a str, note: &'a str, from: &'a str) -> ApiFuture<'a, Result<(), SendBackRefusal>>;
    fn tag_team_run<'a>(&'a self, run_id: &'a str, tags: Vec<String>) -> ApiFuture<'a, ()>;
    /// ends a pipeline run and puts its sessions to rest
    fn stop_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, ()>;
    fn halt_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, bool>;
    fn continue_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, bool>;
    fn reopen_team_run<'a>(&'a self, run_id: &'a str) -> ApiFuture<'a, ()>;
    fn rename_team_run<'a>(&'a self, run_id: &'a str, name: &'a str) -> ApiFuture<'a, ()>;
    /// adds agents to the run of an agent allowed to: their names
    fn team_recruit<'a>(&'a self, session_id: &'a str, lots: Vec<Lot>) -> ApiFuture<'a, Vec<String>>;
    fn team_verdict<'a>(&'a self, session_id: &'a str, ok: bool, reason: &'a str, agents: Vec<String>) -> ApiFuture<'a, Result<(), VerdictRefusal>>;
}
