//! Claude Code and its accounts (`shared/protocol.ts`, `shared/api-accounts.ts`).

use serde::{Deserialize, Serialize};

use super::Quota;

words!(LoginStep { Login = "login", Logout = "logout" });
words!(AccountColor { Orange = "orange", Green = "green", Violet = "violet", Pink = "pink", Teal = "teal", Sand = "sand" });
words!(ApiProvider { Anthropic = "anthropic", Deepseek = "deepseek", Openrouter = "openrouter", Bedrock = "bedrock", Ollama = "ollama", Lmstudio = "lmstudio", Custom = "custom" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeInfo {
    pub found: bool,
    pub version: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeAccount {
    pub logged_in: bool,
    pub email: Option<String>,
    pub org: Option<String>,
    pub org_id: Option<String>,
    pub plan: Option<String>,
    pub via: Option<String>,
    pub signed_in_until: Option<String>,
    pub busy: Option<LoginStep>,
    pub failed: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiModels {
    pub opus: String,
    pub sonnet: String,
    pub haiku: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountApi {
    pub provider: ApiProvider,
    pub url: String,
    pub region: String,
    pub models: ApiModels,
    pub budget: f64,
}

/// An account the sessions can run on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountInfo {
    #[serde(flatten)]
    pub claude: ClaudeAccount,
    /// signed in as far as Claude Code knows, but Claude refused it
    pub expired: bool,
    pub id: String,
    pub name: String,
    pub quota: Option<Quota>,
    pub api: Option<AccountApi>,
    pub spent: Option<f64>,
    pub uncounted: Option<Vec<String>>,
    pub pinned_email: Option<String>,
    pub color: Option<AccountColor>,
}

impl AccountInfo {
    pub fn needs_sign_in(&self) -> bool {
        !self.claude.logged_in || self.expired
    }
}

/// Where the Mac app is with a new version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AppUpdate {
    Checking,
    UpToDate,
    Failed {
        #[serde(default)]
        text: String,
    },
    Downloading {
        #[serde(default)]
        version: String,
        #[serde(default)]
        percent: f64,
    },
    Ready {
        #[serde(default)]
        version: String,
    },
    #[serde(other)]
    Other,
}

/// An agent's program: its version when it says it, and whether Snowkite knows the command that updates it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentProgram {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub updates: bool,
}

/// Where `claude update`, or an agent's own update, is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ClaudeUpdate {
    Checking,
    UpToDate {
        #[serde(default)]
        version: String,
    },
    Updated {
        #[serde(default)]
        from: String,
        #[serde(default)]
        version: String,
    },
    Failed {
        #[serde(default)]
        text: String,
    },
    #[serde(other)]
    Other,
}
