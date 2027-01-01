//! One session = one conversation with Claude Code in one folder. It owns the claude process (started when a message needs
//! it, released when idle), the event log, the state machine and the requests waiting for the user; everything it does is
//! published as events with a sequence number.
//!
//! All its state sits in one `RefCell`, borrowed for a statement at a time: no borrow is held while anything outside is
//! called (its deps, its process, another of its methods), which may come back into the session at once.

pub mod core;
pub mod relay;
pub mod tune;

use shared::types::{GeneratedPicture, PostPage, ResultInfo};
use std::cell::{Ref, RefCell, RefMut};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use shared::types::{
    AddedAgent, AttentionKind, ChromeView, ClaudeSettings, CodeRepo, Handoff, ImageUpload, PermissionPrompt, Provider, QueuedMessage, Quota, Record, RemoteControl, SentFile,
    ServerMessage, SessionInfo, SessionSender, SessionState, SlashCommand, WorkerCli,
};
use tokio::sync::{oneshot, watch};
use tokio::task::{AbortHandle, JoinHandle};

use crate::base::json::Json;
use crate::base::now_ms;
use crate::claude::asides::Titler;
use crate::claude::process::{LaunchOptions, ProcessHandle, ProcessHandlers, Ways};
use crate::claude::stream::normalizer::{AgentLaunch, Normalizer, Tally};
use crate::claude::stream::requests::ElicitationField;
use crate::claude::stream::result_card::CommandLog;
use crate::claude::stream::schedules::Schedules;
use crate::scripts::shell::ShellRunner;
use crate::sessions::store::log::SessionLog;

pub use crate::claude::TurnEnd;

/// The longest first message kept, in UTF-16 units.
pub const MAX_FIRST_MESSAGE: usize = 300;
/// How long an empty turn and an interrupt without answer are given, unless the deps say otherwise.
pub const GRACE_MS: u64 = 3000;

/// The live process of a session runs on another account than the one the session is on now.
pub struct AccountSwitch {
    /// the name of the account it is on now
    pub name: String,
    /// the account the process runs on is at its limit: nothing is worth keeping it for
    pub old_at_limit: bool,
}

/// The work a session's process is kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Subagents,
    Background,
    Wakeup,
}

/// What a session needs from the rest of the server. A method with a default answers as a server that has nothing of the
/// kind.
pub trait SessionDeps {
    /// The factory of the process: its handlers are never called before it returns. Err: none may be started (no Claude
    /// Code, the server is stopping, the account is out of budget), and the message stays.
    fn spawn_process(&self, launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String>;
    fn log(&self) -> SessionLog;
    fn broadcast(&self, message: ServerMessage);
    /// save sessions.json soon
    fn persist(&self);
    fn on_init_commands(&self, names: Vec<String>);
    fn on_command_details(&self, commands: Vec<SlashCommand>);
    fn on_quota(&self, quota: Quota);
    /// the real path of the working directory if it is still allowed
    fn allowed_directory(&self, cwd: &str) -> Option<String>;
    /// stores a picture sent by the user and returns its name
    fn save_image(&self, image: &ImageUpload) -> Result<String, String>;
    fn kept_image(&self, _name: &str) -> Option<ImageUpload> {
        None
    }
    /// how many claude processes are alive across all sessions
    fn live_count(&self) -> usize;
    fn max_live(&self) -> usize;
    fn idle_ms(&self) -> u64;
    /// how a sub-agent was launched, from what Claude Code keeps of the conversation on disk
    fn agent_launch(&self, cwd: &str, conversation: &str, agent: &str) -> Option<AgentLaunch>;

    /// None: the process runs on the session's account
    fn account_switch(&self) -> Option<AccountSwitch> {
        None
    }
    /// what an answer cost, and its model when it has no price
    fn on_spend(&self, _dollars: f64, _uncounted: Option<&str>) {}
    fn past_cap(&self) -> Option<bool> {
        None
    }
    fn on_capped(&self, _note: &str) {}
    /// the session's account says nothing of what an answer used until it is finished
    fn settles(&self) -> bool {
        false
    }
    fn over_budget(&self) -> Option<String> {
        None
    }
    /// the session runs on a model on this computer: it costs nothing
    fn costless(&self) -> bool {
        false
    }
    /// the session now waits for the user (a turn ended, a permission or a question, an error)
    fn on_attention(&self, _kind: AttentionKind, _session: &SessionInfo) {}
    /// a sub-agent is done (`kind`: its subagent_type)
    fn on_subagent_left(&self, _kind: &str) {}
    /// files Claude sent the user, once stored
    fn on_files(&self, _caption: &str, _files: &[SentFile], _result: Option<&ResultInfo>, _generated: Option<&GeneratedPicture>) {}
    /// a page it published
    fn on_page(&self, _page: PostPage) {}
    /// whether the session's process was launched with the shared browser
    fn shared_browser(&self) -> bool {
        false
    }
    /// whether the session's process was launched with the user's own Chrome
    fn chrome(&self) -> bool {
        false
    }
    /// the names of the keys the user gave it; None without os-secret
    fn secret_names(&self) -> Option<Vec<String>> {
        None
    }
    fn titler(&self) -> Option<Titler> {
        None
    }
    /// The folders of the Claude Code mods its conversation made. None: it is not told of mods (another agent, or no
    /// open-space tools to make one of Snowkite's with).
    fn claude_mods(&self) -> Option<Vec<String>> {
        None
    }
    /// the workers it may delegate to with the open-space tools
    fn workers(&self) -> Vec<WorkerCli> {
        Vec::new()
    }
    fn image_workers(&self) -> Vec<WorkerCli> {
        Vec::new()
    }
    /// the agents the user added, whose names the workers are called by
    fn added_agents(&self) -> Vec<AddedAgent> {
        Vec::new()
    }
    /// stops the workers it delegated to
    fn stop_workers(&self) {}
    fn inherited_secrets(&self) -> Vec<String> {
        Vec::new()
    }
    /// where a file the user uploaded is
    fn upload_path(&self, _id: &str) -> Option<PathBuf> {
        None
    }
    /// a file attached to a message: the sweep under way leaves it
    fn renew_upload(&self, _id: &str) {}
    /// keeps a copy of a file Claude sent; its stored name
    fn copy_file(&self, _path: String) -> LocalBoxFuture<'static, Option<String>> {
        Box::pin(ready(None))
    }
    /// keeps a copy of the files a published page loads; the stored bundle's name
    fn bundle_page(&self, _page: String, _files: Record<String>) -> LocalBoxFuture<'static, Option<String>> {
        Box::pin(ready(None))
    }
    /// the project a folder belongs to when it is not its own
    fn project_home(&self, _cwd: &str) -> Option<String> {
        None
    }
    /// at the limit: lets the process of a session waiting the longest go, to start this one
    fn make_room(&self) -> bool {
        false
    }
    /// who the other sessions named in a message by "@" are, for Claude ('': none named)
    fn mentioned(&self, _text: &str) -> String {
        String::new()
    }
    /// the user's first name and the note for every new agent
    fn identity(&self) -> (String, String) {
        Default::default()
    }
    fn agent_ways(&self, _id: &str) -> Option<Ways> {
        None
    }
    fn claude_settings(&self) -> Option<ClaudeSettings> {
        None
    }
    /// files the session may not read nor change
    fn hidden(&self) -> Vec<String> {
        Vec::new()
    }
    fn prompt_suggestions(&self) -> bool {
        false
    }
    fn peer_name(&self, _address: &str) -> Option<String> {
        None
    }
    fn name_taken(&self, _name: &str) -> bool {
        false
    }
    /// time source, epoch ms
    fn now(&self) -> f64 {
        now_ms() as f64
    }
    /// runs a command typed with "!"
    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        None
    }
    fn grace_ms(&self) -> u64 {
        GRACE_MS
    }
    fn on_turn_end(&self, _session: &SessionInfo, _how: TurnEnd) {}
    /// it may be at rest now, with or without a turn that ends: a state change, its last background task over
    fn on_rest(&self) {}
    /// a turn was recorded as ended (`turn`: its number, 0 before the first), queued messages or not: what its files are
    /// now is kept
    fn on_checkpoint(&self, _turn: f64) {}
    /// its account's sign-in was refused (`false`), or the model answered on it (`true`)
    fn on_sign_in(&self, _works: bool) {}
    /// its account runs on an API key: there is no sign-in to refuse
    fn on_key(&self) -> bool {
        false
    }
    /// every turn that ends on a session run on another agent than Claude Code
    fn on_agent_turn(&self, _tokens: Option<f64>) {}
    fn on_auto_compact_failed(&self) {}
    /// /clear started a new conversation
    fn on_cleared(&self) {}
    /// when the five-hour window of the last usage known resets (epoch ms), if ahead
    fn known_reset(&self) -> Option<f64> {
        None
    }
    /// a pause of the usage limit began, moved or was lifted
    fn on_pause_changed(&self) {}
    fn agent_off(&self, _provider: &str) -> bool {
        false
    }
    fn code_repo(&self, _file: &str) -> Option<CodeRepo> {
        None
    }
    fn code_repo_of_command(&self, _command: &str) -> Option<CodeRepo> {
        None
    }
    fn branch_at(&self, _root: &str) -> Option<String> {
        None
    }
    fn run_permission_ms(&self) -> u64 {
        0
    }
}

/// Why we asked the process to stop (nobody did: it ended or crashed on its own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    Closed,
    Idle,
    /// Snowkite stops while it works
    Cut,
}

/// What follows once the process is gone.
pub type After = Box<dyn FnOnce(Rc<Session>)>;

pub struct StopRequest {
    pub reason: StopReason,
    pub note: String,
    pub after: Option<After>,
}

/// A request waiting for the user: what to send back, and what to show.
pub struct PendingRequest {
    pub input: Json,
    pub suggestions: Vec<Value>,
    pub prompt: PermissionPrompt,
    /// an `os-secret ask` (no tool call of Claude Code's), told the names given, or None when refused or cancelled
    pub given: Option<oneshot::Sender<Option<Vec<String>>>>,
    /// an MCP server's elicitation, answered with an action and these values
    pub fields: Option<Vec<ElicitationField>>,
}

/// The message of the turn under way, sent again when a short rate limit of its agent stops it.
pub struct LastAsk {
    pub text: String,
    pub images: Vec<ImageUpload>,
    pub files: Vec<String>,
    pub handoff: Option<Provider>,
    pub relay: Option<Handoff>,
    pub author: Author,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Author {
    User,
    ExternalAgent,
    Session(SessionSender),
}

impl Author {
    pub fn of(message: &QueuedMessage) -> Self {
        match &message.sender {
            _ if message.quiet => Self::ExternalAgent,
            Some(sender) => Self::Session(sender.clone()),
            None => Self::User,
        }
    }

    pub fn quiet(&self) -> bool {
        *self == Self::ExternalAgent
    }

    pub fn sender(&self) -> Option<&SessionSender> {
        if let Self::Session(sender) = self { Some(sender) } else { None }
    }
}

/// Snowkite compacts the conversation on its own: how the session was before, to go back to it.
#[derive(Debug, Clone, Copy)]
pub struct AutoCompaction {
    pub resting: bool,
    pub had_process: bool,
    pub compacted: bool,
}

/// A "!" command still running: how to stop it, and whether it has ended.
pub struct RunningShell {
    pub stop: watch::Sender<bool>,
    pub done: watch::Receiver<bool>,
}

/// A trigger's caps (0: none).
#[derive(Debug, Clone, Copy, Default)]
pub struct Caps {
    pub cost: f64,
    pub minutes: f64,
}

/// A task that waits for its time: dropping it takes it back.
pub struct Timer(AbortHandle);

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Everything that changes in a session.
pub struct Inner {
    /// what is stored of it: the computed fields stay empty here (see `Session::snapshot`)
    pub info: SessionInfo,
    pub context: SessionState,
    pub process: Option<Rc<dyn ProcessHandle>>,
    /// which launch `process` is: what an earlier one says is not listened to
    pub generation: u64,
    pub normalizer: Option<Rc<RefCell<Normalizer>>>,
    /// the conversation's tokens so far, which a process's result goes on from
    pub tally: Option<Rc<RefCell<Tally>>>,
    /// the only record of the requests waiting for the user, oldest first; emptied at the end of each turn and when the
    /// process goes
    pub requests: Vec<(String, PendingRequest)>,
    /// the real path the current process runs in
    pub folder: String,
    pub idle_timer: Option<Timer>,
    /// wake-ups and cron jobs the process holds (they die with it)
    pub schedules: Schedules,
    pub stop_request: Option<StopRequest>,
    /// the provider it ran on before switches that no message followed yet
    pub switched_from: Option<Provider>,
    /// the handoff the turn under way carries
    pub carried: Option<Handoff>,
    /// the last event before the turn under way's message
    pub asked_after: f64,
    pub last_ask: Option<LastAsk>,
    /// short rate limits of its agent in a row
    pub agent_retries: u32,
    pub retry_shortly: bool,
    pub retry_timer: Option<Timer>,
    pub interrupted: bool,
    /// it was stopped for the queue to leave
    pub sends_after_stop: bool,
    pub withdrawing: Vec<String>,
    /// Claude Code no longer has the conversation it was asked to go on with
    pub conversation_gone: bool,
    /// the message sent again to a new conversation was already shown, after this event
    pub again_after: Option<f64>,
    /// a mode its agent takes only when it starts was chosen during a turn
    pub release_after_turn: Option<&'static str>,
    /// a push from its shell asks the user first
    pub pushes_held: bool,
    /// what its commands gave, for its result cards
    pub command_log: CommandLog,
    /// the subject of the result card shown in this turn
    pub shown_result: Option<String>,
    pub finishing: bool,
    /// finish_run said this turn has nothing for the user
    pub quiet_finish: bool,
    pub caps: Caps,
    /// what the run spent so far at list prices
    pub spent: f64,
    /// an answer came from a model that is not Claude
    pub other_provider: bool,
    pub capped: bool,
    pub cap_timer: Option<Timer>,
    /// when the time cap stops the run (epoch ms), while its timer runs
    pub cap_deadline: f64,
    /// what is left of the time cap (ms)
    pub cap_left: f64,
    pub request_timers: HashMap<String, Timer>,
    /// the pictures of the queued messages, by queue id: in memory only
    pub queued_images: HashMap<String, Vec<ImageUpload>>,
    /// the other files of the queued messages, by queue id, as their upload ids
    pub queued_files: HashMap<String, Vec<String>>,
    /// the text being written not sent yet, by who writes it
    pub partials: Vec<(String, String)>,
    pub partial_timer: Option<Timer>,
    /// what an agent wrote last, and how many tools it called since
    pub last_say: HashMap<String, (String, u32)>,
    /// the files being copied, in the order they were sent
    pub copies: Option<JoinHandle<()>>,
    /// when get_usage was last asked for the header's usage
    pub usage_asked_at: f64,
    /// where other Claude Code sessions reach the current process
    pub socket: String,
    /// the commands run with "!" since the last message, with what they wrote
    pub shell_notes: Vec<String>,
    pub shells: HashMap<String, RunningShell>,
    /// something happened in the turn under way (or since the last one ended)
    pub turn_output: bool,
    /// opened with pictures or files alone: its title comes from what the agent answers
    pub titled_by_answer: bool,
    /// /clear's turn, empty: it ends at once
    pub cleared: bool,
    /// an empty result waiting to see whether the turn goes on
    pub empty_result: Option<Timer>,
    /// Remote Control, while it is on
    pub remote: Option<RemoteControl>,
    /// the page its agent last had in the user's own Chrome
    pub chrome: Option<ChromeView>,
    /// the next message Claude Code predicts
    pub suggestion: Option<String>,
    pub auto_compaction: Option<AutoCompaction>,
    /// its worktree is being made or moved: messages wait in the queue
    pub preparing: bool,
    /// the main checkout's folder when its own is in a worktree made outside Snowkite
    pub checkout: Option<String>,
    /// what the agent said its running turn used, for the usage ledger
    pub agent_tokens: f64,
    pub titling: bool,
    pub launched_name: String,
    /// the thread said the account switch under way waits
    pub switch_wait_said: bool,
    /// the pause being made is that of a start just refused, not of the usage limit
    pub start_refused: bool,
}

pub struct Session {
    pub(crate) deps: Rc<dyn SessionDeps>,
    pub(crate) inner: RefCell<Inner>,
    pub(crate) this: Weak<Session>,
}

impl Session {
    pub fn new(info: SessionInfo, deps: Rc<dyn SessionDeps>) -> Rc<Self> {
        let checkout =
            crate::git::worktrees::checkout_home(std::path::Path::new(&info.cwd)).map(|folder| folder.to_string_lossy().into_owned()).or_else(|| deps.project_home(&info.cwd));
        Rc::new_cyclic(|this| Self {
            inner: RefCell::new(Inner {
                context: info.state.clone(),
                info,
                process: None,
                generation: 0,
                normalizer: None,
                tally: None,
                requests: Vec::new(),
                folder: String::new(),
                idle_timer: None,
                schedules: Schedules::default(),
                stop_request: None,
                switched_from: None,
                carried: None,
                asked_after: 0.0,
                last_ask: None,
                agent_retries: 0,
                retry_shortly: false,
                retry_timer: None,
                interrupted: false,
                sends_after_stop: false,
                withdrawing: Vec::new(),
                conversation_gone: false,
                again_after: None,
                release_after_turn: None,
                pushes_held: false,
                command_log: CommandLog::default(),
                shown_result: None,
                finishing: false,
                quiet_finish: false,
                caps: Caps::default(),
                spent: 0.0,
                other_provider: false,
                capped: false,
                cap_timer: None,
                cap_deadline: 0.0,
                cap_left: 0.0,
                request_timers: HashMap::new(),
                queued_images: HashMap::new(),
                queued_files: HashMap::new(),
                partials: Vec::new(),
                partial_timer: None,
                last_say: HashMap::new(),
                copies: None,
                usage_asked_at: f64::NEG_INFINITY,
                socket: String::new(),
                shell_notes: Vec::new(),
                shells: HashMap::new(),
                turn_output: false,
                cleared: false,
                empty_result: None,
                titled_by_answer: false,
                remote: None,
                chrome: None,
                suggestion: None,
                auto_compaction: None,
                preparing: false,
                checkout,
                agent_tokens: 0.0,
                titling: false,
                launched_name: String::new(),
                switch_wait_said: false,
                start_refused: false,
            }),
            deps,
            this: this.clone(),
        })
    }

    pub(crate) fn get(&self) -> Ref<'_, Inner> {
        self.inner.borrow()
    }

    pub(crate) fn set(&self) -> RefMut<'_, Inner> {
        self.inner.borrow_mut()
    }
}

/// A new session's stored fields.
pub fn new_session_info(id: &str, name: &str, cwd: &str, model: &str, permission_mode: &str, now: f64) -> SessionInfo {
    let now = shared::types::Num(now);
    serde_json::from_value(json!({
        "id": id, "name": name, "cwd": cwd, "model": model, "permissionMode": permission_mode,
        "activeModel": "", "state": "wait", "stateSince": now, "createdAt": now, "turns": 0, "permissions": [],
        "subagents": [], "command": "", "lastMessage": "", "resumable": false, "lastSeq": 0,
    }))
    .expect("a new session has every field it needs")
}
