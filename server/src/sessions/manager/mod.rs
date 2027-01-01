//! The list of sessions: creation with the folder and option checks, persistence across restarts,
//! and a clean shutdown of every process. On disk, under the data folder: sessions.json (the list, rewritten whole) and
//! logs/<session id>.jsonl (one event a line).
//!
//! All that changes sits in one `RefCell`, borrowed for a statement at a time. A session calls back into the list from
//! inside its own methods (to be saved, to count the live ones), so none is called while the list is borrowed.

mod back;
pub mod branches;
pub mod core;
pub mod limits;
pub mod tools;

pub use back::RewindPreview;

use shared::lists::app_preferences::DEFAULT_BRANCH_PREFIX;
use shared::types::{GeneratedPicture, PostPage, ProjectScripts, ResultInfo};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::ready;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use crate::tools::catalog::NamedTool;
use futures_util::future::{LocalBoxFuture, Shared};
use shared::types::{
    AccountsBrowser, AddedAgent, AgentTurn, Aside, AttentionKind, ClaudeSettings, FolderCode, GitPending, GitRemote, LimitQuestion, ModelChoice, Quota, Record, Relay, SavedTag,
    SentFile, ServerMessage, SessionInfo, SlashCommand, SpawnedPolicy, TeamTag, TriggerRestrict, TriggerTag, WorkerCli,
};
use tokio::task::AbortHandle;

use crate::agents::session::AgentSessionLaunch;
use crate::agents::specs::limit_question::LimitQuestions;
use crate::base::config::Config;
use crate::base::environment::Environment;
use crate::base::now_ms;
use crate::claude::asides::{AsideRunner, AsideStop, ResultWriter, Tagger, Titler};
use crate::claude::process::{CatalogProbe, ProcessFactory, ProcessHandle, ProcessHandlers, Ways};
use crate::files::guard::trust::TrustedFolders;
use crate::git::changes::starts::StartItems;
use crate::git::worktrees::starts::PullStart;
use crate::i18n::st;
use crate::keys::secrets::SecretStore;
use crate::scripts::shell::ShellRunner;
use crate::sessions::checkpoints::Turns;
use crate::sessions::session::{Caps, GRACE_MS, Session, TurnEnd};
use crate::sessions::store::log::SessionLog;
use crate::sessions::store::tags::ConversationTags;

/// Starts a session's process on another agent than Claude Code.
pub type AcpFactory = Rc<dyn Fn(AgentSessionLaunch, ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String>>;

/// The Claude accounts.
pub trait ClaudeAccounts {
    /// the variables a process on this account gets. Err: its folder could not be made ready
    fn env(&self, id: &str) -> Result<Environment, String>;
    fn has(&self, id: &str) -> bool;
    fn name_of(&self, id: &str) -> String;
    fn ids(&self) -> Vec<String>;
    fn signed_in(&self, id: &str) -> bool;
    fn on_key(&self, _id: &str) -> bool {
        false
    }
    fn runs_claude(&self, _id: &str) -> bool {
        true
    }
    fn over_budget(&self, _id: &str) -> bool {
        false
    }
    /// it costs nothing (a model on this computer)
    fn free(&self, _id: &str) -> bool {
        false
    }
    /// its folder is signed in as someone else than it was: who it was, who it is now
    fn moved(&self, _id: &str) -> Option<(String, String)> {
        None
    }
    fn spend(&self, _id: &str, _dollars: f64, _uncounted: Option<&str>) {}
    /// its answers say what they used only once finished
    fn settles(&self, _id: &str) -> bool {
        false
    }
}

/// The workers the sessions delegated to: stopped with their session.
pub trait SessionWorkers {
    fn stop_session(&self, session_id: &str);
    fn stop_all(&self);
    fn available(&self) -> Vec<WorkerCli>;
    fn image_workers(&self) -> Vec<WorkerCli>;
}

/// A pipeline run, as "@" finds it.
#[derive(Debug, Clone)]
pub struct PipelineRun {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub lead_session_id: String,
}

/// The browser options of a session's launch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrowserLaunch {
    pub mcp_config: Option<String>,
    pub agents: Option<String>,
    pub chrome: bool,
}

/// What the user chose for the worktrees (Preferences).
#[derive(Debug, Clone)]
pub struct WorktreeChoices {
    pub prefix: String,
    /// '' for each repository's own `.claude/worktrees`
    pub folder: String,
    /// days without activity after which a finished worktree goes; 0: never
    pub clean_days: f64,
    /// whether the caches closed sessions left are emptied
    pub clean_caches: bool,
    /// by the path of each repository's main checkout
    pub scripts: Record<ProjectScripts>,
}

impl Default for WorktreeChoices {
    fn default() -> Self {
        Self { prefix: DEFAULT_BRANCH_PREFIX.to_owned(), folder: String::new(), clean_days: 0.0, clean_caches: false, scripts: Record::default() }
    }
}

/// What the list is given (`SessionManagerDeps`). A method with a default answers as a server that has nothing of the
/// kind.
pub trait ManagerDeps {
    /// read at each use: the settings change it (roots, live sessions)
    fn config(&self) -> Rc<Config>;
    /// None: Claude Code is not installed, sessions are listed but not started
    fn spawn_process(&self) -> Option<ProcessFactory>;
    fn broadcast(&self, message: ServerMessage);
    /// where Claude Code keeps its conversations (~/.claude is under it)
    fn home(&self) -> PathBuf;

    /// the server's log
    fn log(&self, _message: &str) {}
    /// epoch ms
    fn now(&self) -> f64 {
        now_ms() as f64
    }
    fn grace_ms(&self) -> u64 {
        GRACE_MS
    }
    fn run_permission_ms(&self) -> u64 {
        0
    }
    fn team_names(&self, _run_id: &str) -> Vec<String> {
        Vec::new()
    }
    fn pipelines(&self) -> Vec<PipelineRun> {
        Vec::new()
    }
    fn on_run_capped(&self, _run: &str) {}
    /// whether what a stop or a crash (`crashed`) cut goes on by itself: the user wants it, and nothing of before still runs
    fn resumes_work(&self, _crashed: bool) -> bool {
        false
    }
    /// these were cut and wait for the user
    fn on_cut(&self, _sessions: &[SessionInfo]) {}
    /// a session now waits for the user
    fn on_attention(&self, _kind: AttentionKind, _session: &SessionInfo) {}
    fn on_files(&self, _session_id: &str, _caption: &str, _files: &[SentFile], _result: Option<&ResultInfo>, _generated: Option<&GeneratedPicture>) {}
    fn on_page(&self, _session_id: &str, _page: PostPage) {}
    /// whether a repository's remote may be asked what it has: its forge is on in the settings
    fn may_fetch(&self, _remote: Option<&GitRemote>) -> bool {
        false
    }
    /// the open pull requests and issues of a repository, on its forge
    fn start_items(&self, _main_root: PathBuf) -> LocalBoxFuture<'static, Result<StartItems, String>> {
        Box::pin(ready(Ok(Default::default())))
    }
    fn pull_start(&self, _main_root: PathBuf, _number: f64) -> LocalBoxFuture<'static, Result<PullStart, String>> {
        Box::pin(ready(Err(st().forges.no_origin.to_owned())))
    }
    /// links the pull request a session was started on
    fn link_pull(&self, _session_id: &str, _url: &str) {}
    fn on_subagent_left(&self, _session_id: &str, _kind: &str) {}
    /// a turn ended (before the list's own work on it)
    fn on_turn_end(&self, _session_id: &str, _how: TurnEnd) {}
    fn worktree_choices(&self) -> WorktreeChoices {
        WorktreeChoices::default()
    }
    /// The permission mode the user's sessions start in.
    fn usual_mode(&self) -> shared::types::PermissionMode {
        shared::types::PermissionMode::Manual
    }
    /// where Claude Code gives each conversation a folder of its own for its working files
    fn agents_folder(&self) -> Option<PathBuf> {
        None
    }
    /// the accounts and agents that never take over (Preferences.relaysOff)
    fn relays_off(&self) -> Vec<Relay> {
        Vec::new()
    }
    /// whether a checkpoint is kept at the end of each turn (Preferences.keepCheckpoints)
    fn keep_checkpoints(&self) -> bool {
        true
    }
    /// an account's sign-in was refused, or works again (signed_out_accounts)
    fn on_sign_in_changed(&self) {}
    /// a turn ended on a session run on another agent than Claude Code
    fn agent_turn(&self, _turn: AgentTurn) {}
    /// a session an automaton or a pipeline started rested on its own once done (its browser goes with it)
    fn on_rested_alone(&self, _session_id: &str) {}
    /// the session's worktree is about to be removed: whatever runs in it must go first
    fn before_worktree_removal(&self, _session_id: &str) {}
    /// the user's first name and their note for every agent
    fn identity(&self) -> (String, String) {
        Default::default()
    }
    fn agent_ways(&self, _id: &str) -> Option<Ways> {
        None
    }
    fn claude_settings(&self) -> Option<ClaudeSettings> {
        None
    }
    /// files the sessions may not read nor change
    fn hidden(&self) -> Vec<String> {
        Vec::new()
    }
    fn prompt_suggestions(&self) -> bool {
        false
    }
    fn ask_aside(&self) -> Option<AsideRunner> {
        None
    }
    /// `agent`: the one the session is on, "claude" or another
    fn tagger(&self, _agent: &str) -> Option<Tagger> {
        None
    }
    fn result_writer(&self, _agent: &str) -> Option<ResultWriter> {
        None
    }
    fn titler(&self, _agent: &str) -> Option<Titler> {
        None
    }
    fn auto_tag(&self) -> bool {
        false
    }
    fn tag_rule(&self) -> String {
        String::new()
    }
    fn tag_choices(&self) -> Vec<SavedTag> {
        Vec::new()
    }
    /// "set", "suggest" or "none"
    fn tag_fallback(&self) -> String {
        "set".to_owned()
    }
    fn remote_by_default(&self) -> bool {
        false
    }
    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        None
    }
    fn probe_catalog(&self) -> Option<CatalogProbe> {
        None
    }
    /// the browsers Snowkite shows, for a session and its testers
    fn browser_mcp(&self, _session_id: &str, _untrusted: bool, _accounts: AccountsBrowser) -> BrowserLaunch {
        BrowserLaunch::default()
    }
    /// the --mcp-config of the computer server while the session has the Mac apps on
    fn computer_mcp(&self, _session_id: &str) -> Option<String> {
        None
    }
    fn open_user_chrome(&self) {}
    fn accounts_browser(&self) -> AccountsBrowser {
        AccountsBrowser::Shared
    }
    fn accounts(&self) -> Option<Rc<dyn ClaudeAccounts>> {
        None
    }
    fn account_fallback(&self) -> bool {
        false
    }
    /// the account new sessions run on ("": the main one)
    fn default_account(&self) -> String {
        String::new()
    }
    fn on_account_quota(&self) {}
    fn open_space_mcp(&self, _session_id: &str, _untrusted: bool) -> Option<String> {
        None
    }
    /// the --mcp-config of the tools connected on the Tools page, for a session of this account or agent, without those `off`
    fn tool_servers(&self, _session_id: &str, _runner: &str, _off: &[String]) -> Option<String> {
        None
    }
    /// the MCP servers of Claude Code a session on this account starts without
    fn hidden_servers(&self, _account: &str) -> Vec<String> {
        Vec::new()
    }
    /// the tools "@" can name in a session of this account or agent
    fn named_tools(&self, _runner: &str, _claude: bool) -> Vec<NamedTool> {
        Vec::new()
    }
    /// None: no session may run on another agent
    fn spawn_acp_process(&self) -> Option<AcpFactory> {
        None
    }
    /// the model of an agent when the session chose none ("": the agent's own)
    fn provider_model(&self, _provider: &str) -> String {
        String::new()
    }
    fn provider_fallback(&self) -> bool {
        false
    }
    fn provider_fallback_order(&self) -> Option<Vec<Relay>> {
        None
    }
    fn default_provider(&self) -> Option<String> {
        None
    }
    /// the agents found and signed in
    fn agents_ready(&self) -> Vec<WorkerCli> {
        Vec::new()
    }
    /// an agent that is here but cannot run for want of Node
    fn lacks_node(&self, _provider: &str) -> bool {
        false
    }
    /// the agents found, signed in or not
    fn agents_found(&self) -> Vec<WorkerCli> {
        Vec::new()
    }
    /// turned off by the user: never started nor switched to
    fn agent_off(&self, _provider: &str) -> bool {
        false
    }
    fn added_agents(&self) -> Vec<AddedAgent> {
        Vec::new()
    }
    fn on_limit_question(&self, _question: LimitQuestion, _title: &str, _body: &str) {}
    /// the keys the user gives the sessions
    fn secrets(&self) -> Option<Rc<SecretStore>> {
        None
    }
    /// every agent is given the rules of the others and one folder of notes per project
    fn share_memory(&self) -> bool {
        false
    }
    /// the variables that let a session's os-secret reach them
    fn secret_env(&self, _session_id: &str) -> Environment {
        Environment::new()
    }
    /// what git says a folder holds that is not committed or not pushed
    fn read_git(&self, cwd: PathBuf) -> LocalBoxFuture<'static, Option<GitPending>> {
        Box::pin(async move { crate::git::worktrees::pending_git::read_git_pending(&cwd).await })
    }
}

/// What only the server sets on a new session, for one a trigger, a pipeline or another session starts.
#[derive(Debug, Clone, Default)]
pub struct Started {
    pub trigger: Option<TriggerTag>,
    pub team: Option<TeamTag>,
    pub role: Option<String>,
    pub allowed_tools: Vec<String>,
    pub restrict: Option<TriggerRestrict>,
    /// Remote Control turned on whatever the settings say
    pub remote: bool,
    pub caps: Option<Caps>,
    pub run: Option<String>,
    pub accounts_browser: Option<AccountsBrowser>,
    pub spawned: bool,
    pub spawned_by: Option<String>,
    pub afterwards: Option<SpawnedPolicy>,
    pub provider: Option<WorkerCli>,
    pub from_run: bool,
}

/// Why a session was not made.
#[derive(Debug)]
pub enum Refused {
    /// the folder runs code of its own and was never trusted: the user must decide first
    TrustNeeded {
        cwd: String,
        code: FolderCode,
    },
    Said(String),
}

/// Where a session stands for the vault.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub cwd: String,
    pub project: Option<String>,
    pub trigger: bool,
    pub untrusted: bool,
    pub spawned: bool,
}

/// A task that waits for its time: dropping it takes it back.
struct Alarm(AbortHandle);

impl Drop for Alarm {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The side question of a session, and how to withdraw it while it is asked.
struct AsideEntry {
    /// which question it is: the answer of one replaced or put away is dropped
    asked: Rc<()>,
    aside: Aside,
    stop: Option<AsideStop>,
}

/// A probe of a folder under way, awaited by whoever asks for the same one.
type Probe = Shared<LocalBoxFuture<'static, ()>>;

/// Everything that changes in the list.
struct State {
    shared_caps: limits::SharedCaps,
    cut: core::cut::Cut,
    /// in the order they were opened
    sessions: Record<Rc<Session>>,
    logs: HashMap<String, SessionLog>,
    /// the latest read of git for each session: an older read that ends after it is dropped
    git_reads: HashMap<String, u64>,
    command_names: Vec<String>,
    command_details: Record<SlashCommand>,
    /// the commands of each session folder, as probed
    folder_commands: Record<Vec<SlashCommand>>,
    models: Vec<ModelChoice>,
    /// one probe at a time per folder
    probes: HashMap<String, Probe>,
    commands: Vec<SlashCommand>,
    quota: Option<Quota>,
    /// the last usage of each added account (`quota` is the main one's)
    quotas: Record<Quota>,
    /// the account each running process was started on ("": the main one)
    launched_accounts: HashMap<String, String>,
    /// an idle compaction failed: none is tried again until a turn ends well
    idle_compact_paused: bool,
    save_timer: Option<Alarm>,
    /// the list is being read: what is in memory is only a part of the file, which is not written over
    loading: bool,
    sweeping: bool,
    sweep_again: bool,
    release_timer: Option<Alarm>,
    /// wakes the sessions the usage limit paused
    limit_timer: Option<Alarm>,
    limit_questions: LimitQuestions,
    /// set by shutdown(): no new process may start after it
    stopping: bool,
    asides: HashMap<String, AsideEntry>,
    /// new conversations that have not sent a message with words yet: that message gives their tag
    awaiting_tag: HashSet<String>,
    writing_results: bool,
    /// by session: the turn a result was asked for, and how many times
    result_tries: HashMap<String, (f64, u32)>,
    /// the dollars an agent reported for the turn under way
    agent_spent: HashMap<String, f64>,
    /// the browsers each session's last process was launched with
    launched_browsers: HashMap<String, BrowserLaunch>,
    /// the folder of the notes each session on another agent than Claude was told of
    shared_notes: HashMap<String, PathBuf>,
    /// sessions whose process waits for the end of a turn to be released for other browsers
    switching_browsers: HashSet<String>,
    /// what each is told once relaunched: they go on by themselves
    relaunch_requests: HashMap<String, Relaunch>,
    /// the sessions told that their last turns had no checkpoint, their modified files being too big: said once, until one
    /// is kept again
    too_big: HashSet<String>,
    refused_accounts: HashSet<String>,
    workers: Option<Rc<dyn SessionWorkers>>,
    trusted: TrustedFolders,
    conversation_tags: ConversationTags,
    /// the setup scripts and checks under way, by the root of their worktree
    setups: HashMap<String, branches::Setup>,
    /// the queues of merges that have a runner
    lines: HashSet<branches::Line>,
    /// how many times each queued session's branch was found moved after its check, since it was queued
    moves: HashMap<String, u32>,
    /// how many rebases and landings of those queues are under way
    steps: tokio::sync::watch::Sender<usize>,
}

/// A session's process to replace once it waits; `always`: even with the browsers it has, for what else it gets at
/// launch.
#[derive(Debug, Clone)]
struct Relaunch {
    note: String,
    always: bool,
}

pub struct SessionManager {
    /// the checkpoint work of each session, one after the other
    checkpoints: Turns,
    deps: Rc<dyn ManagerDeps>,
    state_file: PathBuf,
    logs_dir: PathBuf,
    state: RefCell<State>,
    this: Weak<SessionManager>,
}
