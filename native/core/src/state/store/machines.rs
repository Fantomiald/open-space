//! The computers: what each offers its sessions (`Home`), and the machines this one drives (`src/state/machines.ts`).
//! A machine's settings, models and folders are kept apart from this computer's, and a folder of a machine never
//! stands for the folder of the same path here.

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{
    ClaudeInfo, DeviceScope, Machine as Listed, MachineHello, MachineState, Message, ModelChoice, Preferences, Quota, SlashCommand, WorkerDetails, WorkerSignIn,
};

/// What one computer offers its sessions.
#[derive(Debug, Default)]
pub struct Home {
    pub models: Vec<ModelChoice>,
    pub commands: Vec<SlashCommand>,
    /// by [`place_of`]
    pub folder_commands: BTreeMap<String, Vec<SlashCommand>>,
    pub roots: Vec<String>,
    pub directories: Vec<String>,
    pub browser_available: bool,
    pub worker_status: BTreeMap<String, WorkerSignIn>,
    pub worker_details: BTreeMap<String, WorkerDetails>,
    /// the agents, and 'browser', that cannot run on it for want of Node
    pub needs_node: Vec<String>,
    pub claude: Option<ClaudeInfo>,
    pub quota: Option<Quota>,
    pub preferences: Option<Box<Preferences>>,
}

impl Home {
    /// An agent that is installed there and cannot run for want of Node.
    pub fn lacks_node(&self, cli: &str) -> bool {
        !self.worker_status.contains_key(cli) && self.needs_node.iter().any(|each| each == cli)
    }
}

/// A machine: as listed, what it said of itself, and what it lets this computer do.
#[derive(Debug, Default)]
pub struct Machine {
    /// its sessions are with the others
    pub listed: Listed,
    pub home: Home,
    pub scope: Option<DeviceScope>,
    /// set once it spoke on the connection open now; no two times share a number
    pub heard: Option<u64>,
}

impl Machine {
    /// Nothing of it is shown: its Snowkite does not speak what this one does, or it no longer knows this computer.
    pub fn shut(&self) -> bool {
        matches!(self.listed.state, MachineState::Older | MachineState::Newer | MachineState::Revoked)
    }
}

/// A folder as it is keyed here: its path on this computer, under its machine's id on one.
pub fn place_of(machine: Option<&str>, cwd: &str) -> String {
    match machine {
        Some(machine) => format!("{machine}:{cwd}"),
        None => cwd.to_owned(),
    }
}

/// The machine a message of the server is about, none for this computer.
pub fn told_by(message: &Message) -> Option<&str> {
    match message {
        Message::WorkerStatus { machine, .. }
        | Message::LimitQuestions { machine, .. }
        | Message::TrustNeeded { machine, .. }
        | Message::Preferences { machine, .. }
        | Message::TerminalTabs { machine, .. }
        | Message::TerminalOpened { machine, .. }
        | Message::DevServers { machine, .. }
        | Message::Conversations { machine, .. }
        | Message::FolderInfo { machine, .. }
        | Message::StartPoints { machine, .. }
        | Message::Branches { machine, .. }
        | Message::Commands { machine, .. }
        | Message::FolderCommands { machine, .. }
        | Message::Models { machine, .. }
        | Message::Directories { machine, .. }
        | Message::Claude { machine, .. }
        | Message::Quota { machine, .. }
        | Message::Paths { machine, .. }
        | Message::Toast { machine, .. } => machine.as_deref(),
        _ => None,
    }
}

impl Home {
    /// What a machine says of itself at each connection.
    pub(super) fn greeted(&mut self, machine: &str, hello: &MachineHello) {
        *self = Self {
            models: hello.models.clone(),
            commands: hello.commands.clone(),
            folder_commands: hello.folder_commands.iter().map(|(cwd, commands)| (place_of(Some(machine), cwd), commands.clone())).collect(),
            roots: hello.roots.clone(),
            directories: vec![],
            browser_available: hello.browser_available,
            worker_status: hello.worker_status.clone().unwrap_or_default(),
            worker_details: hello.worker_details.clone().unwrap_or_default(),
            needs_node: hello.needs_node.clone().unwrap_or_default(),
            claude: Some(hello.claude.clone()),
            quota: hello.quota.clone(),
            preferences: Some(hello.preferences.clone()),
        };
    }

    /// What a computer says of itself in a message of its own, and what that changes; none for anything else.
    pub(super) fn said(&mut self, message: &Message, machine: Option<&str>) -> Option<Change> {
        Some(match message {
            Message::Commands { commands, .. } => {
                self.commands.clone_from(commands);
                Change::Commands
            }
            Message::FolderCommands { cwd, commands, .. } => {
                self.folder_commands.insert(place_of(machine, cwd), commands.clone());
                Change::Commands
            }
            Message::Models { models, .. } => {
                self.models.clone_from(models);
                Change::Models
            }
            Message::Directories { directories, .. } => {
                self.directories.clone_from(directories);
                Change::Folders
            }
            Message::Claude { claude, .. } => {
                self.claude = Some(claude.clone());
                Change::Claude
            }
            Message::Quota { quota, .. } if &self.quota != quota => {
                self.quota.clone_from(quota);
                Change::Usage
            }
            Message::WorkerStatus { workers, details, needs_node, .. } => {
                let details = details.as_ref().unwrap_or(&self.worker_details);
                let needs_node = needs_node.as_ref().unwrap_or(&self.needs_node);
                if (&self.worker_status, &self.worker_details, &self.needs_node) == (workers, details, needs_node) {
                    return None;
                }
                self.needs_node = needs_node.clone();
                self.worker_details = details.clone();
                self.worker_status.clone_from(workers);
                Change::Usage
            }
            _ => return None,
        })
    }
}
