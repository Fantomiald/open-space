//! What the server says (`ServerMessage` of `shared/protocol.ts`). What is about no id of a machine says which machine
//! it is, in `machine`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
// kept in a box where it travels (net), and never in a list
#[allow(clippy::large_enum_variant)]
pub enum Message {
    /// the first message of a connection
    Hello {
        #[serde(default, deserialize_with = "or_default")]
        claude: ClaudeInfo,
        #[serde(default, deserialize_with = "or_default")]
        roots: Vec<String>,
        #[serde(default, deserialize_with = "those_read")]
        sessions: Vec<Session>,
        #[serde(default, deserialize_with = "or_default")]
        commands: Vec<SlashCommand>,
        #[serde(default, deserialize_with = "or_default")]
        folder_commands: BTreeMap<String, Vec<SlashCommand>>,
        #[serde(default, deserialize_with = "or_default")]
        models: Vec<ModelChoice>,
        #[serde(default, deserialize_with = "or_default")]
        quota: Option<Quota>,
        #[serde(default, deserialize_with = "or_default")]
        build: String,
        #[serde(default, deserialize_with = "or_default")]
        absence: Option<Absence>,
        #[serde(default, deserialize_with = "or_default")]
        active_at: Option<f64>,
        /// none from a server older than the list
        #[serde(default, deserialize_with = "or_default")]
        capabilities: Vec<String>,
        #[serde(default, deserialize_with = "or_default")]
        crew: Vec<CrewMember>,
        #[serde(default, deserialize_with = "or_default")]
        preferences: Option<Box<Preferences>>,
        #[serde(default, deserialize_with = "or_default")]
        onboarded: bool,
        #[serde(default, deserialize_with = "or_default")]
        roots_locked: bool,
        #[serde(default, deserialize_with = "or_default")]
        claude_defaults: Option<Box<ClaudeDefaults>>,
        #[serde(default, deserialize_with = "or_default")]
        app_update: Option<AppUpdate>,
        #[serde(default, deserialize_with = "or_default")]
        worker_status: Option<BTreeMap<String, WorkerSignIn>>,
        #[serde(default, deserialize_with = "or_default")]
        worker_details: Option<BTreeMap<String, WorkerDetails>>,
        #[serde(default, deserialize_with = "or_default")]
        catalog_found: Option<Vec<String>>,
        #[serde(default, deserialize_with = "or_default")]
        needs_node: Option<Vec<String>>,
        #[serde(default, deserialize_with = "or_default")]
        limit_questions: Option<Vec<LimitQuestion>>,
        #[serde(default, deserialize_with = "or_default")]
        browsers: BTreeMap<String, BrowserState>,
        #[serde(default, deserialize_with = "or_default")]
        browser_available: bool,
        #[serde(default, deserialize_with = "or_default")]
        simulators: Option<BTreeMap<String, SimulatorState>>,
        #[serde(default, deserialize_with = "or_default")]
        simulator_apps: Option<BTreeMap<String, SimulatorApp>>,
        #[serde(default, deserialize_with = "or_default")]
        simulator_support: Option<SimulatorSupport>,
        #[serde(default, deserialize_with = "or_default")]
        android_support: Option<AndroidSupport>,
        /// the sessions' folders that hold an iOS app
        #[serde(default, deserialize_with = "or_default")]
        ios_folders: Option<Vec<String>>,
        #[serde(default, deserialize_with = "or_default")]
        mod_catalog: Option<Vec<CatalogMod>>,
        #[serde(default, deserialize_with = "or_default")]
        machines: Option<Vec<Machine>>,
        /// none from a server older than the mods
        #[serde(default, deserialize_with = "those_read")]
        mods: Vec<Mod>,
        #[serde(default, deserialize_with = "or_default")]
        editors: Option<Vec<EditorChoice>>,
        #[serde(default, deserialize_with = "or_default")]
        computers: Option<BTreeMap<String, ComputerState>>,
        #[serde(default, deserialize_with = "or_default")]
        computer_support: Option<ComputerSupport>,
        /// to a linked computer only
        #[serde(default, deserialize_with = "or_default")]
        version: Option<String>,
        /// to a linked computer only
        #[serde(default, deserialize_with = "or_default")]
        boot: Option<String>,
        /// this window is a linked device's
        #[serde(default, deserialize_with = "or_default")]
        device: Option<Box<OwnDevice>>,
    },
    Machines {
        #[serde(default)]
        machines: Vec<Machine>,
        linking: Option<MachineLinking>,
    },
    /// a machine's sessions and what it says of itself
    Machine {
        id: String,
        #[serde(default, deserialize_with = "those_read")]
        sessions: Vec<Session>,
        #[serde(default, deserialize_with = "or_default")]
        hello: Box<MachineHello>,
    },
    WorkerStatus {
        #[serde(default)]
        workers: BTreeMap<String, WorkerSignIn>,
        details: Option<BTreeMap<String, WorkerDetails>>,
        catalog_found: Option<Vec<String>>,
        needs_node: Option<Vec<String>>,
        machine: Option<String>,
    },
    LimitQuestions {
        #[serde(default)]
        questions: Vec<LimitQuestion>,
        machine: Option<String>,
    },
    Absence {
        #[serde(default)]
        absence: Absence,
    },
    /// to a linked computer only: the message it sent with this `mid` is done with
    Took {
        #[serde(default)]
        mid: String,
    },
    Coming {
        #[serde(default)]
        bytes: f64,
    },
    DeviceScope {
        #[serde(default)]
        scope: DeviceScope,
    },
    /// a folder that runs code of its own and was never trusted
    TrustNeeded {
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        code: FolderCode,
        machine: Option<String>,
    },
    Preferences {
        #[serde(default)]
        preferences: Box<Preferences>,
        #[serde(default)]
        roots: Vec<String>,
        #[serde(default)]
        onboarded: bool,
        #[serde(default)]
        claude_defaults: Box<ClaudeDefaults>,
        machine: Option<String>,
    },
    RootSuggestions {
        #[serde(default)]
        suggestions: Vec<RootSuggestion>,
    },
    OtherApps {
        #[serde(default)]
        apps: Vec<OtherApp>,
        #[serde(default)]
        conversations: ConversationCounts,
        #[serde(default)]
        recent: Vec<Conversation>,
    },
    Setup {
        git: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agents: Option<BTreeMap<WorkerCli, AgentProgram>>,
    },
    AgentUpdate {
        cli: WorkerCli,
        update: ClaudeUpdate,
    },
    Forges {
        #[serde(default)]
        forges: Vec<ForgeStatus>,
    },
    Terminals {
        #[serde(default)]
        choices: Vec<TerminalChoice>,
    },
    TerminalTabs {
        #[serde(default)]
        available: bool,
        #[serde(default)]
        tabs: Vec<TerminalTab>,
        machine: Option<String>,
    },
    TerminalOpened {
        #[serde(default)]
        request_id: String,
        terminal_id: Option<String>,
        error: Option<String>,
        machine: Option<String>,
    },
    PointedElement {
        session_id: String,
        #[serde(default)]
        lane: u64,
        #[serde(default)]
        pick: bool,
        element: Option<PageElement>,
    },
    ProjectCommands {
        session_id: String,
        #[serde(default)]
        commands: Vec<ProjectCommand>,
    },
    DevServers {
        #[serde(default)]
        servers: Vec<DevServer>,
        machine: Option<String>,
    },
    TerminalOutput {
        terminal_id: String,
        #[serde(default)]
        data: Secret,
        replay: Option<bool>,
    },
    Crew {
        #[serde(default)]
        crew: Vec<CrewMember>,
    },
    Agents {
        #[serde(default)]
        agents: Vec<LibraryAgent>,
    },
    Conversations {
        #[serde(default)]
        cwd: String,
        query: Option<String>,
        #[serde(default)]
        everywhere: bool,
        #[serde(default)]
        conversations: Vec<Conversation>,
        machine: Option<String>,
    },
    FolderInfo {
        #[serde(default)]
        cwd: String,
        /// none: not in a git repository
        repo: Option<FolderRepo>,
        machine: Option<String>,
    },
    StartPoints {
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        points: StartPoints,
        machine: Option<String>,
    },
    Branches {
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        root: String,
        #[serde(default)]
        branches: Vec<BranchRow>,
        failed: Option<Vec<String>>,
        machine: Option<String>,
    },
    Session {
        session: Box<Session>,
    },
    Forgotten {
        session_id: String,
    },
    Ev {
        session_id: String,
        seq: u64,
        #[serde(default)]
        at: f64,
        ev: Event,
    },
    Aside {
        session_id: String,
        /// none: put away
        aside: Option<Aside>,
    },
    Partial {
        session_id: String,
        who: String,
        #[serde(default)]
        text: String,
    },
    Log {
        session_id: String,
        #[serde(default, deserialize_with = "those_read")]
        events: Vec<Logged>,
        #[serde(default)]
        truncated: bool,
        before: Option<u64>,
    },
    Commands {
        #[serde(default)]
        commands: Vec<SlashCommand>,
        machine: Option<String>,
    },
    FolderCommands {
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        commands: Vec<SlashCommand>,
        machine: Option<String>,
    },
    Models {
        #[serde(default)]
        models: Vec<ModelChoice>,
        machine: Option<String>,
    },
    Directories {
        #[serde(default)]
        directories: Vec<String>,
        machine: Option<String>,
    },
    Claude {
        #[serde(default)]
        claude: ClaudeInfo,
        machine: Option<String>,
    },
    ClaudeUpdate {
        update: ClaudeUpdate,
    },
    ClaudeAccount {
        #[serde(default)]
        account: ClaudeAccount,
    },
    Accounts {
        #[serde(default)]
        accounts: Vec<AccountInfo>,
    },
    AppUpdate {
        update: AppUpdate,
    },
    Changes {
        session_id: String,
        #[serde(default)]
        changes: SessionChanges,
    },
    Folder {
        session_id: String,
        #[serde(default)]
        folder: String,
        /// none: it is not there any more
        entries: Option<Vec<FileEntry>>,
    },
    File {
        session_id: String,
        #[serde(default)]
        file: SessionFile,
        #[serde(default)]
        outcome: FileOutcome,
    },
    Inspection {
        session_id: String,
        inspection: Inspection,
    },
    Quota {
        quota: Option<Quota>,
        machine: Option<String>,
    },
    Notes {
        #[serde(default)]
        folder: String,
        #[serde(default)]
        files: Vec<NoteFile>,
    },
    Note {
        #[serde(default)]
        note: Note,
        #[serde(default)]
        outcome: NoteOutcome,
    },
    NoteMatches {
        #[serde(default)]
        query: String,
        #[serde(default)]
        matches: Vec<NoteMatch>,
    },
    Automata {
        #[serde(default)]
        state: AutomataState,
    },
    AutomatonLog {
        run_id: String,
        #[serde(default)]
        events: Vec<Logged>,
        #[serde(default)]
        truncated: bool,
    },
    AutomatonEvents {
        run_id: String,
        #[serde(default)]
        events: Vec<Logged>,
    },
    Triggers {
        #[serde(default)]
        state: Box<TriggersState>,
    },
    Teams {
        #[serde(default)]
        state: TeamsState,
    },
    TeamError {
        #[serde(default)]
        error: String,
    },
    Keys {
        #[serde(default)]
        state: KeysState,
    },
    Memory(MemoryList),
    MemoryNote(MemoryText),
    TriggerError {
        #[serde(default)]
        error: String,
    },
    AgentRoles {
        #[serde(default)]
        cwd: String,
        #[serde(default)]
        roles: Vec<AgentRole>,
    },
    SearchResults {
        id: u64,
        #[serde(default)]
        query: String,
        #[serde(default)]
        hits: Vec<SearchHit>,
    },
    Paths {
        id: u64,
        #[serde(default)]
        query: String,
        #[serde(default)]
        paths: Vec<PathEntry>,
        machine: Option<String>,
    },
    /// where the files of a session's folder hold the query
    TextFound {
        id: u64,
        session_id: String,
        #[serde(default)]
        query: String,
        #[serde(default)]
        matches: Vec<TextPlace>,
        #[serde(default)]
        more: bool,
    },
    Costs {
        #[serde(default)]
        report: CostReport,
    },
    Mods {
        #[serde(default)]
        mods: Vec<Mod>,
    },
    ModCreated {
        id: String,
        session_id: String,
    },
    ModEnv {
        id: String,
        #[serde(default)]
        env: Secret<BTreeMap<String, String>>,
    },
    ModStore {
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        value: Secret<serde_json::Value>,
    },
    Toast {
        #[serde(default)]
        kind: LogLevel,
        #[serde(default)]
        text: String,
        r#ref: Option<String>,
        machine: Option<String>,
        /// what was typed for a session of a machine and did not reach it: back in its field
        back: Option<Vec<TypedText>>,
    },
    Logs {
        #[serde(default)]
        entries: Vec<LogEntry>,
        cleared: Option<bool>,
    },
    LogEntry {
        entry: LogEntry,
    },
    Browser {
        session_id: String,
        lane: u64,
        /// none: it is closed
        browser: Option<BrowserState>,
    },
    Computer {
        session_id: String,
        computer: Option<ComputerState>,
    },
    Devices {
        #[serde(default)]
        state: DevicesState,
    },
    Places {
        #[serde(default)]
        live: u64,
        #[serde(default)]
        max: u64,
        #[serde(default)]
        shared: u64,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        memory: u64,
        #[serde(default)]
        waiting: Vec<PlaceWait>,
    },
    /// this window's own link to a machine dropped: nothing passes until the next snapshot
    MachineCut {
        id: String,
    },
    Tools {
        #[serde(default)]
        state: ToolsState,
    },
    Git {
        session_id: String,
        #[serde(default)]
        state: GitState,
    },
    /// something changed in the session's repositories: what shows them asks again
    GitStale {
        session_id: String,
    },
    GitFiles {
        session_id: String,
        root: String,
        range: GitRange,
        #[serde(default)]
        files: Vec<GitFile>,
    },
    GitDone {
        id: String,
        outcome: GitOutcome,
        machine: Option<String>,
    },
    Pr {
        session_id: String,
        url: String,
        detail: Option<Box<PrDetail>>,
        #[serde(default)]
        pilot: Box<PrPilot>,
        error: Option<String>,
    },
    PrFiles {
        session_id: String,
        url: String,
        #[serde(default)]
        files: Vec<GitFile>,
        error: Option<String>,
    },
    ModAnswer {
        call: String,
        answer: ModAnswer,
    },
    /// what going back before a message would take out; `files` none: they cannot come back, `why` says it; no `exchanges`: there is no going back
    RewindPreview {
        session_id: String,
        before: u64,
        #[serde(default)]
        exchanges: u64,
        files: Option<Vec<String>>,
        why: Option<String>,
    },
    Simulator {
        session_id: String,
        /// none: it has none any more
        simulator: Option<Box<SimulatorState>>,
    },
    SimulatorDevices {
        #[serde(default)]
        devices: Vec<SimulatorDevice>,
    },
    SimulatorElements {
        session_id: String,
        udid: String,
        /// none: iOS does not tell
        elements: Option<Vec<ScreenElement>>,
    },
    SimulatorSupport {
        support: SimulatorSupport,
    },
    AndroidSupport {
        support: AndroidSupport,
    },
    SimulatorApp {
        session_id: String,
        /// none: the session is over
        app: Option<Box<SimulatorApp>>,
    },
    SimulatorSettings {
        session_id: String,
        #[serde(default)]
        settings: SimulatorSettings,
    },
    SimulatorLog {
        session_id: String,
        #[serde(default)]
        entries: Vec<AppLog>,
        /// they replace those the window has
        #[serde(default)]
        cleared: bool,
    },
    InstalledApps {
        session_id: String,
        #[serde(default)]
        apps: Vec<InstalledApp>,
    },
    IosFolders {
        #[serde(default)]
        folders: Vec<String>,
    },
    /// the apps of the Mac agreed to for good
    ComputerApps {
        #[serde(default)]
        apps: Vec<ComputerApp>,
    },
    #[serde(other)]
    Unknown,
}

/// What was typed for a session, given back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TypedText {
    pub session_id: String,
    pub text: Secret,
}

/// From when to when the user was away.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Absence {
    pub from: f64,
    pub to: f64,
}
