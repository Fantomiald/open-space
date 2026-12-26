//! The tools of the Tools page, as the server tells them (`shared/tools.ts`). The catalogue and its rules are in
//! [`crate::rules::tools`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{LoginStep, Secret};

words!(
    /// What `claude mcp get` says of a server on one account.
    ToolStatus { Checking = "checking", Connected = "connected", SignedOut = "signedOut", Failed = "failed" }
);
words!(ToolProblem { TimedOut = "timedOut", Refused = "refused", NoSignIn = "noSignIn", NoTerminal = "noTerminal" });
words!(ToolKind { Remote = "remote", Local = "local" });
words!(ConnectionProblem { TimedOut = "timedOut", Refused = "refused", Elsewhere = "elsewhere", UnknownApp = "unknownApp", KeyNeeded = "keyNeeded", Unreachable = "unreachable" });
words!(ConnectionDo { Login = "login", Cancel = "cancel", Remove = "remove" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolOnAccount {
    pub status: Option<ToolStatus>,
    pub busy: Option<LoginStep>,
    pub problem: Option<ToolProblem>,
}

/// An MCP server: never its address, headers, arguments nor variables, which may hold keys.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolServer {
    pub name: String,
    pub kind: ToolKind,
    /// the tool of the catalogue it is, none for one of the user's own
    pub tool: Option<String>,
    /// the shipped logo it was recognised by
    pub logo: Option<String>,
    /// it carries a key of its own: there is nothing to sign in to
    pub keyed: bool,
    /// by account id, the main one included
    pub accounts: BTreeMap<String, ToolOnAccount>,
}

/// The browser open on a sign-in, its address once known.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolWaiting {
    pub link: Option<Secret>,
}

/// One sign-in to a tool.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolConnection {
    pub id: String,
    /// the name the user gave it, empty until then
    pub label: String,
    pub status: ToolStatus,
    pub problem: Option<ConnectionProblem>,
    pub place: Option<String>,
    pub waiting: Option<ToolWaiting>,
}

/// A tool the app holds the sign-ins of, every agent's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectedTool {
    pub name: String,
    pub tool: Option<String>,
    pub logo: Option<String>,
    pub connections: Vec<ToolConnection>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsState {
    pub servers: Vec<ToolServer>,
    pub connected: Vec<ConnectedTool>,
    /// the names Claude Code is adding or removing right now
    pub working: Vec<String>,
}
