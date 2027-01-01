//! Pipelines, triggers, scripts and the runs of other programs (shared/teams.ts, triggers.ts, scripts.ts, automata.ts,
//! cron.ts). What each field is for is in those files.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::*;

// ── Pipelines ───────────────────────────────────────────────────────────────

words! { enum KoPolicy { Halt = "halt", Lead = "lead", Continue = "continue" } }
words! { enum WaitKind { You = "you", PullRequest = "pullRequest", Delay = "delay", Lead = "lead" } }
words! { enum PullRequestEvent { Opened = "opened", ChecksPassed = "checksPassed", Approved = "approved", Merged = "merged" } }
words! { enum Finish { Turn = "turn", Verdict = "verdict" } }
words! { enum LateAction { Notify = "notify", Halt = "halt" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TeamWait {
    You {
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Lead {
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Delay {
        minutes: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    PullRequest {
        event: PullRequestEvent,
        from: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        all: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        repo: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamLimit {
    pub minutes: Num,
    pub action: LateAction,
}

/// What lets a member add agents to the crew of its run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamRecruit {
    pub max: Num,
    pub models: Vec<String>,
    /// the library's agent each of them is
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamSpot {
    pub x: Num,
    pub y: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamLead {
    pub name: String,
    pub prompt: String,
    pub model: String,
    pub effort: OrEmpty<Effort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restrict: Option<TriggerRestrict>,
    /// the agent it works on, or "claude"; absent: the user's default agent
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamMember {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub job: String,
    pub command: String,
    pub prompt: String,
    pub model: String,
    pub effort: OrEmpty<Effort>,
    pub after: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_any: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<TeamWait>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_ko: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_ko: Option<KoPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<TeamLimit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<Script>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restrict: Option<TriggerRestrict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recruit: Option<TeamRecruit>,
    /// the member that added it, in a run's crew only
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recruited_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamInput {
    pub name: String,
    pub note: String,
    pub cwd: String,
    pub permission_mode: PermissionMode,
    pub lead: TeamLead,
    pub members: Vec<TeamMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_start: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawned: Option<SpawnedPolicy>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    #[serde(flatten)]
    pub input: TeamInput,
    pub id: String,
    pub created_at: Num,
}

words! {
    enum MemberStep { Waiting = "waiting", Ready = "ready", Started = "started", Blocked = "blocked", Done = "done", Failed = "failed", Interrupted = "interrupted" }
}
words! { enum Verdict { Ok = "ok", Ko = "ko" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRunMember {
    pub member_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub step: MemberStep,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_back: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub takes_back: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<Vec<String>>,
    /// the same lines as when its turn before ended: the user already saw them
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_again: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_at: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub late: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nudged: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<ScriptOutcome>,
    /// the user goes on without it: its part is not done
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<bool>,
    /// the recruits its KO names
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redo: Option<Vec<String>>,
    /// how many times its KO sent recruits back
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kos: Option<Num>,
}

words! {
    enum PostKind {
        User = "user", Say = "say", Message = "message", Unlock = "unlock", Waits = "waits", Go = "go", Done = "done", Failed = "failed", Interrupted = "interrupted",
        Resumed = "resumed", Reopened = "reopened", SentBack = "sentBack", Returned = "returned", Declined = "declined", Blocked = "blocked", Cut = "cut",
        Halted = "halted", Continued = "continued", Ko = "ko", Event = "event", Late = "late", Seat = "seat", Recruited = "recruited", Skipped = "skipped",
    }
}

/// A line of a run's room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamPost {
    pub id: Num,
    pub at: Num,
    pub kind: PostKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<SentFile>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<ResultInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated: Option<GeneratedPicture>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PostPage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploads: Option<Vec<UploadedFile>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostPage {
    pub title: String,
    pub url: String,
    pub stored: Option<String>,
    pub bundle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchChoice {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<OrEmpty<Effort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamRunAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub role: String,
    pub prompt: String,
    pub skills: Vec<String>,
    pub model: String,
    pub effort: OrEmpty<Effort>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRunCrew {
    pub cwd: String,
    pub permission_mode: PermissionMode,
    pub language: Language,
    pub lead: TeamLead,
    pub members: Vec<TeamMember>,
    pub agents: Record<TeamRunAgent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRun {
    pub id: String,
    pub team_id: String,
    pub team_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_name: Option<String>,
    pub at: Num,
    pub task: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawned: Option<SpawnedPolicy>,
    pub members: Vec<TeamRunMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reopened: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub halted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crew: Option<TeamRunCrew>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feed: Option<Vec<TeamPost>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_due: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spoke: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chatter: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual: Option<Manual>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamTag {
    pub run_id: String,
    pub team_id: String,
    pub name: String,
    pub member: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamsState {
    pub teams: Vec<Team>,
    pub runs: Vec<TeamRun>,
}

words! {
    enum TeamError {
        Invalid = "invalid", Name = "name", Folder = "folder", Lead = "lead", Member = "member", After = "after", Cycle = "cycle", Model = "model",
        Effort = "effort", Mode = "mode", Command = "command", TooMany = "tooMany", Unknown = "unknown", Role = "role", Rules = "rules",
        Restrict = "restrict", Account = "account", Script = "script",
    }
}

// ── Triggers ────────────────────────────────────────────────────────────────

words! { enum TriggerKind { Cron = "cron", Webhook = "webhook" } }
words! { enum RunPlace { New = "new", Worktree = "worktree", Same = "same" } }
words! { enum SpawnedPolicy { Close = "close", Hide = "hide", Keep = "keep" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerInput {
    pub name: String,
    pub cwd: String,
    pub prompt: String,
    pub kind: TriggerKind,
    pub cron: String,
    pub enabled: bool,
    pub role: String,
    pub model: String,
    pub effort: OrEmpty<Effort>,
    pub permission_mode: PermissionMode,
    pub remote: bool,
    pub browser: OrEmpty<AccountsBrowser>,
    pub account: String,
    pub allowed_tools: Vec<String>,
    pub may_start: Vec<String>,
    pub launch_choices: bool,
    pub team: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_once: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_in: Option<RunPlace>,
    pub messengers: Vec<String>,
    pub notify_done: bool,
    pub max_cost: Num,
    pub max_minutes: Num,
    pub catch_up: bool,
    pub once: bool,
    pub spawned: SpawnedPolicy,
    pub restrict: TriggerRestrict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<TriggerScript>,
}

/// What a trigger's runs start without.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerRestrict {
    pub plugins: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub claude_md: Vec<String>,
    pub skills: Vec<String>,
    pub auto_memory_off: bool,
    /// Claude Code built-in tools they start without, by exact name; left out when there is none
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
}

impl TriggerRestrict {
    /// Whether it keeps its runs from acting, which only Claude Code honours.
    pub fn limits_tools(&self) -> bool {
        !self.tools.is_empty() || !self.mcp_servers.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trigger {
    #[serde(flatten)]
    pub input: TriggerInput,
    pub id: String,
    /// what its webhook address ends with
    pub token: Secret,
    pub created_at: Num,
}

/// `Omit<Trigger, 'token'>`: a deleted trigger as the page gets it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerWithoutToken {
    #[serde(flatten)]
    pub input: TriggerInput,
    pub id: String,
    pub created_at: Num,
}

words! { enum TriggerRunSource { Cron = "cron", Webhook = "webhook", Manual = "manual", Agent = "agent", Test = "test", CatchUp = "catchUp" } }
words! {
    enum TriggerRunOutcome {
        Started = "started", Queued = "queued", Seat = "seat", Script = "script", Cancelled = "cancelled", Skipped = "skipped", Failed = "failed", Missed = "missed",
    }
}
words! { enum RunEnd { Succeeded = "succeeded", Errored = "errored", Limited = "limited", Capped = "capped", Unfinished = "unfinished" } }

/// One firing of a trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerRun {
    pub id: String,
    pub trigger_id: String,
    pub at: Num,
    pub source: TriggerRunSource,
    pub outcome: TriggerRunOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<RunEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub places: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<ScriptOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<Num>,
}

/// Who changed or deleted a trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TriggerAuthor {
    Session { name: String },
    Messenger { name: String },
    External,
    Page,
    Restore,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerVersion {
    pub at: Num,
    pub by: TriggerAuthor,
    pub input: TriggerInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeletedTrigger {
    pub at: Num,
    pub by: TriggerAuthor,
    pub trigger: TriggerWithoutToken,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerTag {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggersState {
    pub triggers: Vec<Trigger>,
    pub runs: Vec<TriggerRun>,
    pub messengers: Vec<Messenger>,
    /// the names of each trigger's keys, by trigger id
    pub keys: Record<Vec<String>>,
    /// the saved keys linked to each trigger; always sent
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Record<Vec<KeyLink>>>,
    /// the project of each trigger, whose saved keys it may be linked to; always sent
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects: Option<Record<String>>,
    pub hook_base: String,
    pub hooks_port: Option<Num>,
    /// the MCP address of the other programs, with its key
    pub external_mcp: Option<Secret>,
    pub history: Record<Vec<TriggerVersion>>,
    pub deleted: Vec<DeletedTrigger>,
}

words! {
    enum AllowPreset { Read = "read", Edit = "edit", Test = "test", Commit = "commit", Push = "push", PullRequest = "pullRequest" }
}

/// What the start of one run may change of its trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunTune {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
}

words! {
    enum TriggerError {
        Invalid = "invalid", Name = "name", Folder = "folder", Prompt = "prompt", Cron = "cron", Role = "role", Model = "model", Effort = "effort", Mode = "mode",
        Rules = "rules", MayStart = "mayStart", Team = "team", Restrict = "restrict", OwnServer = "ownServer", Script = "script", Unknown = "unknown", TooMany = "tooMany",
    }
}

// ── Scripts ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Script {
    pub command: String,
    pub minutes: Num,
    /// the names of the saved keys it gets
    pub keys: Vec<String>,
}

/// A trigger's script, with its folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerScript {
    #[serde(flatten)]
    pub script: Script,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub give: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptOutcome {
    pub code: Option<Num>,
    pub ms: Num,
    pub output: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
}

words! { enum ScriptCondition { Go = "go", Nothing = "nothing", Error = "error" } }

// ── Cron, and the runs of other programs ────────────────────────────────────

/// The fields of a cron expression, each as the set of values it allows; `any_day` and `any_weekday`: it started with "*".
#[derive(Debug, Clone, PartialEq)]
pub struct Cron {
    pub minutes: BTreeSet<u8>,
    pub hours: BTreeSet<u8>,
    pub days: BTreeSet<u8>,
    pub months: BTreeSet<u8>,
    pub weekdays: BTreeSet<u8>,
    pub any_day: bool,
    pub any_weekday: bool,
}

words! { enum RunStatus { Running = "running", Done = "done", Failed = "failed", Interrupted = "interrupted" } }

/// A run of another program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomatonRun {
    pub id: String,
    pub session_id: String,
    pub cwd: String,
    pub status: RunStatus,
    pub pid: Option<Num>,
    pub started_at: Num,
    pub ended_at: Option<Num>,
    pub role: String,
    pub task: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRole {
    pub name: String,
    pub description: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomatonAgent {
    pub id: String,
    pub role: String,
    pub task: String,
}

words! { enum AutomataFolder { Off = "off", Missing = "missing", Ok = "ok" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomataState {
    pub folder: AutomataFolder,
    pub running: Vec<AutomatonRun>,
    pub recent: Vec<AutomatonRun>,
    pub roles: Vec<AgentRole>,
    pub agents: Record<Vec<AutomatonAgent>>,
}
