//! What another computer linked to this one (a device of kind `computer`) may do on the
//! WebSocket: an allow-list of its own, both ways, deny by default. It is asked before Settings > Devices
//! (`DevicePermissions`), full access included: those are for the phones. A linked computer works here as over SSH: the
//! sessions, their folders, files, branches and browser, and a terminal, a full shell of this computer's user. It never
//! gets this computer's devices, keys, accounts, settings to change, triggers, messengers, mods, notes, pipelines, logs,
//! updates, search or costs.

use std::borrow::Cow;
use std::rc::Rc;

use crate::devices::rules::DEFAULT_DEVICE_PERMISSIONS;
use shared::accounts::machines::named_machine;
use shared::types::{ClientMessage, DevicePermissions, DeviceScope, OwnMessage, PasteScope, ServerMessage};

use super::device_scope::{for_device, written};
use crate::base::json;

/// Who is at the other end of a WebSocket; `computer`: a linked device that is another computer, not a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    Master,
    Device { device_id: String, computer: bool },
}

const MESSAGES: &[&str] = &[
    "log",
    "presence",
    "seen",
    "unread",
    "create",
    "directories",
    "folderInfo",
    "startPoints",
    "conversations",
    "send",
    "answer",
    "reply",
    "secrets",
    "interrupt",
    "unqueue",
    "forgetAllowed",
    "sendNow",
    "resumeNow",
    "limitAnswer",
    "switchProvider",
    "aside",
    "asideClose",
    "stopTask",
    "stopWorker",
    "dismissPending",
    "dismissSuggestedTag",
    "pullRequest",
    "forgetSecrets",
    "rename",
    "tags",
    "tune",
    "rest",
    "wake",
    "close",
    "forget",
    "duplicate",
    "fork",
    "previewRewind",
    "rewind",
    "undoRewind",
    "retry",
    "showVersion",
    "changes",
    "branch",
    "branches",
    "cleanBranches",
    "git",
    "gitFiles",
    "gitAct",
    "pr",
    "prFiles",
    "prAct",
    "listFolder",
    "readFile",
    "writeFile",
    "fileAction",
    "findPaths",
    "searchText",
    "shell",
    "stopShell",
    "terminalOpen",
    "projectCommands",
    "stopServer",
    "terminalAttach",
    "terminalDetach",
    "terminalInput",
    "terminalResize",
    "terminalClose",
    "browser",
    "browserInput",
    "pointElement",
    "inspect",
    "unlinkMe",
];

/// Whether a linked computer may send this message (already parsed).
pub fn computer_may(message: &ClientMessage) -> bool {
    let sent = written(message);
    // a linked computer never reaches the machines of this one: no chains, no loops
    MESSAGES.iter().any(|&kind| sent["t"] == kind) && named_machine(&sent).is_none() && !overreaches(message)
}

/// Whether what a listed message carries takes it out of a linked computer's hands.
fn overreaches(message: &ClientMessage) -> bool {
    match message {
        // trusting the folder is its to say (a terminal gives as much); this computer's accounts and pipelines are not
        ClientMessage::Create { options, .. } => options.account.is_some() || options.background.is_some(),
        ClientMessage::LimitAnswer { choice, .. } => choice.starts_with("account:"),
        // keys typed for that one session: never a saved key of this computer handed over or approved, nor one written to
        // its vault
        ClientMessage::Secrets { entries, stored, always, .. } => {
            *always || stored.as_ref().is_some_and(|stored| !stored.is_empty()) || entries.iter().any(|entry| !matches!(entry.scope, None | Some(PasteScope::Session)))
        }
        _ => false,
    }
}

/// What its page is told it may send (hello.device.scope).
pub fn computer_scope() -> DeviceScope {
    DeviceScope { messages: MESSAGES.iter().map(|&kind| kind.to_owned()).collect(), preferences: Vec::new(), full: false }
}

enum Sees {
    Send,
    Redact,
    Deny,
}

/// What a linked computer gets of each message the server sends, decided for every type.
fn computer_sees(message: &OwnMessage) -> Sees {
    use OwnMessage as M;
    match message {
        M::Session { .. } | M::Forgotten { .. } | M::Ev { .. } | M::Aside { .. } | M::Partial { .. } | M::Log { .. } | M::Commands { .. } | M::FolderCommands { .. } => Sees::Send,
        M::Models { .. }
        | M::Directories { .. }
        | M::FolderInfo { .. }
        | M::StartPoints { .. }
        | M::TrustNeeded { .. }
        | M::Quota { .. }
        | M::Conversations { .. }
        | M::WorkerStatus { .. }
        | M::LimitQuestions { .. }
        | M::Toast { .. } => Sees::Send,
        M::Changes { .. } | M::Branches { .. } | M::Folder { .. } | M::File { .. } | M::TextFound { .. } | M::Paths { .. } | M::Inspection { .. } | M::Browser { .. } => Sees::Send,
        M::RewindPreview { .. } | M::Git { .. } | M::GitStale { .. } | M::GitFiles { .. } | M::GitDone { .. } | M::Pr { .. } | M::PrFiles { .. } => Sees::Send,
        M::Took { .. }
        | M::Coming { .. }
        | M::TerminalTabs { .. }
        | M::TerminalOpened { .. }
        | M::TerminalOutput { .. }
        | M::PointedElement { .. }
        | M::ProjectCommands { .. }
        | M::DevServers { .. } => Sees::Send,
        M::Hello(_) | M::Claude { .. } | M::Preferences { .. } => Sees::Redact,
        // the apps of a Mac are turned on, agreed to and seen at that Mac
        M::Computer { .. } | M::ComputerApps { .. } => Sees::Deny,
        M::Memory { .. }
        | M::MemoryNote { .. }
        | M::Devices { .. }
        | M::DeviceScope { .. }
        | M::Push { .. }
        | M::Keys { .. }
        | M::ClaudeAccount { .. }
        | M::Accounts { .. }
        | M::Logs { .. }
        | M::LogEntry { .. } => Sees::Deny,
        M::Triggers { .. }
        | M::TriggerError { .. }
        | M::Automata { .. }
        | M::AutomatonLog { .. }
        | M::AutomatonEvents { .. }
        | M::Teams { .. }
        | M::TeamError { .. }
        | M::AgentRoles { .. } => Sees::Deny,
        M::Tools { .. }
        | M::ModAnswer { .. }
        | M::Mods { .. }
        | M::ModCreated { .. }
        | M::ModEnv { .. }
        | M::ModStore { .. }
        | M::Notes { .. }
        | M::Note { .. }
        | M::NoteMatches { .. } => Sees::Deny,
        M::SearchResults { .. }
        | M::Costs { .. }
        | M::ClaudeUpdate { .. }
        | M::AgentUpdate { .. }
        | M::AppUpdate { .. }
        | M::RootSuggestions { .. }
        | M::OtherApps { .. }
        | M::Setup { .. }
        | M::Forges { .. }
        | M::Terminals { .. } => Sees::Deny,
        M::Absence { .. } | M::Crew { .. } | M::Agents { .. } | M::Machines { .. } | M::Machine(_) | M::MachineCut { .. } => Sees::Deny,
        // its places and what waits for one (titles of its runs): the limit is this computer's setting
        M::Places { .. } => Sees::Deny,
        // the simulators run and are driven at this computer, with the builds and the logs of its apps
        M::Simulator { .. } | M::SimulatorDevices { .. } | M::SimulatorElements { .. } | M::SimulatorSupport { .. } | M::AndroidSupport { .. } => Sees::Deny,
        M::SimulatorApp { .. } | M::SimulatorSettings { .. } | M::SimulatorLog { .. } | M::InstalledApps { .. } | M::IosFolders { .. } => Sees::Deny,
        // of another version: nobody decided
        M::Other(_) => Sees::Deny,
    }
}

/// A message as a linked computer gets it; None when it gets nothing of it.
pub fn for_computer(message: &ServerMessage) -> Option<Cow<'_, ServerMessage>> {
    match computer_sees(&message.message) {
        Sees::Send => Some(Cow::Borrowed(message)),
        Sees::Deny => None,
        // redacted as for a phone without full access (device_scope.rs), and hello without what only this computer's
        // screen shows
        Sees::Redact => {
            let mut shown = for_device(message, &DEFAULT_DEVICE_PERMISSIONS)?;
            if let OwnMessage::Hello(hello) = &mut shown.to_mut().message {
                hello.mods = Some(Vec::new());
                hello.mod_catalog = Some(Vec::new());
                hello.crew = Vec::new();
                hello.editors = Some(Vec::new());
                hello.app_update = None;
                hello.absence = Some(None);
                hello.machines = None;
                hello.computers = None;
                hello.computer_support = None;
                hello.simulators = None;
                hello.simulator_apps = None;
                hello.simulator_support = None;
                hello.android_support = None;
                hello.ios_folders = None;
            }
            Some(shown)
        }
    }
}

/// A message as this caller gets it, None for nothing. Its kind is asked before the phones' permissions, full access
/// included.
pub fn shown_to<'a>(caller: &Caller, message: &'a ServerMessage, permissions: &DevicePermissions) -> Option<Cow<'a, ServerMessage>> {
    match caller {
        Caller::Master => Some(Cow::Borrowed(message)),
        Caller::Device { computer: true, .. } => for_computer(message),
        Caller::Device { computer: false, .. } => for_device(message, permissions),
    }
}

/// Who a broadcast is for: every screen, or this computer's browsers (and the phones with full access).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    All,
    Master,
}

/// One broadcast, what each caller gets of it: `payload` (the message as this computer's browsers get it) or what its
/// kind leaves of the message, worked out once for the phones and once for the linked computers; None for nothing.
pub fn fan_out(message: &ServerMessage, payload: Rc<str>, permissions: DevicePermissions, to: To) -> impl FnMut(&Caller) -> Option<Rc<str>> {
    // for the phones, then for the linked computers
    let mut worked_out: [Option<Option<Rc<str>>>; 2] = [None, None];
    move |caller| {
        let Caller::Device { computer, .. } = caller else { return Some(payload.clone()) };
        // what is for this computer's browsers goes to a phone with full access too, never to a linked computer
        if to == To::Master && (*computer || !permissions.full) {
            return None;
        }
        let shown = || {
            shown_to(caller, message, &permissions).map(|shown| match shown {
                Cow::Borrowed(_) => payload.clone(),
                Cow::Owned(shown) => json::stringify(&shown).into(),
            })
        };
        worked_out[usize::from(*computer)].get_or_insert_with(shown).clone()
    }
}
