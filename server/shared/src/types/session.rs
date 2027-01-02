//! A session as the server tells it, its accounts and agents, and the views of its panel (shared/protocol.ts).

use serde::{Deserialize, Serialize};

use super::*;

words! { enum PermissionMode { Auto = "auto", AcceptEdits = "acceptEdits", Manual = "manual", Plan = "plan" } }

words! { enum Effort { Low = "low", Medium = "medium", High = "high", Xhigh = "xhigh", Max = "max" } }

words! { enum SendWhen { Steer = "steer", Cut = "cut" } }
words! { enum PermissionDecision { Allow = "allow", Deny = "deny", Always = "always" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaudeInfo {
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

words! { enum LoginStep { Login = "login", Logout = "logout" } }

/// Who Claude Code is signed in as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeAccount {
    pub logged_in: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<LoginStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// A Claude account the sessions can run on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    #[serde(flatten)]
    pub account: ClaudeAccount,
    /// signed in as far as Claude Code knows, but Claude refused it
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub expired: bool,
    pub id: String,
    pub name: String,
    pub quota: Option<Quota>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<AccountApi>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spent: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uncounted: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<AccountColor>,
}

words! { enum AccountColor { Orange = "orange", Green = "green", Violet = "violet", Pink = "pink", Teal = "teal", Sand = "sand" } }

/// Where the Mac app is with a new version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AppUpdate {
    Checking,
    UpToDate,
    Failed { text: String },
    Downloading { version: String, percent: Num },
    Ready { version: String },
}

/// An agent's program: its version when it says it, and whether Snowkite knows the command that updates it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentProgram {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub updates: bool,
}

// ── Dictation (shared/dictation.ts) ─────────────────────────────────────────

words! { enum DictationProblem { Network = "network", Disk = "disk", Damaged = "damaged" } }

/// What `GET /dictation/model` answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DictationModel {
    Missing {
        total: Num,
        can_install: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        problem: Option<DictationProblem>,
    },
    Installing {
        total: Num,
        can_install: bool,
        received: Num,
    },
    Ready,
}

/// Where `claude update` run from the page is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ClaudeUpdate {
    Checking,
    UpToDate { version: String },
    Updated { from: String, version: String },
    Failed { text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub name: String,
    pub utilization: Num,
    pub resets_at: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quota {
    pub five_hour: Option<Num>,
    pub resets_at: Option<Num>,
    pub windows: Vec<QuotaWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<Num>,
}

/// A sub-agent at work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubagentInfo {
    pub id: String,
    pub name: String,
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

words! { enum WorkerKind { Review = "review", Task = "task", Image = "image" } }
words! {
    /// How the accounts of an agent are added: signed in apart, or each with a key.
    enum AccountKind { SignIn = "signIn", Key = "key" }
}
words! { enum WorkerSignIn { Ready = "ready", SignedOut = "signedOut" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerModel {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLimit {
    pub percent: Num,
    pub window_minutes: Num,
    pub resets_at: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerDetails {
    pub models: Vec<WorkerModel>,
    pub limits: Vec<WorkerLimit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<WorkerOption>>,
    /// what signs in to another account of an agent, in a terminal
    #[serde(rename = "signIn", skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<String>,
}

/// A helper another CLI runs for a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerInfo {
    pub id: String,
    pub name: String,
    pub worker: WorkerCli,
    pub kind: WorkerKind,
    pub since: Num,
}

words! { enum BackgroundKind { Shell = "shell", Monitor = "monitor" } }

/// A command left running in the background.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundTask {
    pub id: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<BackgroundKind>,
}

words! { enum AttentionKind { Permission = "permission", Question = "question", Finished = "finished", Error = "error" } }

/// What a folder would run of its own with a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCode {
    pub hooks: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub settings: Vec<String>,
    pub instructions: bool,
}

/// An agent's id, "claude", "wait", "stay" or `account:<id>`.
pub type LimitChoice = String;

words! { enum LimitDirection { Away = "away", Back = "back" } }

/// One question for every session the same usage limit stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitQuestion {
    pub id: String,
    pub account: String,
    pub direction: LimitDirection,
    pub resets_at: Option<Num>,
    pub sessions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<LimitChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<WorkerCli>,
}

/// Who handed a thread over, and from which event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    pub from: Provider,
    pub since: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSender {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Provider>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<Handoff>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_images: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender: Option<SessionSender>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steering: bool,
}

impl QueuedMessage {
    pub fn new(id: String, text: String) -> Self {
        Self {
            id,
            text,
            images: None,
            files: None,
            handoff: None,
            relay: None,
            quiet: false,
            kept_images: Vec::new(),
            kept_files: Vec::new(),
            sender: None,
            held: false,
            steering: false,
        }
    }
}

words! { enum ImageType { Png = "image/png", Jpeg = "image/jpeg", Gif = "image/gif", Webp = "image/webp" } }

/// A picture sent with a message, in base64.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageUpload {
    pub media_type: ImageType,
    pub data: String,
}

words! { enum FileStatus { Modified = "modified", Added = "added", Deleted = "deleted", Outside = "outside" } }

/// A file a session wrote, against the last commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: FileStatus,
    pub added: Num,
    pub removed: Num,
    pub patch: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionChanges {
    pub files: Vec<FileChange>,
    pub added: Num,
    pub removed: Num,
    pub touched: Num,
}

words! { enum BranchAction { Merge = "merge", Pr = "pr", Discard = "discard", Refresh = "refresh", Dismiss = "dismiss", Queue = "queue", LeaveQueue = "leaveQueue" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchStatus {
    pub ahead: Num,
    pub behind: Num,
    pub files: Num,
    pub dirty: Num,
    pub head: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<String>,
}

words! {
    /// What Snowkite does of a session in the queue of its repository and base.
    enum QueueStage { Waiting = "waiting", Preparing = "preparing", Rebasing = "rebasing", Checking = "checking", Landing = "landing", Fixing = "fixing" }
}
words! { enum QueueReturn { Conflict = "conflict", Red = "red" } }

/// Why a merge did not go through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MergeProblem {
    Dirty { count: Num },
    Behind,
    Overlap { count: Num },
    Elsewhere { folder: String },
    Git { text: String },
    Stopped,
    Conflict { files: Vec<String> },
    Red { code: Num, output: String },
    NoStart { code: Num, output: String },
    TimedOut { minutes: Num, output: String },
    NoCheck,
}

/// A merge under way, failed, or in the queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum MergeState {
    Asked {
        retried: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        then_off: bool,
    },
    Failed {
        problem: MergeProblem,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        then_off: bool,
        /// it came from the queue, where trying again takes it back
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        queued: bool,
    },
    Queued {
        stage: QueueStage,
        /// since when: its place
        at: Num,
        /// how many times it was sent back to its session, and why the last time
        #[serde(default, skip_serializing_if = "Option::is_none")]
        returns: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<QueueReturn>,
    },
}

/// A session working on a branch of its own, in a git worktree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub branch: String,
    pub base: String,
    pub root: String,
    pub main_root: String,
    pub home: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<BranchStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_pr: Option<bool>,
    /// the project has a check command, which the queue runs before it merges
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_check: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub borrowed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setting_up: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeState>,
}

/// A branch of a repository in the branches panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchRow {
    pub branch: String,
    pub folder: Option<String>,
    pub base: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    pub at: Num,
    pub head: String,
    pub ahead: Num,
    pub dirty: Num,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    pub merged: bool,
    pub claude: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_use: bool,
}

/// A branch the cleaning panel was told to remove, as the page saw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanedBranch {
    pub branch: String,
    pub folder: Option<String>,
    pub head: String,
    pub dirty: Num,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
}

/// What the launcher knows of a folder in a git repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderRepo {
    pub root: String,
    pub sub: String,
    pub branch: String,
    pub branches: Vec<String>,
    pub dirty: Num,
    pub merged: Num,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDefaults>,
}

/// What the new sessions of a project start on: the user's settings of it, then those its repository shares.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDefaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

/// A worktree a new session can take over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartWorktree {
    pub folder: String,
    pub branch: String,
}

/// An open pull request or issue of the repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartItem {
    pub number: Num,
    pub title: String,
    pub url: String,
    pub author: String,
}

/// What a new session can start from, besides the branches here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartPoints {
    pub worktrees: Vec<StartWorktree>,
    pub remote: Vec<String>,
    pub pulls: Vec<StartItem>,
    pub issues: Vec<StartItem>,
    /// the repository on its forge: "acme/web"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

words! { enum IsolateMode { Busy = "busy", Always = "always", Never = "never" } }

words! { enum SwitchReason { Limit = "limit", User = "user" } }

/// A switch of agent asked while it could not happen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingSwitch {
    pub to: Provider,
    pub reason: SwitchReason,
}

/// The agent a usage limit made a session leave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitOrigin {
    pub agent: Provider,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back_at: Option<Num>,
}

/// How full a conversation's context is, in tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextFill {
    pub used: Num,
    pub max: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionResult {
    pub text: String,
    pub turn: Num,
}

/// What of a session's (or a run's) tags and section the user set by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manual {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tags: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub section: bool,
    #[serde(flatten)]
    pub by_hand: TagsByHand,
}

/// Where a session is in its Claude Code conversations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationPlace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fork_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fork_at: Option<String>,
    pub resumable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<AgentsPlace>,
}

/// Where a session is with the agents it ran on besides Claude Code: their conversations, what each provider has seen of
/// the thread, and what is still to be told to the next one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentsPlace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversations: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<Record<Num>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Handoff>,
}

/// A rewind that can still be undone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rewound {
    pub cut: Num,
    pub place: ConversationPlace,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswerVersion {
    pub from: Num,
    pub to: Num,
    pub model: String,
    pub place: ConversationPlace,
    /// its cut, while another one is shown
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswerVersions {
    pub shown: Num,
    pub list: Vec<AnswerVersion>,
}

/// A session, as the server tells it and keeps it. What each field is for is in shared/protocol.ts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub model: String,
    pub active_model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fork_of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fork_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compacting: Option<Compacting>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_from: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode_blocked: Option<String>,
    pub permission_mode: PermissionMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub introduced_as: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title_draft: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub untrusted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Vec<PendingItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dismissed_pending: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<GitPending>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_requests: Option<Vec<PullRequestLink>>,
    /// what it was started for
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Ticket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<CodeRepo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual: Option<Manual>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resting: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queued: Option<Vec<QueuedMessage>>,
    pub state: SessionState,
    pub state_since: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy_since: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_session: Option<String>,
    pub created_at: Num,
    pub turns: Num,
    pub permissions: Vec<PermissionPrompt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherited_secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spawned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawned_by: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_run: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strict_modes: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rest_when_done: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    pub subagents: Vec<SubagentInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workers: Option<Vec<WorkerInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Vec<BackgroundTask>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_until: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_crons: Option<Num>,
    pub command: String,
    pub last_message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_words: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<SessionResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turn_failed: bool,
    pub resumable: bool,
    pub last_seq: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_seq: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextFill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_cost_usd: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache: Option<SessionCache>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteControl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chrome: Option<ChromeView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounts_browser: Option<AccountsBrowser>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_conversations: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_seen: Option<Record<Num>>,
    /// the agent whose conversation above is another session's, to be copied before anything is said in it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_fork: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_models: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<Record<Record<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_options: Option<Vec<WorkerOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<SlashCommand>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_origin: Option<LimitOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_limits: Option<Record<Num>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_handoff: Option<Handoff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_switch: Option<PendingSwitch>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub account_chosen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<WorktreeInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_place: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told_shared_browser: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told_chrome: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told_secrets: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told_workers: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub told_mods: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<TeamTag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_end: Option<RunEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub always_allowed: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steers: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restrict: Option<TriggerRestrict>,
    /// Claude refused its account's sign-in: it goes on once the account is signed in again
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub signed_out: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_from: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_conversations: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rewound: Option<Rewound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versions: Option<AnswerVersions>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub files_moved_on: bool,
}

words! { enum Compacting { Auto = "auto", Manual = "manual" } }

words! { enum CacheRebuildCause { Idle = "idle", Compact = "compact", Model = "model", Prefix = "prefix" } }

words! { enum CacheTtl { FiveMinutes = "5m", OneHour = "1h" } }

/// One API request of a session's own agent, in tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheRequest {
    pub at: Num,
    pub model: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    pub read: Num,
    pub write: Num,
    pub uncached: Num,
    pub output: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<CacheTtl>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<CacheRebuildCause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild_usd: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheTotals {
    pub requests: Num,
    pub read: Num,
    pub write: Num,
    pub uncached: Num,
    pub output: Num,
    pub rebuilds: Num,
    pub rebuild_usd: Num,
}

/// The prompt cache of a session's conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionCache {
    pub requests: Vec<CacheRequest>,
    pub totals: CacheTotals,
}

/// A line a session leaves pending.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingItem {
    pub id: String,
    pub text: String,
    pub since: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitPending {
    pub dirty: Num,
    pub unpushed: Num,
    pub no_upstream: bool,
    pub branch: String,
}

words! { enum RemoteState { Connecting = "connecting", Connected = "connected", Failed = "failed" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemoteControl {
    pub url: String,
    pub state: RemoteState,
}

words! { enum McpState { Connected = "connected", Pending = "pending", Failed = "failed", NeedsAuth = "needs-auth", Disabled = "disabled" } }
words! { enum McpSource { User = "user", Project = "project", Local = "local", Plugin = "plugin", Claudeai = "claudeai", Unsorted = "other" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub state: McpState,
    pub source: McpSource,
    pub transport: String,
    pub tools: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

words! { enum McpAction { Reconnect = "reconnect", Enable = "enable", Disable = "disable", Authenticate = "authenticate" } }

words! { enum ContextKind { Used = "used", Deferred = "deferred", Buffer = "buffer", Free = "free" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextCategory {
    pub name: String,
    pub tokens: Num,
    pub kind: ContextKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryFile {
    pub path: String,
    pub kind: String,
    pub tokens: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    pub model: String,
    pub used: Num,
    pub max: Num,
    pub categories: Vec<ContextCategory>,
    pub memory_files: Vec<MemoryFile>,
    pub auto_compact_at: Option<Num>,
}

words! { enum UsageLimitKind { Session = "session", Weekly = "weekly", WeeklyModel = "weeklyModel", Unsorted = "other" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimit {
    pub kind: UsageLimitKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub percent: Num,
    pub resets_at: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageShare {
    pub name: String,
    pub percent: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSession {
    pub cost_usd: Num,
    pub duration_ms: Num,
    pub api_ms: Num,
    pub lines_added: Num,
    pub lines_removed: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWeek {
    pub requests: Num,
    pub sessions: Num,
    pub skills: Vec<UsageShare>,
    pub agents: Vec<UsageShare>,
    pub mcp_servers: Vec<UsageShare>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageReport {
    pub plan: String,
    pub limits: Vec<UsageLimit>,
    pub session: UsageSession,
    pub week: Option<UsageWeek>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "camelCase")]
pub enum Inspection {
    Mcp { servers: Vec<McpServer> },
    Context { usage: ContextUsage },
    Usage { report: UsageReport },
}

words! { enum InspectView { Mcp = "mcp", Context = "context", Usage = "usage" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommand {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<String>>,
}

/// What the session's model panel changes: a field left out stays as it is, `''` is the default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<OrEmpty<Effort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Record<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub value: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub efforts: Vec<Effort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast: Option<bool>,
}

words! { enum Trust { Folder = "folder", Restricted = "restricted" } }
words! { enum Background { Pipeline = "pipeline", Automation = "automation", Dashboard = "dashboard" } }

/// On a branch of its own, from `base`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Isolate {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<Num>,
}

/// What a session is asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionOptions {
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<ImageUpload>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trust: Option<Trust>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<Isolate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_options: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Ticket>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextMatch {
    pub text: String,
    pub start: Num,
    pub length: Num,
}

/// A Claude Code conversation found on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub updated_at: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#match: Option<TextMatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrewMember {
    pub name: String,
    #[serde(rename = "self", skip_serializing_if = "Option::is_none")]
    pub is_self: Option<bool>,
}

words! { enum Forge { Github = "github", Gitlab = "gitlab", Gitea = "gitea" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeAccount {
    pub host: String,
    pub user: String,
}

/// What the server found of a forge's CLI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForgeStatus {
    pub forge: Forge,
    pub cli: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub accounts: Vec<ForgeAccount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

words! { enum PullRequestState { Open = "open", Draft = "draft", Merged = "merged", Closed = "closed" } }
words! { enum ChecksState { None = "none", Pending = "pending", Success = "success", Failure = "failure" } }
words! { enum ReviewState { Approved = "approved", ChangesRequested = "changes_requested", Commented = "commented", None = "none" } }

/// The ticket or the issue a session works on: `key` as its service writes it (PROJ-3, #157).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub key: String,
    pub title: String,
    pub url: String,
}

words! { enum WorkKind { Pull = "pull", Issue = "issue" } }
words! { enum WorkList { Review = "review", Mine = "mine", Issues = "issues" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkLabel {
    pub name: String,
    pub color: String,
}

/// A pull request or an issue that waits for the user on a forge, whatever its repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItem {
    pub forge: Forge,
    pub host: String,
    pub repo: String,
    pub number: Num,
    pub kind: WorkKind,
    pub lists: Vec<WorkList>,
    /// the issue is given to the user, not only opened by them
    pub assigned: bool,
    pub title: String,
    pub url: String,
    pub author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub state: PullRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    pub added: Num,
    pub removed: Num,
    pub files: Num,
    pub checks: ChecksState,
    pub review: ReviewState,
    pub conflicts: bool,
    /// the review comments not resolved yet
    pub threads: Num,
    pub comments: Num,
    pub labels: Vec<WorkLabel>,
    pub body: String,
    pub created_at: Num,
    pub updated_at: Num,
    /// where the repository is on this computer
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// A forge that could not be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkFailure {
    pub forge: Forge,
    pub host: String,
    pub why: String,
}

/// A pull request linked to a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestLink {
    pub forge: Forge,
    pub host: String,
    pub repo: String,
    pub number: Num,
    pub url: String,
    pub title: String,
    pub state: PullRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    pub checks: ChecksState,
    pub review: ReviewState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_at: Option<String>,
    /// it conflicts with its base; absent: not known
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<bool>,
    /// merged elsewhere first, its code is in main or master now
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shipped: Option<bool>,
    pub watched: bool,
    pub checked_at: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChromePicture {
    pub name: String,
    pub url: String,
    pub at: Num,
}

/// The page a session's agent last had in the user's own Chrome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChromeView {
    pub url: String,
    pub title: String,
    pub at: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<ChromePicture>,
}

words! { enum AccountsBrowser { Shared = "shared", Chrome = "chrome" } }

words! { enum SearchAuthor { User = "user", Agent = "agent", Peer = "peer" } }

/// A place of a thread where the search found its words.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub session_id: String,
    pub seq: Num,
    pub at: Num,
    pub who: SearchAuthor,
    pub snippet: String,
    pub start: Num,
    pub length: Num,
}

/// A note of the whiteboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteFile {
    pub name: String,
    pub mtime: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    #[serde(flatten)]
    pub file: NoteFile,
    pub text: String,
    pub version: String,
}

/// One line of a session's file explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub folder: bool,
}

words! { enum Unreadable { Binary = "binary", TooBig = "tooBig", Missing = "missing" } }

/// A file of a session's folder, opened in its explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFile {
    pub path: String,
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<Unreadable>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_utf8: bool,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileAction {
    NewFile { folder: String, name: String },
    NewFolder { folder: String, name: String },
    Rename { path: String, name: String },
    Delete { path: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoteMatch {
    pub name: String,
    pub count: Num,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RootSuggestion {
    pub path: String,
    pub projects: Num,
}

/// Another coding app of this computer, and what it holds that Snowkite can take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OtherApp {
    pub id: String,
    pub name: String,
    pub projects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<OtherTheme>,
}

/// A theme of VS Code: its name, and its file as it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OtherTheme {
    pub name: String,
    pub text: String,
}

/// How many conversations the agents have on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationCounts {
    pub claude: Num,
    pub codex: Num,
}

words! { enum LogLevel { Error = "error", Info = "info" } }
words! { enum LogSource { Server = "server", Toast = "toast" } }

/// A line of Settings > Logs, already redacted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub at: Num,
    pub level: LogLevel,
    pub source: LogSource,
    pub text: String,
}

words! {
    enum ComputerCommand {
        On = "on", Off = "off", Install = "install", Check = "check", AskScreen = "askScreen",
        AskAccessibility = "askAccessibility", OpenScreen = "openScreen", OpenAccessibility = "openAccessibility",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AsideExchange {
    pub question: String,
    pub answer: String,
}

words! { enum AsideState { Asking = "asking", Answered = "answered", Failed = "failed" } }

/// A side question and its answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aside {
    pub question: String,
    pub answer: String,
    pub state: AsideState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier: Option<Vec<AsideExchange>>,
}
