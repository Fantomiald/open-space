//! Accounts, usage, keys, logs and notices: what the server says of the accounts, the vault, the costs and its own log
//! (the half of `src/state/sessions.ts` the store does not keep), and the logic of the places that show them.

pub mod agents;
pub mod catalog;
pub mod keys;
pub mod logs;
pub mod notices;
pub mod setup;
pub mod spend;
pub mod star;
pub mod usage;
pub mod whats_new;
pub mod windows;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde_json::json;

use super::Effects;
use crate::help::format::Locale;
use crate::protocol::{AccountInfo, AgentProgram, ClaudeAccount, ClaudeUpdate, CostReport, KeysState, LogEntry, LogLevel, MemoryList, MemoryText, Message, WorkerCli};
use crate::rules::js::alphabetical;
use crate::words;

/// The most lines the server keeps, and Settings > Logs shows (`MAX_SERVER_LOG`, shared/protocol.ts).
pub const MAX_SERVER_LOG: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    Accounts,
    /// the account of this computer, its `claude update`, its programs and their updates
    Claude,
    Keys,
    Costs,
    Logs,
    /// the notes the agents share
    Memory,
    /// what the one opened says
    MemoryNote,
}

/// What this computer has: git, and the agents' programs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Setup {
    pub git: Option<String>,
    pub agents: BTreeMap<WorkerCli, AgentProgram>,
}

#[derive(Default)]
pub struct Accounts {
    accounts: Vec<AccountInfo>,
    claude: Option<ClaudeAccount>,
    claude_update: Option<ClaudeUpdate>,
    setup: Option<Setup>,
    agent_updates: BTreeMap<WorkerCli, ClaudeUpdate>,
    keys: Option<KeysState>,
    /// none until Settings > Memory asked for them
    memory: Option<MemoryList>,
    memory_note: Option<MemoryText>,
    costs: Option<CostReport>,
    /// the toasts this window raised itself: in memory only
    toasts: Vec<LogEntry>,
    /// none until Settings > Logs asked for them
    server_logs: Option<Vec<LogEntry>>,
}

/// Keeps what was said, and says so when it is news.
fn keep<T: PartialEq + Clone>(kept: &mut T, said: &T, change: Change, effects: &mut Effects) {
    if kept != said {
        kept.clone_from(said);
        effects.changed(change);
    }
}

impl Accounts {
    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { .. } => {
                // the server that was updating may be gone: one still at it says so once it is done
                let under_way = |update: &ClaudeUpdate| *update == ClaudeUpdate::Checking;
                let before = self.agent_updates.len();
                self.agent_updates.retain(|_, update| !under_way(update));
                if self.claude_update.take_if(|update| under_way(update)).is_some() || self.agent_updates.len() != before {
                    effects.changed(Change::Claude);
                }
            }
            Message::Accounts { accounts } => keep(&mut self.accounts, accounts, Change::Accounts, effects),
            Message::ClaudeAccount { account } => keep(&mut self.claude, &Some(account.clone()), Change::Claude, effects),
            Message::ClaudeUpdate { update } => keep(&mut self.claude_update, &Some(update.clone()), Change::Claude, effects),
            Message::Setup { git, agents } => {
                let said = Setup { git: git.clone(), agents: agents.clone().unwrap_or_default() };
                keep(&mut self.setup, &Some(said), Change::Claude, effects);
            }
            Message::AgentUpdate { cli, update } => {
                if let (ClaudeUpdate::Updated { version, .. }, Some(setup)) = (update, &mut self.setup) {
                    setup.agents.insert(cli.clone(), AgentProgram { version: Some(version.clone()), updates: true });
                }
                if self.agent_updates.insert(cli.clone(), update.clone()).as_ref() != Some(update) {
                    effects.changed(Change::Claude);
                }
            }
            Message::Keys { state } => keep(&mut self.keys, &Some(state.clone()), Change::Keys, effects),
            Message::Memory(said) => keep(&mut self.memory, &Some(said.clone()), Change::Memory, effects),
            Message::MemoryNote(said) => keep(&mut self.memory_note, &Some(said.clone()), Change::MemoryNote, effects),
            Message::Costs { report } => keep(&mut self.costs, &Some(report.clone()), Change::Costs, effects),
            Message::Logs { entries, cleared } => {
                if *cleared == Some(true) {
                    self.toasts.clear();
                }
                self.server_logs = Some(entries.clone());
                effects.changed(Change::Logs);
            }
            Message::LogEntry { entry } => {
                // before the list was asked for, the list it asks for will hold this line
                let Some(lines) = &mut self.server_logs else { return };
                lines.push(entry.clone());
                lines.drain(..lines.len().saturating_sub(MAX_SERVER_LOG));
                effects.changed(Change::Logs);
            }
            _ => {}
        }
    }

    pub fn accounts(&self) -> &[AccountInfo] {
        &self.accounts
    }

    pub fn claude(&self) -> Option<&ClaudeAccount> {
        self.claude.as_ref()
    }

    pub fn claude_update(&self) -> Option<&ClaudeUpdate> {
        self.claude_update.as_ref()
    }

    /// none until the server was asked (`CheckSetup`)
    pub fn setup(&self) -> Option<&Setup> {
        self.setup.as_ref()
    }

    pub fn agent_update(&self, cli: &str) -> Option<&ClaudeUpdate> {
        self.agent_updates.get(cli)
    }

    pub fn memory(&self) -> Option<&MemoryList> {
        self.memory.as_ref()
    }

    pub fn memory_note(&self) -> Option<&MemoryText> {
        self.memory_note.as_ref()
    }

    pub fn keys(&self) -> Option<&KeysState> {
        self.keys.as_ref()
    }

    pub fn costs(&self) -> Option<&CostReport> {
        self.costs.as_ref()
    }

    pub fn server_logs(&self) -> Option<&[LogEntry]> {
        self.server_logs.as_deref()
    }

    /// The lines of Settings > Logs, newest first.
    pub fn log_lines(&self) -> Vec<LogEntry> {
        logs::log_lines(&self.toasts, self.server_logs.as_deref().unwrap_or_default())
    }

    /// A toast this window raised itself, at `at`.
    pub fn keep_toast(&mut self, level: LogLevel, text: &str, at: f64, effects: &mut Effects) {
        self.toasts = logs::keep_toast(&self.toasts, level, text, at);
        effects.changed(Change::Logs);
    }

    /// Empties Settings > Logs. `live`: the server can be told; it cannot, nothing is cleared.
    pub fn clear_logs(&mut self, live: bool, effects: &mut Effects) {
        if !live {
            return;
        }
        effects.send.push(json!({ "t": "clearLogs" }));
        self.toasts.clear();
        self.server_logs = Some(Vec::new());
        effects.changed(Change::Logs);
    }
}

/// The language numbers are written in.
fn locale() -> Locale {
    if words::language() == "en" { Locale::En } else { Locale::Fr }
}
