//! Claude's models and commands, and the agents besides it (`shared/providers.ts`, `shared/agent-options.ts`).

use serde::{Deserialize, Serialize};

use super::{Effort, Secret, WorkerCli};

pub use shared::types::{LimitDirection, WorkerSignIn};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerOptionValue {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerOption {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub current: String,
    pub values: Vec<WorkerOptionValue>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerModel {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerLimit {
    pub percent: f64,
    pub window_minutes: f64,
    pub resets_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerDetails {
    pub models: Vec<WorkerModel>,
    pub limits: Vec<WorkerLimit>,
    pub plan: Option<String>,
    pub options: Option<Vec<WorkerOption>>,
    /// what signs in to another account of an agent, in a terminal
    #[serde(rename = "signIn")]
    pub sign_in: Option<String>,
}

/// An agent the user added: its launch line may hold a key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddedAgent {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Secret>,
    pub on: bool,
    pub model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SlashCommand {
    pub name: String,
    pub description: Option<String>,
    pub argument_hint: Option<String>,
    pub aliases: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelChoice {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub efforts: Vec<Effort>,
    pub fast: Option<bool>,
}

/// One question for every session the same usage limit stopped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitQuestion {
    pub id: String,
    pub account: String,
    pub direction: LimitDirection,
    pub resets_at: Option<f64>,
    pub sessions: Vec<String>,
    pub answer: Option<String>,
    pub agent: Option<WorkerCli>,
}
