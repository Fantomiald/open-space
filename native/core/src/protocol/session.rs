//! A session as the server tells it, and what goes with one (`SessionInfo` of `shared/protocol.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    AccountsBrowser, CacheRequest, CodeRepo, FileDiff, GitPending, KeysCard, PullRequestLink, RunEnd, SlashCommand, TeamTag, Ticket, TriggerRestrict, TriggerTag, WorkerOption,
    WorktreeInfo,
};

/// How hard it thinks; the empty word is the model's default.
pub use shared::types::Effort;
/// Where a session stands: `perm` waits for a yes or no, `wait` for a message.
pub use shared::types::SessionState;
pub use shared::types::{
    AsideState, BackgroundKind, Compacting, LogLevel, LogSource, PermissionDecision, PermissionMode, RemoteState, SearchAuthor, SendWhen, SwitchReason, WorkerKind,
};

/// The id of an agent besides Claude (`codex`, `acp-…`), or `claude` where the page allows it.
pub type WorkerCli = String;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    pub question: String,
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
    pub hint: Option<String>,
}

/// A tool call waiting for the user.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionPrompt {
    pub request_id: String,
    pub who: String,
    pub tool: String,
    pub detail: String,
    pub can_always: bool,
    pub always: Option<Vec<String>>,
    pub questions: Option<Vec<Question>>,
    pub secrets: Option<Vec<String>>,
    pub keys: Option<KeysCard>,
    pub declinable: bool,
    pub diff: Option<FileDiff>,
    pub reason: Option<String>,
    pub cause: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubagentInfo {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub task: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerInfo {
    pub id: String,
    pub name: String,
    pub worker: WorkerCli,
    pub kind: WorkerKind,
    pub since: f64,
}

/// A command left running in the background.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundTask {
    pub id: String,
    pub description: String,
    pub kind: Option<BackgroundKind>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PendingItem {
    pub id: String,
    pub text: String,
    pub since: f64,
}

/// What the user set aside or added to a session's tags and section by hand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manual {
    pub tags: bool,
    pub section: bool,
    pub added: Option<Vec<String>>,
    pub removed: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Relayed {
    pub from: WorkerCli,
    pub since: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSender {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
    pub images: Option<u64>,
    pub files: Option<u64>,
    pub handoff: Option<WorkerCli>,
    pub relay: Option<Relayed>,
    pub quiet: bool,
    pub sender: Option<SessionSender>,
    /// its turn failed or was stopped: it stays until the user sends the queue or writes again
    pub held: bool,
    pub steering: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemoteControl {
    pub url: String,
    pub state: RemoteState,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromePicture {
    pub name: String,
    pub url: String,
    pub at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromeView {
    pub url: String,
    pub title: String,
    pub at: f64,
    pub picture: Option<ChromePicture>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CacheTotals {
    pub requests: u64,
    pub read: u64,
    pub write: u64,
    pub uncached: u64,
    pub output: u64,
    pub rebuilds: u64,
    pub rebuild_usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionCache {
    pub requests: Vec<CacheRequest>,
    pub totals: CacheTotals,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextFill {
    pub used: u64,
    pub max: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TurnResult {
    pub text: String,
    pub turn: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitOrigin {
    pub agent: WorkerCli,
    pub back_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PendingSwitch {
    pub to: WorkerCli,
    pub reason: SwitchReason,
}

/// Where a session is in its Claude Code conversations.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConversationPlace {
    pub conversation_id: Option<String>,
    pub fork_of: Option<String>,
    pub fork_at: Option<String>,
    pub resumable: bool,
    pub agents: Option<AgentsPlace>,
}

/// Where a session is with the agents it ran on besides Claude Code.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentsPlace {
    pub conversations: Option<BTreeMap<String, String>>,
    pub seen: Option<BTreeMap<String, u64>>,
    pub handoff: Option<Relayed>,
}

/// A rewind that can still be undone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rewound {
    pub cut: u64,
    pub place: ConversationPlace,
    pub checkpoint: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnswerVersion {
    pub from: u64,
    pub to: u64,
    pub model: String,
    pub place: ConversationPlace,
    /// its cut, while another one is shown
    pub cut: Option<u64>,
    pub checkpoint: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnswerVersions {
    pub shown: u64,
    pub list: Vec<AnswerVersion>,
}

/// A session, with all the server says of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Session {
    pub machine: Option<String>,
    pub r#ref: Option<String>,
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub model: String,
    pub active_model: String,
    pub fork_of: Option<String>,
    /// with `fork_of`: the message of that conversation it goes on from; none: its end
    pub fork_at: Option<String>,
    pub claude_version: Option<String>,
    pub compacting: Option<Compacting>,
    pub quiet_from: Option<u64>,
    pub effort: Option<Effort>,
    pub ultracode: bool,
    pub fast_mode: bool,
    pub fast_mode_blocked: Option<String>,
    pub permission_mode: PermissionMode,
    pub introduced_as: Option<String>,
    pub tags: Option<Vec<String>>,
    pub suggested_tag: Option<String>,
    pub title: Option<String>,
    pub title_draft: bool,
    pub named: bool,
    pub untrusted: bool,
    pub pending: Option<Vec<PendingItem>>,
    pub dismissed_pending: Option<Vec<String>>,
    pub git: Option<GitPending>,
    pub pull_requests: Option<Vec<PullRequestLink>>,
    /// what it was started for
    pub ticket: Option<Ticket>,
    pub repo: Option<CodeRepo>,
    pub first_message: Option<String>,
    pub manual: Option<Manual>,
    pub auto_tag: Option<String>,
    pub resting: bool,
    pub queued: Option<Vec<QueuedMessage>>,
    pub state: SessionState,
    pub state_since: f64,
    pub busy_since: Option<f64>,
    pub remote_session: Option<String>,
    pub created_at: f64,
    pub turns: u64,
    pub permissions: Vec<PermissionPrompt>,
    pub secrets: Option<Vec<String>>,
    pub inherited_secrets: Option<Vec<String>>,
    pub project: Option<String>,
    pub spawned: bool,
    pub spawned_by: Option<String>,
    pub from_run: bool,
    pub strict_modes: bool,
    pub rest_when_done: bool,
    pub hidden: bool,
    pub subagents: Vec<SubagentInfo>,
    pub workers: Option<Vec<WorkerInfo>>,
    pub background: Option<Vec<BackgroundTask>>,
    pub scheduled: Option<u64>,
    pub paused_until: Option<f64>,
    pub paused_crons: Option<u64>,
    pub command: String,
    pub last_message: String,
    pub last_words: Option<String>,
    pub result: Option<TurnResult>,
    pub error: Option<String>,
    pub turn_failed: bool,
    /// Claude refused its account's sign-in: it goes on once the account is signed in again
    pub signed_out: bool,
    pub resumable: bool,
    pub last_seq: u64,
    pub seen_seq: Option<u64>,
    /// the user marked it to read again
    pub unread: bool,
    pub conversation_id: Option<String>,
    pub context: Option<ContextFill>,
    pub agent_cost_usd: Option<f64>,
    pub cache: Option<SessionCache>,
    pub remote: Option<RemoteControl>,
    pub chrome: Option<ChromeView>,
    pub suggestion: Option<String>,
    pub accounts_browser: Option<AccountsBrowser>,
    pub account: Option<String>,
    pub provider: Option<WorkerCli>,
    pub provider_conversations: Option<BTreeMap<String, String>>,
    pub provider_seen: Option<BTreeMap<String, u64>>,
    pub provider_fork: Option<WorkerCli>,
    pub provider_models: Option<BTreeMap<String, String>>,
    pub provider_options: Option<BTreeMap<String, BTreeMap<String, String>>>,
    pub agent_options: Option<Vec<WorkerOption>>,
    pub commands: Option<Vec<SlashCommand>>,
    pub limit_origin: Option<LimitOrigin>,
    pub agent_limits: Option<BTreeMap<String, f64>>,
    pub pending_handoff: Option<Relayed>,
    pub pending_switch: Option<PendingSwitch>,
    pub account_chosen: bool,
    pub worktree: Option<WorktreeInfo>,
    /// the oldest of its checkpoints still kept; none when it has none
    pub checkpoint_from: Option<u64>,
    /// the conversations a rewind or another answer left behind
    pub left_conversations: Option<Vec<String>>,
    /// it went back before a message and has not worked since: what undoing it brings back
    pub rewound: Option<Rewound>,
    /// the versions of its last answer, once it was asked again
    pub versions: Option<AnswerVersions>,
    pub always_allowed: Option<Vec<String>>,
    pub steers: bool,
    pub checkout: Option<String>,
    pub told_place: Option<String>,
    /// it went back without its files, or was forked: its next message says the files moved on
    pub files_moved_on: bool,
    pub told_shared_browser: bool,
    pub told_chrome: bool,
    pub told_secrets: bool,
    pub told_workers: bool,
    pub told_mods: bool,
    pub trigger: Option<TriggerTag>,
    pub team: Option<TeamTag>,
    pub agent: Option<String>,
    pub run_end: Option<RunEnd>,
    pub role: Option<String>,
    pub allowed_tools: Option<Vec<String>>,
    pub restrict: Option<TriggerRestrict>,
}

/// A side question and its answer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AsideExchange {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Aside {
    pub question: String,
    pub answer: String,
    pub state: AsideState,
    pub earlier: Option<Vec<AsideExchange>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrewMember {
    pub name: String,
    #[serde(rename = "self")]
    pub own: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub role: String,
    pub prompt: String,
    pub model: String,
    pub effort: Effort,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryAgent {
    #[serde(flatten)]
    pub agent: Agent,
    pub preset: bool,
    pub modified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchSpot {
    pub text: String,
    pub start: u64,
    pub length: u64,
}

/// A Claude Code conversation on disk, to go on with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub updated_at: f64,
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    pub archived: Option<bool>,
    pub r#match: Option<MatchSpot>,
    pub cwd: Option<String>,
    pub provider: Option<WorkerCli>,
}

/// What a folder would run of its own with a session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderCode {
    pub hooks: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub settings: Vec<String>,
    pub instructions: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchHit {
    pub session_id: String,
    pub seq: u64,
    pub at: f64,
    pub who: SearchAuthor,
    pub snippet: String,
    pub start: u64,
    pub length: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RootSuggestion {
    pub path: String,
    pub projects: i64,
}

/// Another coding app of this computer, and what it holds that Snowkite can take.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtherApp {
    pub id: String,
    pub name: String,
    pub projects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<OtherTheme>,
}

/// A theme of VS Code: its name, and its file as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OtherTheme {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationCounts {
    pub claude: u64,
    pub codex: u64,
}

/// A note the agents of a project share: its file, what the index says of it, and who wrote it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryNote {
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// "claude" or another agent
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub at: f64,
}

/// The projects that hold notes, by their folders, and those of one of them, the latest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryList {
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub notes: Vec<MemoryNote>,
}

/// What a note says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryText {
    pub project: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogEntry {
    pub at: f64,
    pub level: LogLevel,
    pub source: LogSource,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaceWait {
    pub title: String,
    pub since: f64,
}
