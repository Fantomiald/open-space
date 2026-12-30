//! The terminals and the editors (`shared/terminal.ts`).

use serde::{Deserialize, Serialize};

pub use shared::types::{EditorKind, OpenTarget, ShellFamily, TerminalKind, TerminalMode};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalChoice {
    pub id: TerminalKind,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorChoice {
    pub id: EditorKind,
    pub name: String,
}

/// One shell of the integrated terminal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TerminalTab {
    pub id: String,
    pub session_id: String,
    pub title: String,
    pub exit_code: Option<i64>,
    pub shell: Option<ShellFamily>,
    /// the project's command it runs, by its name
    pub run: Option<String>,
}

/// A command a project offers to run in a terminal tab.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectCommand {
    pub name: String,
    pub command: String,
}

/// A server a session's own programs listen with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DevServer {
    pub session_id: String,
    pub port: u16,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}
