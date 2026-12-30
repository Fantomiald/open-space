//! The Tools page (shared/tools.ts, tool-logos.ts) and the mods of the catalogue (shared/mods.ts `CatalogMod`,
//! `ModAnswer`). What each is for is in those files.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::*;

words! { enum ToolStatus { Checking = "checking", Connected = "connected", SignedOut = "signedOut", Failed = "failed" } }
words! { enum ToolProblem { TimedOut = "timedOut", Refused = "refused", NoSignIn = "noSignIn", NoTerminal = "noTerminal" } }
words! { enum ToolBusy { Login = "login", Logout = "logout" } }
words! { enum ToolServerKind { Remote = "remote", Local = "local" } }
words! {
    enum ConnectionProblem {
        TimedOut = "timedOut", Refused = "refused", Elsewhere = "elsewhere", UnknownApp = "unknownApp", KeyNeeded = "keyNeeded",
        Unreachable = "unreachable",
    }
}
words! { enum ConnectionWay { Key = "key", Command = "command" } }
words! { enum ConnectionDo { Login = "login", Cancel = "cancel", Remove = "remove" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolOnAccount {
    pub status: Option<ToolStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<ToolBusy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<ToolProblem>,
}

/// An MCP server as the page knows it: never its address, headers, arguments nor variables.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolServer {
    pub name: String,
    pub kind: ToolServerKind,
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keyed: bool,
    /// by account id
    pub accounts: Record<ToolOnAccount>,
}

/// The browser open on a sign-in, its address once known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionWaiting {
    pub link: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolConnection {
    pub id: String,
    pub label: String,
    pub status: ToolStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<ConnectionProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// none: signed in to in the browser
    #[serde(skip_serializing_if = "Option::is_none")]
    pub way: Option<ConnectionWay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<ConnectionWaiting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectedTool {
    pub name: String,
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    pub connections: Vec<ToolConnection>,
}

/// A server an agent of this computer has in its own settings, that every agent could have; `from`: "claude" or an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundServer {
    pub from: String,
    pub name: String,
    pub kind: ToolServerKind,
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolsState {
    pub servers: Vec<ToolServer>,
    pub connected: Vec<ConnectedTool>,
    pub working: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<FoundServer>,
}

words! { enum ModService { Jira = "jira", Linear = "linear", Sentry = "sentry", Github = "github", Gitlab = "gitlab" } }
words! { enum ModSort { Recent = "recent", Oldest = "oldest", Name = "name" } }

/// A text in each language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Translated {
    pub fr: String,
    pub en: String,
}

/// A variable a mod of the catalogue asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogEnvNeed {
    pub name: String,
    pub label: Translated,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
}

/// A mod Snowkite ships.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogMod {
    pub id: String,
    pub version: Num,
    pub name: Translated,
    pub description: Translated,
    pub icon: ModIcon,
    pub width: Num,
    pub height: Num,
    pub refresh: Num,
    pub connection: Option<ModService>,
    pub env: Vec<CatalogEnvNeed>,
}

words! { enum ModRefusal { Disconnected = "disconnected", Failed = "failed" } }

/// What the server answers a mod's call: `ok` says which of the other fields it carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModAnswer {
    pub ok: bool,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<ModRefusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<Value>>,
}
