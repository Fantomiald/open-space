//! The commands a session ran, read from Claude Code's transcripts: when, and in which folders.

use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::base::json::{self, as_array, as_string};
use crate::git::worktrees::code_repo::command_folders;

#[derive(Debug, Clone, PartialEq)]
pub struct ShellRun {
    pub folders: Vec<String>,
    pub from: f64,
    pub to: f64,
    pub commits: bool,
}

/// The commands started and not ended yet, by the id of their call.
pub type OpenRuns = HashMap<String, ShellRun>;

/// Adds what one line of a transcript says of its commands: one that starts goes in `open`, one that ends in `runs`.
pub fn read_shell_runs(line: &str, home: &str, open: &mut OpenRuns, runs: &mut Vec<ShellRun>) {
    static COMMITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bgit\b[^\n;&|]*\bcommit\b").expect("a valid pattern"));
    if !line.contains("\"tool_use\"") && (open.is_empty() || !line.contains("\"tool_result\"")) {
        return;
    }
    let Some(record) = json::parse(line) else { return };
    let Ok(at) = as_string(&record["timestamp"], "").parse::<jiff::Timestamp>() else { return };
    let at = at.as_millisecond() as f64;
    for block in as_array(&record["message"]["content"]) {
        let shell = matches!(as_string(&block["name"], ""), "Bash" | "PowerShell");
        if block["type"] == "tool_use" && shell && block["input"].is_object() {
            let (command, cwd) = (as_string(&block["input"]["command"], ""), as_string(&record["cwd"], ""));
            let mut folders = command_folders(command, home);
            folders.retain(|folder| folder != cwd);
            if Path::new(cwd).has_root() {
                folders.insert(0, cwd.to_owned());
            }
            let commits = COMMITS.is_match(command).unwrap_or(false);
            open.insert(as_string(&block["id"], "").to_owned(), ShellRun { folders, from: at, to: at, commits });
        }
        if block["type"] == "tool_result"
            && let Some(run) = open.remove(as_string(&block["tool_use_id"], ""))
        {
            runs.push(ShellRun { to: at, ..run });
        }
    }
}
