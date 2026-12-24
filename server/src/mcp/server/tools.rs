//! The tools there are and who is given which. Their words and schemas come from tools.json, written by
//! scripts/convert-mcp-tools.ts from TOOLS of server/mcp.ts.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared::automation::triggers::{KEEP_SIGNED_IN, SWITCH_BROWSER, WITH_APPROVAL};
use shared::types::WorkerCli;

use crate::agents::specs::labels::agent_label;

/// Who calls: a session (its id), the external program, or a messenger's agent (its bot's id).
#[derive(Debug, Clone, PartialEq)]
pub enum Caller {
    Session(String),
    External,
    Messenger(String),
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Audience {
    Session,
    External,
    Messenger,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Needs {
    Workers,
    Images,
}

/// A tool as tools/list shows it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Shown {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub annotations: Value,
}

#[derive(Deserialize)]
struct Tool {
    #[serde(flatten)]
    shown: Shown,
    #[serde(rename = "for")]
    audiences: Vec<Audience>,
    needs: Option<Needs>,
}

#[derive(Deserialize)]
pub(super) struct FindTools {
    /// up to the names of the other tools
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    pub annotations: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Catalog {
    pub instructions: String,
    settings: Vec<String>,
    pub find_tools: FindTools,
    tools: Vec<Tool>,
}

pub(super) static CATALOG: LazyLock<Catalog> = LazyLock::new(|| serde_json::from_str(include_str!("tools.json")).expect("tools.json is written by scripts/convert-mcp-tools.ts"));

/// The settings the MCP server reads and changes: how the office looks and behaves, nothing about access or safety.
pub fn mcp_settings() -> &'static [String] {
    &CATALOG.settings
}

impl Tool {
    fn given_to(&self, caller: &Caller, workers: &[WorkerCli], images: &[WorkerCli]) -> bool {
        let audience = match caller {
            Caller::Session(_) => Audience::Session,
            Caller::External => Audience::External,
            Caller::Messenger(_) => Audience::Messenger,
        };
        let there = match self.needs {
            Some(Needs::Workers) => !workers.is_empty(),
            Some(Needs::Images) => !images.is_empty(),
            None => true,
        };
        self.audiences.contains(&audience) && there
    }

    /// delegate names the workers there are, and only those.
    fn described_for(&self, workers: &[WorkerCli]) -> Shown {
        let mut shown = self.shown.clone();
        if shown.name == "delegate" {
            let named: Vec<String> = workers.iter().map(|cli| format!("{} ({cli})", agent_label(cli))).collect();
            shown.description = format!("{} External agents available: {}.", shown.description, named.join(", "));
        }
        shown
    }
}

/// Whether the caller is given this tool.
pub(super) fn given(name: &str, caller: &Caller, workers: &[WorkerCli], images: &[WorkerCli]) -> bool {
    CATALOG.tools.iter().any(|tool| tool.shown.name == name && tool.given_to(caller, workers, images))
}

/// The tools a caller is given: a session never gets those that follow or answer the sessions, nor the worker tools without
/// a worker. A session on another agent than Claude (`on_agent`) has no switch_browser nor keep_signed_in: Claude Code
/// always asks the user before they run, by a rule of its settings that an agent does not read.
pub(super) fn shown_to(caller: &Caller, workers: &[WorkerCli], on_agent: bool, images: &[WorkerCli]) -> Vec<Shown> {
    CATALOG
        .tools
        .iter()
        .filter(|tool| tool.given_to(caller, workers, images) && !(on_agent && [SWITCH_BROWSER, KEEP_SIGNED_IN, WITH_APPROVAL].contains(&tool.shown.name.as_str())))
        .map(|tool| tool.described_for(workers))
        .collect()
}

/// [`shown_to`] as tools/list writes them.
pub fn tools_for(caller: &Caller, workers: &[WorkerCli], on_agent: bool, images: &[WorkerCli]) -> Vec<Value> {
    shown_to(caller, workers, on_agent, images).iter().map(|tool| serde_json::json!(tool)).collect()
}
