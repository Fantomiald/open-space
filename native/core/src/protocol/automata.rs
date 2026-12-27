//! The runs of another program the server watches (`shared/automata.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

words!(RunStatus { Running = "running", Done = "done", Failed = "failed", Interrupted = "interrupted" });
words!(AutomataFolder { Off = "off", Missing = "missing", Ok = "ok" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomatonRun {
    pub id: String,
    pub session_id: String,
    pub cwd: String,
    pub status: RunStatus,
    pub pid: Option<u64>,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub role: String,
    pub task: String,
}

/// A role of Claude Code.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentRole {
    pub name: String,
    pub description: String,
    pub model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomatonAgent {
    pub id: String,
    pub role: String,
    pub task: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomataState {
    pub folder: AutomataFolder,
    pub running: Vec<AutomatonRun>,
    pub recent: Vec<AutomatonRun>,
    pub roles: Vec<AgentRole>,
    pub agents: BTreeMap<String, Vec<AutomatonAgent>>,
}
