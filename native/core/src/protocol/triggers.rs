//! What starts a session on its own (`shared/triggers.ts`), and the scripts of triggers and pipelines
//! (`shared/scripts.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AccountsBrowser, Effort, KeyLink, Messenger, PermissionMode, Secret, WorkerCli, is_false};

pub use shared::types::{RunEnd, RunPlace, SpawnedPolicy, TriggerKind};
words!(RunSource { Cron = "cron", Webhook = "webhook", Manual = "manual", Agent = "agent", Test = "test", CatchUp = "catchUp" });
words!(RunOutcome { Started = "started", Queued = "queued", Seat = "seat", Script = "script", Cancelled = "cancelled", Skipped = "skipped", Failed = "failed", Missed = "missed" });

/// A command Snowkite runs itself, without the model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Script {
    pub command: String,
    pub minutes: u64,
    pub keys: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerScript {
    #[serde(flatten)]
    pub script: Script,
    pub cwd: String,
    #[serde(skip_serializing_if = "is_false")]
    pub only: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub give: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptOutcome {
    /// none when it did not exit by itself
    pub code: Option<i64>,
    pub ms: f64,
    pub output: String,
    #[serde(skip_serializing_if = "is_false")]
    pub timed_out: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub stopped: bool,
}

/// What a trigger's runs start without.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerRestrict {
    pub plugins: Vec<String>,
    pub mcp_servers: Vec<String>,
    pub claude_md: Vec<String>,
    pub skills: Vec<String>,
    pub auto_memory_off: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerInput {
    pub name: String,
    pub cwd: String,
    pub prompt: String,
    pub kind: TriggerKind,
    pub cron: String,
    pub enabled: bool,
    pub role: String,
    pub model: String,
    pub effort: Effort,
    pub permission_mode: PermissionMode,
    pub remote: bool,
    /// the empty word: the setting's
    pub browser: AccountsBrowser,
    pub account: String,
    pub allowed_tools: Vec<String>,
    pub may_start: Vec<String>,
    pub launch_choices: bool,
    pub team: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_once: Option<u64>,
    /// none: a new session in the folder
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_in: Option<RunPlace>,
    pub messengers: Vec<String>,
    pub notify_done: bool,
    pub max_cost: f64,
    pub max_minutes: u64,
    pub catch_up: bool,
    pub once: bool,
    pub spawned: SpawnedPolicy,
    pub restrict: TriggerRestrict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<TriggerScript>,
}

/// A trigger as kept: for a webhook, its token is what lets a call in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trigger {
    #[serde(flatten)]
    pub input: TriggerInput,
    pub id: String,
    pub token: Secret,
    pub created_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerRun {
    pub id: String,
    pub trigger_id: String,
    pub at: f64,
    pub source: RunSource,
    pub outcome: RunOutcome,
    pub session_id: Option<String>,
    pub error: Option<String>,
    pub end: Option<RunEnd>,
    pub told: Option<bool>,
    pub places: Option<u64>,
    pub script: Option<ScriptOutcome>,
    pub times: Option<u64>,
}

/// Who changed or deleted a trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TriggerAuthor {
    Session {
        #[serde(default)]
        name: String,
    },
    Messenger {
        #[serde(default)]
        name: String,
    },
    External,
    Page,
    Restore,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TriggerVersion {
    /// when it was replaced, ms: what a restore names it by
    pub at: u64,
    pub by: TriggerAuthor,
    #[serde(default)]
    pub input: TriggerInput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeletedTrigger {
    pub at: u64,
    pub by: TriggerAuthor,
    #[serde(default)]
    pub trigger: Trigger,
}

/// What a session started by a trigger keeps of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerTag {
    pub id: String,
    pub name: String,
    pub role: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggersState {
    pub triggers: Vec<Trigger>,
    pub runs: Vec<TriggerRun>,
    pub messengers: Vec<Messenger>,
    /// the names of each trigger's keys
    pub keys: BTreeMap<String, Vec<String>>,
    /// the saved keys linked to each trigger, by trigger id
    pub links: BTreeMap<String, Vec<KeyLink>>,
    /// the project of each trigger, whose saved keys it may be linked to; empty without a vault
    pub projects: BTreeMap<String, String>,
    pub hook_base: String,
    pub hooks_port: Option<u64>,
    /// the MCP address another program uses, with its key
    pub external_mcp: Option<Secret>,
    pub history: BTreeMap<String, Vec<TriggerVersion>>,
    pub deleted: Vec<DeletedTrigger>,
}
