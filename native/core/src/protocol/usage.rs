//! What is spent and what is left: quotas, costs, the prompt cache, and the views of a session's /mcp, /context and
//! /usage (`shared/usage.ts`, `shared/protocol.ts`).

use serde::{Deserialize, Serialize};

words!(CacheTtl { FiveMinutes = "5m", OneHour = "1h" });
words!(CacheRebuild { Idle = "idle", Compact = "compact", Model = "model", Prefix = "prefix" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuotaWindow {
    pub name: String,
    pub utilization: f64,
    pub resets_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Quota {
    pub five_hour: Option<f64>,
    pub resets_at: Option<f64>,
    pub windows: Vec<QuotaWindow>,
    pub seen_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CacheRequest {
    pub at: f64,
    pub model: String,
    pub fast: bool,
    pub read: u64,
    pub write: u64,
    pub uncached: u64,
    pub output: u64,
    pub ttl: Option<CacheTtl>,
    pub rebuild: Option<CacheRebuild>,
    pub rebuild_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    #[serde(rename = "cacheWrite5m")]
    pub cache_write_5m: u64,
    #[serde(rename = "cacheWrite1h")]
    pub cache_write_1h: u64,
    #[serde(rename = "cacheRead")]
    pub cache_read: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelDay {
    pub day: String,
    pub model: String,
    pub fast: bool,
    pub tokens: Tokens,
    pub turns: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectDay {
    pub day: String,
    pub project: String,
    pub model: String,
    pub fast: bool,
    pub tokens: Tokens,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelHour {
    pub hour: f64,
    pub project: String,
    pub model: String,
    pub fast: bool,
    pub tokens: Tokens,
    pub turns: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveHour {
    pub day: String,
    pub hour: u64,
    pub minutes: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationSpan {
    pub id: String,
    pub project: String,
    pub start: f64,
    pub end: f64,
    pub minutes: f64,
    pub days: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RebuildDay {
    pub day: String,
    pub project: String,
    pub model: String,
    pub count: u64,
    pub usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentBucket {
    pub hour: f64,
    pub provider: String,
    pub model: String,
    pub project: String,
    pub turns: u64,
    pub tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostReport {
    pub generated_at: f64,
    pub scanning: bool,
    pub models: Vec<ModelDay>,
    pub projects: Vec<ProjectDay>,
    pub recent: Option<Vec<ModelHour>>,
    pub hours: Vec<ActiveHour>,
    pub conversations: Vec<ConversationSpan>,
    pub rebuilds: Option<Vec<RebuildDay>>,
    pub agents: Option<Vec<AgentBucket>>,
}

words!(McpState { Connected = "connected", Pending = "pending", Failed = "failed", NeedsAuth = "needs-auth", Disabled = "disabled" });
words!(McpSource { User = "user", Project = "project", Local = "local", Plugin = "plugin", Claudeai = "claudeai", Elsewhere = "other" });
words!(McpAction { Reconnect = "reconnect", Enable = "enable", Disable = "disable", Authenticate = "authenticate" });
words!(ContextKind { Used = "used", Deferred = "deferred", Buffer = "buffer", Free = "free" });
words!(LimitKind { Session = "session", Weekly = "weekly", WeeklyModel = "weeklyModel", Another = "other" });
words!(InspectView { Mcp = "mcp", Context = "context", Usage = "usage" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpServer {
    pub name: String,
    pub state: McpState,
    pub source: McpSource,
    pub transport: String,
    pub tools: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextCategory {
    pub name: String,
    pub tokens: u64,
    pub kind: ContextKind,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryFile {
    pub path: String,
    pub kind: String,
    pub tokens: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContextUsage {
    pub model: String,
    pub used: u64,
    pub max: u64,
    pub categories: Vec<ContextCategory>,
    pub memory_files: Vec<MemoryFile>,
    pub auto_compact_at: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UsageLimit {
    pub kind: LimitKind,
    pub model: Option<String>,
    pub percent: f64,
    pub resets_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageShare {
    pub name: String,
    pub percent: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionSpend {
    pub cost_usd: f64,
    pub duration_ms: f64,
    pub api_ms: f64,
    pub lines_added: u64,
    pub lines_removed: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WeekUse {
    pub requests: u64,
    pub sessions: u64,
    pub skills: Vec<UsageShare>,
    pub agents: Vec<UsageShare>,
    pub mcp_servers: Vec<UsageShare>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageReport {
    pub plan: String,
    pub limits: Vec<UsageLimit>,
    pub session: SessionSpend,
    pub week: Option<WeekUse>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "view", rename_all = "camelCase")]
pub enum Inspection {
    Mcp {
        #[serde(default)]
        servers: Vec<McpServer>,
    },
    Context {
        #[serde(default)]
        usage: ContextUsage,
    },
    Usage {
        #[serde(default)]
        report: UsageReport,
    },
    #[serde(other)]
    Other,
}
