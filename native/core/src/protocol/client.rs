//! What the window says (`ClientMessage` of `shared/protocol.ts`), written as the page writes it. A linked phone's
//! own messages (notifications) are not said here: see the ignored list of the tests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::*;

pub use shared::types::{Background, Trust};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Isolation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull: Option<u64>,
}

partial!(
    /// What a new session is started with; `cwd` alone is needed.
    SessionExtras {
        model: String,
        effort: Effort,
        ultracode: bool,
        fast_mode: bool,
        permission_mode: PermissionMode,
        name: String,
        /// the first message
        text: String,
        images: Vec<ImageUpload>,
        files: Vec<String>,
        /// for a folder that runs code of its own and was never trusted
        trust: Trust,
        resume_id: String,
        isolate: Isolation,
        account: String,
        agent: String,
        background: Background,
        provider: WorkerCli,
        provider_model: String,
        r#ref: String,
        provider_options: BTreeMap<String, String>,
        /// what it is started for
        ticket: Ticket,
    }
);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionOptions {
    pub cwd: String,
    #[serde(flatten)]
    pub extras: SessionExtras,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ClientMessage {
    Create {
        options: Box<SessionOptions>,
        /// a machine this computer drives, instead of it
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    Conversations {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        query: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        everywhere: bool,
    },
    Send {
        session_id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        images: Option<Vec<ImageUpload>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        when: Option<SendWhen>,
    },
    Answer {
        session_id: String,
        request_id: String,
        decision: PermissionDecision,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    ForgetAllowed {
        session_id: String,
        rule: String,
    },
    /// question text -> chosen labels or the user's own words
    Reply {
        session_id: String,
        request_id: String,
        answers: BTreeMap<String, String>,
    },
    Secrets {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        entries: Vec<SecretEntry>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stored: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "is_false")]
        always: bool,
    },
    ForgetSecrets {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        names: Option<Vec<String>>,
    },
    Interrupt {
        session_id: String,
    },
    Unqueue {
        session_id: String,
        queue_id: String,
    },
    SendNow {
        session_id: String,
    },
    ResumeNow {
        session_id: String,
    },
    LimitAnswer {
        question_id: String,
        choice: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sessions: Option<Vec<String>>,
    },
    SwitchProvider {
        session_id: String,
        to: WorkerCli,
    },
    Aside {
        session_id: String,
        question: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        follow: Option<bool>,
    },
    AsideClose {
        session_id: String,
    },
    Presence {
        active: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        input: bool,
    },
    Preferences {
        preferences: Box<Preferences>,
    },
    Onboard {
        preferences: Box<Preferences>,
    },
    SuggestRoots,
    FindApps,
    Forges,
    CheckSetup,
    TestNotification,
    /// stops watching a session's pull request
    PullRequest {
        session_id: String,
        url: String,
        watched: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        unlink: bool,
    },
    Close {
        session_id: String,
    },
    Rename {
        session_id: String,
        name: String,
    },
    Tags {
        session_id: String,
        tags: Vec<String>,
    },
    Seen {
        session_id: String,
        seq: u64,
    },
    DismissPending {
        session_id: String,
        id: String,
    },
    DismissSuggestedTag {
        session_id: String,
    },
    RenameTag {
        from: String,
        to: String,
    },
    AccountsBrowser {
        session_id: String,
        browser: AccountsBrowser,
    },
    Rest {
        session_id: String,
    },
    Wake {
        session_id: String,
    },
    Forget {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<SwitchOff>,
    },
    FolderInfo {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    StartPoints {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    Branch {
        session_id: String,
        action: BranchAction,
    },
    Branches {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    CleanBranches {
        cwd: String,
        branches: Vec<CleanedBranch>,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    Log {
        session_id: String,
        after: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
    },
    GetLogs,
    StopLogs,
    ClearLogs,
    Directories {
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    Duplicate {
        session_id: String,
    },
    UpdateClaude,
    /// runs the agent's own update command; the answer comes as agentUpdate
    UpdateAgent {
        cli: WorkerCli,
    },
    ClaudeLogin,
    AddAccount {
        name: String,
    },
    RenameAccount {
        id: String,
        name: String,
    },
    AccountLogin {
        id: String,
    },
    ConfirmAccount {
        id: String,
    },
    AccountColor {
        id: String,
        color: AccountColor,
    },
    AddApiAccount {
        name: String,
        api: AccountApi,
        key: Secret,
    },
    UpdateApiAccount {
        id: String,
        api: AccountApi,
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<Secret>,
    },
    RemoveAccount {
        id: String,
    },
    AgentAccountKey {
        cli: WorkerCli,
        key: Secret,
    },
    RemoveAgentAccount {
        cli: WorkerCli,
    },
    SessionAccount {
        session_id: String,
        account: String,
    },
    ClaudeLogout,
    RestartOutdated,
    RestartApp,
    CheckApp,
    Changes {
        session_id: String,
    },
    ListFolder {
        session_id: String,
        folder: String,
    },
    ReadFile {
        session_id: String,
        path: String,
    },
    WriteFile {
        session_id: String,
        path: String,
        text: String,
        version: String,
    },
    FileAction {
        session_id: String,
        action: FileAction,
    },
    RevealFile {
        session_id: String,
        path: String,
    },
    OpenIn {
        session_id: String,
        target: OpenTarget,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<OpenedFile>,
    },
    /// in a session's folder, or in a folder of the launcher
    FindPaths {
        id: u64,
        query: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        /// without the folders
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        files_only: bool,
    },
    /// for a text in the files of a session's folder
    SearchText {
        id: u64,
        query: String,
        session_id: String,
    },
    /// what is left out stays as it is
    Tune {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        effort: Option<Effort>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ultracode: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fast_mode: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        permission_mode: Option<PermissionMode>,
        #[serde(skip_serializing_if = "Option::is_none")]
        options: Option<BTreeMap<String, String>>,
    },
    RemoteControl {
        session_id: String,
        enabled: bool,
    },
    OpenTerminal {
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    Shell {
        session_id: String,
        command: Secret,
    },
    StopShell {
        session_id: String,
        shell_id: String,
    },
    StopTask {
        session_id: String,
        task_id: String,
    },
    StopWorker {
        session_id: String,
        worker_id: String,
    },
    Inspect {
        session_id: String,
        view: InspectView,
    },
    McpAction {
        session_id: String,
        server: String,
        action: McpAction,
    },
    SaveAgent {
        agent: Agent,
    },
    RemoveAgent {
        id: String,
    },
    ResetAgent {
        id: String,
    },
    Notes,
    ReadNote {
        name: String,
    },
    /// a `version` of null makes a new note
    WriteNote {
        name: String,
        text: String,
        version: Option<String>,
    },
    RenameNote {
        name: String,
        new_name: String,
    },
    DeleteNote {
        name: String,
    },
    SearchNotes {
        query: String,
    },
    CreateMod {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        background: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        banner: bool,
    },
    ChangeMod {
        id: String,
        text: String,
    },
    DeleteMod {
        id: String,
    },
    ModSeen {
        id: String,
    },
    ConfigureMod {
        id: String,
        settings: ModSettings,
    },
    ModEnv {
        id: String,
    },
    ModStoreGet {
        id: String,
        name: String,
    },
    ModStoreSet {
        id: String,
        name: String,
        value: Secret<serde_json::Value>,
    },
    AutomatonLog {
        run_id: String,
    },
    SaveTrigger {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        trigger: Box<TriggerInput>,
    },
    DeleteTrigger {
        id: String,
    },
    RestoreTrigger {
        id: String,
        at: u64,
    },
    SaveTeam {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        team: Box<TeamInput>,
    },
    DeleteTeam {
        id: String,
    },
    LaunchTeam {
        id: String,
        task: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// `go` is written only to say no
    ApproveTeamMember {
        run_id: String,
        member_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        go: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        words: Option<String>,
    },
    SendBackTeamMember {
        run_id: String,
        member_id: String,
        note: String,
    },
    StopTeamRun {
        run_id: String,
    },
    HaltTeamRun {
        run_id: String,
    },
    ContinueTeamRun {
        run_id: String,
    },
    TeamAccount {
        run_id: String,
        account: String,
    },
    ForgetTeamRun {
        run_id: String,
    },
    RenameTeamRun {
        run_id: String,
        name: String,
    },
    TagTeamRun {
        run_id: String,
        tags: Vec<String>,
    },
    TeamSecrets {
        run_id: String,
        entries: Vec<SecretEntry>,
    },
    ReopenTeamRun {
        run_id: String,
    },
    RelaunchTeamMember {
        run_id: String,
        member_id: String,
    },
    SkipTeamMember {
        run_id: String,
        member_id: String,
    },
    TeamSay {
        run_id: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        images: Option<Vec<ImageUpload>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Vec<String>>,
    },
    TriggerKeys {
        id: String,
        entries: Vec<SecretEntry>,
    },
    SaveKey {
        name: String,
        value: Secret,
        scope: VaultScope,
    },
    ReplaceKey {
        id: String,
        value: Secret,
    },
    DeleteKey {
        id: String,
    },
    /// Settings > Memory: the notes of a project, else of the first that has some
    Memory {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
    },
    MemoryNote {
        project: String,
        name: String,
    },
    SaveMemoryNote {
        project: String,
        name: String,
        text: String,
    },
    DeleteMemoryNote {
        project: String,
        name: String,
    },
    SaveMessenger {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        messenger: MessengerInput,
    },
    DeleteMessenger {
        id: String,
    },
    TestMessenger {
        id: String,
    },
    RelinkMessenger {
        id: String,
    },
    ForgetTriggerKey {
        id: String,
        name: String,
    },
    RunTrigger {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        test: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        body: Option<Secret>,
    },
    CancelTriggerRun {
        id: String,
    },
    AgentRoles {
        cwd: String,
    },
    ExternalMcp {
        enabled: bool,
    },
    Search {
        id: u64,
        query: String,
    },
    Costs {
        #[serde(skip_serializing_if = "Option::is_none")]
        fresh: Option<bool>,
    },
    Browser {
        session_id: String,
        lane: u64,
        action: BrowserAction,
    },
    BrowserInput {
        session_id: String,
        lane: u64,
        input: BrowserInput,
    },
    PointElement {
        session_id: String,
        lane: u64,
        x: f64,
        y: f64,
        pick: bool,
    },
    Computer {
        session_id: String,
        action: ComputerCommand,
    },
    ComputerAnswer {
        session_id: String,
        card_id: String,
        answer: ComputerAnswer,
    },
    ComputerStop {
        session_id: String,
    },
    DeviceOffer {
        via: DeviceVia,
        kind: DeviceKind,
    },
    AccessRetry,
    DeviceOfferCancel,
    DeviceDecide {
        request_id: String,
        allow: bool,
    },
    DeviceRename {
        id: String,
        name: String,
    },
    DeviceRevoke {
        id: String,
    },
    DeviceRevokeAll,
    UnlinkMe,
    /// the link a machine printed holds the offer
    MachineLink {
        address: Secret,
    },
    MachineLinkCancel,
    MachineRename {
        id: String,
        name: String,
    },
    MachineRemove {
        id: String,
    },
    MachineRetry {
        id: String,
    },
    TerminalOpen {
        session_id: String,
        cols: u64,
        rows: u64,
        request_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<ProjectCommand>,
    },
    ProjectCommands {
        session_id: String,
    },
    StopServer {
        session_id: String,
        port: u16,
    },
    TerminalAttach {
        terminal_id: String,
    },
    TerminalDetach {
        terminal_id: String,
    },
    TerminalInput {
        terminal_id: String,
        data: Secret,
    },
    TerminalResize {
        terminal_id: String,
        cols: u64,
        rows: u64,
    },
    TerminalClose {
        terminal_id: String,
    },
    /// the Tools page is opened; `again`: even the servers just read; `list`: only which there are
    Tools {
        #[serde(default, skip_serializing_if = "is_false")]
        again: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        list: bool,
    },
    /// signs in to a tool of the catalogue: a new connection each time
    AddTool {
        tool: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    AddServer {
        name: String,
        url: Secret,
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<Secret>,
        #[serde(skip_serializing_if = "Option::is_none")]
        header: Option<String>,
    },
    AddCommand {
        name: String,
        command: Secret,
    },
    ShareProject {
        root: String,
    },
    ImportServer {
        from: String,
        name: String,
    },
    Connection {
        id: String,
        r#do: ConnectionDo,
    },
    NameConnection {
        id: String,
        label: String,
    },
    RemoveServer {
        name: String,
    },
    ServerLogin {
        name: String,
        account: String,
    },
    ServerLoginCancel {
        name: String,
        account: String,
    },
    ServerLogout {
        name: String,
        account: String,
    },
    Unread {
        session_id: String,
    },
    /// a new session that goes on from this one's conversation before the message `before` (none: as it is now)
    Fork {
        session_id: String,
        before: Option<u64>,
    },
    PreviewRewind {
        session_id: String,
        before: u64,
    },
    Rewind {
        session_id: String,
        before: u64,
        files: bool,
    },
    UndoRewind {
        session_id: String,
    },
    /// asks the last message again; the answer before stays as another version
    Retry {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    ShowVersion {
        session_id: String,
        version: u64,
    },
    Git {
        session_id: String,
    },
    GitFiles {
        session_id: String,
        root: String,
        range: GitRange,
    },
    /// `id` comes back in `gitDone`
    GitAct {
        session_id: String,
        id: String,
        action: GitAction,
    },
    /// a linked pull request read in detail; `known`: what is known is enough if recent
    Pr {
        session_id: String,
        url: String,
        #[serde(default, skip_serializing_if = "is_false")]
        known: bool,
    },
    PrFiles {
        session_id: String,
        url: String,
    },
    PrAct {
        session_id: String,
        url: String,
        id: String,
        action: PrAction,
    },
    /// `another`: one more copy, for another account
    InstallMod {
        entry: String,
        #[serde(default, skip_serializing_if = "is_false")]
        another: bool,
    },
    UpdateMod {
        id: String,
    },
    /// with the variables it asked for, or with a connection of the Tools page
    ConnectMod {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        env: Option<Vec<ModEnvValue>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        connection: Option<String>,
    },
    DisconnectMod {
        id: String,
    },
    AllowModFiles {
        id: String,
        files: Vec<ModFileAsked>,
        allow: bool,
    },
    ModCall {
        id: String,
        call: String,
        operation: String,
        args: Secret<serde_json::Value>,
    },
    LinkTriggerKeys {
        id: String,
        keys: Vec<String>,
    },
    /// `all`: every device of the session
    Simulator {
        session_id: String,
        action: SimulatorAction,
        #[serde(default, skip_serializing_if = "is_false")]
        all: bool,
    },
    SimulatorInput {
        session_id: String,
        input: SimulatorInput,
        #[serde(default, skip_serializing_if = "is_false")]
        all: bool,
    },
    SimulatorApp {
        session_id: String,
        action: SimulatorAppAction,
    },
    SimulatorSettings {
        session_id: String,
        action: SimulatorSettingsAction,
    },
    ComputerForget {
        bundle_id: String,
    },
}
