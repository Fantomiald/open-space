//! The other computers this one drives (`shared/machines.ts`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{BrowserState, ClaudeInfo, DeviceScope, ModelChoice, Preferences, Quota, Secret, Session, SlashCommand, WorkerDetails, WorkerSignIn};

words!(MachineState { Connecting = "connecting", Online = "online", Offline = "offline", Older = "older", Newer = "newer", Revoked = "revoked" });

/// A machine, with the last sessions known of it when `hello` tells it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub state: MachineState,
    pub version: Option<String>,
    pub seen_at: Option<f64>,
    pub sessions: Vec<Session>,
}

/// A link being made: `code` is the 6 digits to compare.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineLinking {
    pub code: Option<Secret>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MachineScope {
    pub scope: DeviceScope,
}

/// What a machine says of itself at each connection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MachineHello {
    pub models: Vec<ModelChoice>,
    pub commands: Vec<SlashCommand>,
    pub folder_commands: BTreeMap<String, Vec<SlashCommand>>,
    pub roots: Vec<String>,
    pub quota: Option<Quota>,
    pub claude: ClaudeInfo,
    pub preferences: Box<Preferences>,
    pub worker_status: Option<BTreeMap<String, WorkerSignIn>>,
    pub worker_details: Option<BTreeMap<String, WorkerDetails>>,
    pub needs_node: Option<Vec<String>>,
    pub browser_available: bool,
    pub browsers: BTreeMap<String, BrowserState>,
    pub device: MachineScope,
}
