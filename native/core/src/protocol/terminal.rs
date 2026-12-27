//! The terminals and the editors (`shared/terminal.ts`).

use serde::{Deserialize, Serialize};

words!(TerminalKind { Cmd = "cmd", Powershell = "powershell", GitBash = "git-bash" });
words!(TerminalMode { External = "external", Internal = "internal" });
words!(EditorKind { Vscode = "vscode", Cursor = "cursor", Zed = "zed" });
words!(OpenTarget { Folder = "folder", Vscode = "vscode", Cursor = "cursor", Zed = "zed" });
words!(ShellFamily { Cmd = "cmd", Powershell = "powershell", Posix = "posix" });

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
}
