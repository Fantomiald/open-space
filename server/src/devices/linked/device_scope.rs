//! What a linked phone may do on the WebSocket: follow the sessions and their threads, answer
//! their permissions and questions, write to them, interrupt, rename, tag, tune, rest or switch them off, and start one
//! on Claude in a folder already allowed with a mode Snowkite offers. On top of that, what the desktop switched on in
//! Settings > Devices (`DevicePermissions`): the notes, reading the files, the branches, the triggers' runs, the display
//! settings. Deny by default: a message type added later is refused to devices until it is listed here. The decisions of
//! trust stay at the desktop: settings, trusting a folder, the roots, the devices, the phone's access and the permissions,
//! the keys and the MCP access are never a device's. What goes out to a device is decided per type too (`phone_sees`): a
//! new type does not compile without its decision, and the triggers lose the MCP key, the webhooks' tokens and the
//! messengers' link codes. A script, of a trigger or of a pipeline, loses its command and its key names. Unless the
//! desktop gave it full access (`full`): it then sends and gets everything a browser of this computer does, but the
//! permissions, what links another computer to this one or this one to a machine, and letting a session use the Mac's
//! apps: done at the computer only.

use std::borrow::Cow;

use crate::devices::rules::{DEVICE_PERMISSIONS, MASTER_ONLY_PREFERENCES};
use serde_json::Value;
use shared::types::{
    ClaudeInfo, ClientMessage, DeviceKind, DevicePermission, DevicePermissions, DeviceScope, ForgetBranch, OwnMessage, Preferences, Record, Script, Secret, ServerMessage,
    SessionInfo, SessionOptions, SimulatorState, TeamLead, TeamMember, Trust,
};

/// What the server says in place of why a command of the computer failed (FAILED_ON_COMPUTER of shared/protocol.ts).
const FAILED_ON_COMPUTER: &str = "\0computer";

/// The messages a device may always send; the page also sends `presence` (handled before) and nothing else on its own at
/// load.
const ALWAYS: &[&str] = &[
    // the sessions and their threads (log: what a reconnecting page missed), and the search over them
    "log",
    "search",
    "presence",
    // answering and writing to a session
    "answer",
    "reply",
    "send",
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
    // stopping a session's use of the Mac's apps: turning it on and agreeing to an app are the computer's (device_may)
    "computerStop",
    // a session's name, tags, model and mode (one Snowkite offers), its rest, its end (a branch's fate: `branches`), a copy
    // of it
    "rename",
    "tags",
    "dismissSuggestedTag",
    "seen",
    "unread",
    "tune",
    "rest",
    "wake",
    "close",
    "forget",
    "duplicate",
    "fork",
    // a new session in an allowed folder, or one going on from a past conversation (creating checks the roots and the trust)
    "create",
    "directories",
    "folderInfo",
    "startPoints",
    "conversations",
    // what a session changed, a folder's branches, what Claude Code spent: read only
    "changes",
    "git",
    "gitFiles",
    "pr",
    "prFiles",
    "branches",
    "costs",
    // a mod's page shown on the phone: its news seen (the mods themselves are made and changed from the computer)
    "modSeen",
    // its own notifications: its subscription, or none (the detail level stays the computer's)
    "pushSubscribe",
    "pushUnsubscribe",
    "apnsRegister",
    "apnsUnregister",
    "apnsActivity",
    "teamSay",
    "approveTeamMember",
    "sendBackTeamMember",
    "stopTeamRun",
    "haltTeamRun",
    "continueTeamRun",
    "reopenTeamRun",
    "relaunchTeamMember",
    "skipTeamMember",
    "forgetTeamRun",
    "renameTeamRun",
    "tagTeamRun",
];

/// What each permission of Settings > Devices opens: the messages, then what the server answers them with (`phone_sees`).
fn permission_messages(permission: &DevicePermission) -> &'static [&'static str] {
    match permission {
        DevicePermission::Notes => &["notes", "readNote", "writeNote", "deleteNote", "renameNote", "searchNotes"],
        // reading only: never writeFile, fileAction nor revealFile
        DevicePermission::Files => &["listFolder", "readFile", "inspect", "findPaths", "searchText"],
        // going back in a session brings its files back too, like throwing a branch away
        DevicePermission::Branches => &["branch", "cleanBranches", "gitAct", "prAct", "previewRewind", "rewind", "undoRewind", "retry", "showVersion"],
        DevicePermission::Triggers => &["runTrigger", "cancelTriggerRun"],
        DevicePermission::Preferences => &["preferences"],
        // everything: device_may and for_device let it all through
        DevicePermission::Full | DevicePermission::Other(_) => &[],
    }
}

fn is_on(permissions: &DevicePermissions, permission: &DevicePermission) -> bool {
    match permission {
        DevicePermission::Notes => permissions.notes,
        DevicePermission::Files => permissions.files,
        DevicePermission::Branches => permissions.branches,
        DevicePermission::Triggers => permissions.triggers,
        DevicePermission::Preferences => permissions.preferences,
        DevicePermission::Full => permissions.full,
        DevicePermission::Other(_) => false,
    }
}

/// The settings a device may change with the `preferences` permission: how the threads it shows read and look (Settings >
/// General, the window style, the thread's font and look), nothing of the room (a phone does not show it), nothing a
/// session runs with, nothing of access, trust, keys, network or alerts. A message carrying any other is refused whole.
const DEVICE_PREFERENCES: &[&str] = &[
    "timeFormat",
    "timestamps",
    "turnDuration",
    "detailedActions",
    "windowStyle",
    "customStyles",
    "customStyleId",
    "styleOverrides",
    "threadFont",
    "threadSize",
    "threadWidth",
    "terminalThread",
    "listSections",
    "automationSections",
];
/// With the notes, the star of a note (kept in the settings) goes with them.
const NOTES_PREFERENCES: &[&str] = &["favoriteNotes"];

/// What a device may send under these permissions: its page hides the rest (sent in hello.device and `deviceScope`).
pub fn device_scope(permissions: &DevicePermissions) -> DeviceScope {
    let preferences: Vec<String> = [(permissions.preferences, DEVICE_PREFERENCES), (permissions.notes, NOTES_PREFERENCES)]
        .into_iter()
        .filter(|(on, _)| *on)
        .flat_map(|(_, list)| list.iter().map(|&key| key.to_owned()))
        .collect();
    let granted = DEVICE_PERMISSIONS.iter().filter(|permission| is_on(permissions, permission)).flat_map(permission_messages);
    let settings: &[&str] = if preferences.is_empty() { &[] } else { &["preferences"] };
    let mut messages: Vec<String> = Vec::new();
    for &kind in ALWAYS.iter().chain(granted).chain(settings) {
        if !messages.iter().any(|listed| listed == kind) {
            messages.push(kind.to_owned());
        }
    }
    DeviceScope { messages, preferences, full: permissions.full }
}

/// A message as it goes on the wire: its type under `t`.
pub(super) fn written(message: &ClientMessage) -> Value {
    serde_json::to_value(message).expect("a message of a page is writable as JSON")
}

/// The settings a `preferences` message carries.
fn carried(written: &Value) -> impl Iterator<Item = &str> {
    written["preferences"].as_object().into_iter().flatten().map(|(key, _)| key.as_str())
}

/// Whether a device may send this message (already parsed) under the permissions in effect now. `pairing`: the kind of
/// device being linked, if any.
pub fn device_may(message: &ClientMessage, permissions: &DevicePermissions, pairing: Option<&DeviceKind>) -> bool {
    use ClientMessage as M;
    // the machines this computer drives are linked and managed here only, whatever a phone's access
    if matches!(message, M::MachineLink { .. } | M::MachineLinkCancel | M::MachineRename { .. } | M::MachineRemove { .. } | M::MachineRetry { .. }) {
        return false;
    }
    // so are the computers that may drive this one: linked by a phone, one would keep its terminal once that phone is gone
    let offers_more = matches!(message, M::DeviceOffer { kind, .. } if *kind != DeviceKind::Mobile);
    if offers_more || (matches!(message, M::DeviceDecide { .. }) && pairing == Some(&DeviceKind::Computer)) {
        return false;
    }
    let sent = written(message);
    // the permissions stay the computer's, and so do the settings that hold a command: a message carrying one is refused,
    // and the onboarding, which writes them all. Whoever lets a session use the Mac's apps sits at the Mac
    if permissions.full {
        let at_the_computer = matches!(message, M::Onboard { .. } | M::Computer { .. } | M::ComputerAnswer { .. } | M::ComputerForget { .. });
        return !at_the_computer && !(matches!(message, M::Preferences { .. }) && carried(&sent).any(|key| MASTER_ONLY_PREFERENCES.contains(&key)));
    }
    let scope = device_scope(permissions);
    scope.messages.iter().any(|kind| sent["t"] == kind.as_str()) && !overreaches(message, &sent, permissions, &scope)
}

/// Whether what a listed message carries takes it out of a device's hands.
fn overreaches(message: &ClientMessage, sent: &Value, permissions: &DevicePermissions, scope: &DeviceScope) -> bool {
    match message {
        // trusting a folder that runs code of its own is the desktop's decision; running it without its settings is not.
        // Another agent than Claude too: a session the phone starts runs on Claude
        ClientMessage::Create { options, .. } => options.trust == Some(Trust::Folder) || options.provider.as_deref().is_some_and(|provider| provider != "claude"),
        // merging a branch or throwing it away on switching off is a branch's action
        ClientMessage::Forget { branch, .. } => !matches!(branch, None | Some(ForgetBranch::Keep)) && !permissions.branches,
        // every setting carried must be one the device may change, or nothing is
        ClientMessage::Preferences { .. } => !carried(sent).all(|key| scope.preferences.iter().any(|allowed| allowed == key)),
        // moving sessions onto an API-key account is paid per use: the desktop's decision, like any change of account
        ClientMessage::LimitAnswer { choice, .. } => choice.starts_with("account:"),
        _ => false,
    }
}

/// A new session as a device without full access starts it (`device_may` let `create` through): on Claude whatever agent
/// the settings start new sessions on, and never on an account paid per use (`on_key`, an API key), as limitAnswer
/// refuses. None when it names such an account. Without Claude Code on the computer (`claude_found` false), the agent is
/// left to the settings: there is no other.
pub fn device_session(options: SessionOptions, on_key: impl Fn(&str) -> bool, claude_found: bool) -> Option<SessionOptions> {
    if options.account.as_deref().is_some_and(on_key) {
        return None;
    }
    Some(SessionOptions { provider: claude_found.then(|| "claude".to_owned()), ..options })
}

/// Whether a device without full access may move `session` to `to` (switchProvider): back to Claude, kept where it is (a
/// pending switch called off), or onto another agent while Claude's usage limit holds it, as limitAnswer offers. Any
/// other move of agent is the desktop's decision, as starting a session there is.
pub fn device_may_switch(to: &str, session: Option<&SessionInfo>) -> bool {
    session.is_some_and(|session| to == "claude" || session.provider.as_ref().is_some_and(|on| on.as_str() == to) || session.paused_until.is_some())
}

/// What a device gets of a message: as is, without its secrets, never, or while a permission is on.
enum Sees {
    Send,
    Redact,
    Deny,
    With(DevicePermission),
}

/// What a device gets of each message the server sends, decided for every type. Denied: what manages the desktop
/// (devices, keys, settings' lists), the answers to requests a device may not make, and what could hold a secret (a mod's
/// variables, its store).
fn phone_sees(message: &OwnMessage) -> Sees {
    use OwnMessage as M;
    match message {
        // the sessions, their threads and what the page needs to show and drive them
        M::Session { .. } | M::Forgotten { .. } | M::Ev { .. } | M::Aside { .. } | M::Partial { .. } | M::Log { .. } | M::Commands { .. } | M::FolderCommands { .. } => Sees::Send,
        M::Models { .. } | M::Directories { .. } | M::FolderInfo { .. } | M::TrustNeeded { .. } | M::Crew { .. } | M::Agents { .. } | M::Quota { .. } | M::SearchResults { .. } => {
            Sees::Send
        }
        M::Paths { .. }
        | M::StartPoints { .. }
        | M::Changes { .. }
        | M::Git { .. }
        | M::GitStale { .. }
        | M::GitFiles { .. }
        | M::GitDone { .. }
        | M::Pr { .. }
        | M::PrFiles { .. }
        | M::Branches { .. }
        | M::Browser { .. }
        | M::Computer { .. }
        | M::Toast { .. }
        | M::Mods { .. }
        | M::Automata { .. }
        | M::AutomatonEvents { .. } => Sees::Send,
        M::AppUpdate { .. } | M::Conversations { .. } | M::Costs { .. } | M::WorkerStatus { .. } | M::LimitQuestions { .. } | M::Absence { .. } | M::DeviceScope { .. } => {
            Sees::Send
        }
        // whether its own subscription is held: only ever sent to that device (the desktop sees every device's in `devices`)
        M::Push { .. } => Sees::Send,
        // a machine's sessions, already cut by the machine itself to what a linked computer gets
        M::Machine(_) | M::MachineCut { .. } => Sees::Send,
        // the simulators are watched, with what names a folder of the computer cut off
        M::SimulatorSupport { .. } | M::AndroidSupport { .. } | M::IosFolders { .. } => Sees::Send,
        // the triggers without their keys; Claude Code without where it is installed on the computer (its version only),
        // and the account's failure without its text (it may name that path); the settings without the custom agent's
        // command (its NAME=value words may be keys)
        M::Machines { .. } | M::Teams { .. } | M::Triggers { .. } | M::Hello(_) | M::Claude { .. } | M::ClaudeAccount { .. } | M::Preferences { .. } | M::Simulator { .. } => {
            Sees::Redact
        }
        M::Notes { .. } | M::Note { .. } | M::NoteMatches { .. } => Sees::With(DevicePermission::Notes),
        M::Folder { .. } | M::File { .. } | M::TextFound { .. } | M::Inspection { .. } => Sees::With(DevicePermission::Files),
        M::Devices { .. }
        | M::Places { .. }
        | M::Keys { .. }
        | M::ModEnv { .. }
        | M::ModStore { .. }
        | M::ModCreated { .. }
        | M::RootSuggestions { .. }
        | M::OtherApps { .. }
        | M::Terminals { .. }
        | M::Took { .. }
        | M::Coming { .. } => Sees::Deny,
        // the answers to automatonLog, saveTrigger and updateClaude, never a device's (a failed update's text may name
        // Claude Code's path)
        M::AutomatonLog { .. } | M::TriggerError { .. } | M::ClaudeUpdate { .. } | M::AgentUpdate { .. } | M::TeamError { .. } | M::AgentRoles { .. } => Sees::Deny,
        // the Claude accounts name their emails, the server's log may name anything: the computer's only
        M::Accounts { .. } | M::Logs { .. } | M::LogEntry { .. } => Sees::Deny,
        // what the agents know of the user
        M::Memory { .. } | M::MemoryNote { .. } => Sees::Deny,
        M::TerminalTabs { .. } | M::TerminalOpened { .. } | M::TerminalOutput { .. } | M::PointedElement { .. } | M::ProjectCommands { .. } | M::DevServers { .. } => Sees::Deny,
        // the forges' CLI and the accounts they are signed in to: Settings > Connections, the computer's only
        M::Forges { .. } | M::Setup { .. } => Sees::Deny,
        M::RewindPreview { .. } => Sees::With(DevicePermission::Branches),
        // the user's MCP servers and the accounts signed in to them, what a mod was answered, the apps of the Mac agreed
        // to for good: the computer's
        M::Tools { .. } | M::ModAnswer { .. } | M::ComputerApps { .. } => Sees::Deny,
        // the answer to `simulator`, which a device does not send: it only watches
        M::SimulatorDevices { .. } => Sees::Deny,
        // the build and the log of an app: the computer's paths, and whatever the app prints
        M::SimulatorApp { .. } | M::SimulatorLog { .. } | M::InstalledApps { .. } | M::SimulatorSettings { .. } | M::SimulatorElements { .. } => Sees::Deny,
        // of another version: nobody decided
        M::Other(_) => Sees::Deny,
    }
}

/// A message as a device gets it under the permissions in effect: without what it may not have; None when it gets
/// nothing of it.
pub fn for_device<'a>(message: &'a ServerMessage, permissions: &DevicePermissions) -> Option<Cow<'a, ServerMessage>> {
    let mut told = Cow::Borrowed(message);
    match &message.message {
        // a phone never learns a machine's address, full access or not
        OwnMessage::Machines { .. } => {
            if let OwnMessage::Machines { machines, linking } = &mut told.to_mut().message {
                machines.iter_mut().for_each(|machine| machine.address = None);
                *linking = None;
            }
            return Some(told);
        }
        // nor the address that links another computer to this one, or who asks for it
        OwnMessage::Devices { state } if state.pairing.as_ref().is_some_and(|pairing| pairing.kind == DeviceKind::Computer) => {
            if let OwnMessage::Devices { state } = &mut told.to_mut().message {
                state.pairing = None;
            }
        }
        OwnMessage::Hello(hello) if hello.machines.is_some() => {
            if let OwnMessage::Hello(hello) = &mut told.to_mut().message {
                hello.machines.iter_mut().flatten().for_each(|machine| machine.info.address = None);
            }
        }
        _ => {}
    }
    if permissions.full {
        return Some(told);
    }
    match phone_sees(&told.message) {
        Sees::Send => Some(told),
        Sees::With(permission) => is_on(permissions, &permission).then_some(told),
        Sees::Deny => None,
        Sees::Redact => redact(told.into_owned()).map(Cow::Owned),
    }
}

/// A message of a type that is redacted, without its secrets; None for any other.
fn redact(told: ServerMessage) -> Option<ServerMessage> {
    let ServerMessage { mut message, mut machine } = told;
    match &mut message {
        OwnMessage::Triggers { state } => {
            state.external_mcp = None;
            state.messengers.iter_mut().for_each(|messenger| messenger.link_code = None);
            for trigger in &mut state.triggers {
                if let Some(script) = &mut trigger.input.script {
                    blank(&mut script.script);
                }
                trigger.token = Secret::default();
            }
            state.history = Record::default();
            state.deleted.clear();
            // nor which saved keys are linked to each one, or where its project is
            state.links = state.links.take().map(|_| Record::default());
            state.projects = state.projects.take().map(|_| Record::default());
            machine = None;
        }
        OwnMessage::Teams { state } => {
            for team in &mut state.teams {
                team.input.cwd.clear();
                blank_crew(&mut team.input.lead, &mut team.input.members);
            }
            for crew in state.runs.iter_mut().filter_map(|run| run.crew.as_mut()) {
                crew.cwd.clear();
                blank_crew(&mut crew.lead, &mut crew.members);
                crew.agents = Record::default();
            }
            machine = None;
        }
        OwnMessage::Hello(hello) => {
            without_path(&mut hello.claude);
            without_command(&mut hello.preferences);
            // the builds of the apps name paths of the computer, as what simctl printed when it failed may
            hello.simulator_apps = None;
            hello.simulators = hello.simulators.take().map(|simulators| simulators.iter().map(|(id, simulator)| (id.to_owned(), without_detail(simulator))).collect());
        }
        OwnMessage::Simulator { simulator, .. } => *simulator = simulator.as_ref().map(without_detail),
        OwnMessage::Preferences { preferences, .. } => without_command(preferences),
        OwnMessage::Claude { claude } => without_path(claude),
        OwnMessage::ClaudeAccount { account } => {
            account.failed = account.failed.take().filter(|failed| !failed.is_empty()).map(|_| FAILED_ON_COMPUTER.to_owned());
            machine = None;
        }
        _ => return None,
    }
    Some(ServerMessage { message, machine })
}

fn without_detail(simulator: &SimulatorState) -> SimulatorState {
    let mut shown = simulator.clone();
    if let Some(failure) = &mut shown.failure {
        failure.detail.clear();
    }
    shown
}

/// A script says nothing of what it runs.
fn blank(script: &mut Script) {
    script.command.clear();
    script.keys.clear();
}

fn blank_crew(lead: &mut TeamLead, members: &mut [TeamMember]) {
    lead.prompt.clear();
    for member in members {
        if let Some(script) = &mut member.script {
            blank(script);
        }
        member.prompt.clear();
    }
}

/// The settings as a device sees them: without the added agents' commands, whose NAME=value words may be API keys, nor
/// the projects' scripts.
fn without_command(preferences: &mut Preferences) {
    preferences.agents.iter_mut().flatten().for_each(|agent| agent.command = None);
    preferences.project_scripts = Record::default();
}

/// Claude Code as a device sees it: found or not and its version, never its path on the computer.
fn without_path(claude: &mut ClaudeInfo) {
    claude.path = None;
}
