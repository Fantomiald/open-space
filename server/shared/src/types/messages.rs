//! The messages of the WebSocket (shared/protocol.ts `ClientMessage` and `ServerMessage`), tagged on `t`. What each is
//! for is in that file. A variant holds the fields of its message under the same names.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::*;

words! { enum ForgetBranch { Merge = "merge", Keep = "keep", Discard = "discard" } }

/// What a page sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum ClientMessage {
    Create {
        options: Box<SessionOptions>,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
    },
    Conversations {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        query: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        machine: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
    Reply {
        session_id: String,
        request_id: String,
        answers: Record<String>,
    },
    Secrets {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        entries: Vec<SecretEntry>,
        #[serde(skip_serializing_if = "Option::is_none")]
        stored: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
        choice: LimitChoice,
        #[serde(skip_serializing_if = "Option::is_none")]
        sessions: Option<Vec<String>>,
    },
    SwitchProvider {
        session_id: String,
        to: Provider,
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
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        input: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        in_browser: bool,
    },
    PushSubscribe {
        subscription: PushSubscription,
    },
    PushUnsubscribe,
    ApnsRegister {
        token: Secret,
        sandbox: bool,
    },
    ApnsUnregister,
    ApnsActivity {
        token: Option<Secret>,
    },
    Preferences {
        preferences: Box<PartialPreferences>,
    },
    Onboard {
        preferences: Box<Preferences>,
    },
    SuggestRoots,
    FindApps,
    Forges,
    CheckSetup,
    TestNotification,
    PullRequest {
        session_id: String,
        url: String,
        watched: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
        seq: Num,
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
        branch: Option<ForgetBranch>,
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
        after: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Num>,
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
    /// in a session's folder (`session_id`), or in a folder of the launcher (`cwd`)
    FindPaths {
        id: Num,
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
    SearchText {
        id: Num,
        query: String,
        session_id: String,
    },
    Tune {
        session_id: String,
        #[serde(flatten)]
        change: TuneChange,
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
        command: String,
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
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        background: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
        value: Value,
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
        at: Num,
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
        #[serde(skip_serializing_if = "Option::is_none")]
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
        body: Option<String>,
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
        id: Num,
        query: String,
    },
    Costs {
        #[serde(skip_serializing_if = "Option::is_none")]
        fresh: Option<bool>,
    },
    Browser {
        session_id: String,
        lane: Num,
        action: BrowserAction,
    },
    BrowserInput {
        session_id: String,
        lane: Num,
        input: BrowserInput,
    },
    PointElement {
        session_id: String,
        lane: Num,
        x: Num,
        y: Num,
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
    MachineLink {
        /// the link a machine printed, its code in it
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
        cols: Num,
        rows: Num,
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        run: Option<ProjectCommand>,
    },
    ProjectCommands {
        session_id: String,
    },
    StopServer {
        session_id: String,
        port: Num,
    },
    TerminalAttach {
        terminal_id: String,
    },
    TerminalDetach {
        terminal_id: String,
    },
    TerminalInput {
        terminal_id: String,
        data: String,
    },
    TerminalResize {
        terminal_id: String,
        cols: Num,
        rows: Num,
    },
    TerminalClose {
        terminal_id: String,
    },
    Tools {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        again: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        list: bool,
    },
    AddTool {
        tool: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    AddServer {
        name: String,
        /// an address of the user's, which may carry a key
        url: Secret,
        /// the key of a server that signs nobody in, and the header it goes in: Authorization unless said
        #[serde(skip_serializing_if = "Option::is_none")]
        key: Option<Secret>,
        #[serde(skip_serializing_if = "Option::is_none")]
        header: Option<String>,
    },
    AddCommand {
        name: String,
        /// a program and its arguments, NAME=value words before it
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
    Fork {
        session_id: String,
        before: Option<Num>,
    },
    PreviewRewind {
        session_id: String,
        before: Num,
    },
    Rewind {
        session_id: String,
        before: Num,
        files: bool,
    },
    UndoRewind {
        session_id: String,
    },
    Retry {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    ShowVersion {
        session_id: String,
        version: Num,
    },
    Git {
        session_id: String,
    },
    GitFiles {
        session_id: String,
        root: String,
        range: GitRange,
    },
    GitAct {
        session_id: String,
        id: String,
        action: GitAction,
    },
    Pr {
        session_id: String,
        url: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
    InstallMod {
        entry: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        another: bool,
    },
    UpdateMod {
        id: String,
    },
    /// with variables (`env`) or with a connection of the Tools page, one of the two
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
        args: Value,
    },
    LinkTriggerKeys {
        id: String,
        keys: Vec<String>,
    },
    Simulator {
        session_id: String,
        action: SimulatorAction,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        all: bool,
    },
    SimulatorInput {
        session_id: String,
        input: SimulatorInput,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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

/// What the user typed for a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypedText {
    pub session_id: String,
    pub text: String,
}

/// What the server says: `machine` names the machine of what no prefixed id says it of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServerMessage {
    #[serde(flatten)]
    pub message: OwnMessage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloPush {
    pub key: String,
    pub on: bool,
}

/// The linked device a page is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloDevice {
    pub id: String,
    pub name: String,
    pub scope: DeviceScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<HelloPush>,
}

/// Who waits for a place among the live sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    pub title: String,
    pub since: Num,
}

words! { enum FileOutcome { Read = "read", Saved = "saved", Conflict = "conflict" } }
words! { enum ToastKind { Info = "info", Error = "error" } }

/// The first message of a page's connection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub claude: ClaudeInfo,
    pub roots: Vec<String>,
    pub sessions: Vec<SessionInfo>,
    pub commands: Vec<SlashCommand>,
    pub folder_commands: Record<Vec<SlashCommand>>,
    pub models: Vec<ModelChoice>,
    pub quota: Option<Quota>,
    pub build: String,
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub absence: Option<Option<Absence>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_at: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    pub crew: Vec<CrewMember>,
    pub preferences: Box<Preferences>,
    pub onboarded: bool,
    pub roots_locked: bool,
    pub claude_defaults: ClaudeDefaults,
    pub app_update: Option<AppUpdate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_status: Option<Record<WorkerSignIn>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_details: Option<Record<WorkerDetails>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_found: Option<Vec<String>>,
    /// the agents, and 'browser', that cannot run here for want of Node
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_node: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_questions: Option<Vec<LimitQuestion>>,
    pub browsers: Record<BrowserState>,
    pub browser_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machines: Option<Vec<MachineKnown>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mods: Option<Vec<ModInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editors: Option<Vec<EditorChoice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computers: Option<Record<ComputerState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer_support: Option<ComputerSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<HelloDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulators: Option<Record<SimulatorState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulator_apps: Option<Record<SimulatorApp>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulator_support: Option<SimulatorSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub android_support: Option<AndroidSupport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ios_folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_catalog: Option<Vec<CatalogMod>>,
}

/// A `ServerMessage` without the `machine` any of them may carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum OwnMessage {
    Machines {
        machines: Vec<MachineInfo>,
        linking: Option<MachineLinking>,
    },
    Machine(Box<MachineSnapshot>),
    Hello(Box<Hello>),
    WorkerStatus {
        workers: Record<WorkerSignIn>,
        #[serde(skip_serializing_if = "Option::is_none")]
        details: Option<Record<WorkerDetails>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        catalog_found: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        needs_node: Option<Vec<String>>,
    },
    LimitQuestions {
        questions: Vec<LimitQuestion>,
    },
    Absence {
        absence: Absence,
    },
    Took {
        mid: String,
    },
    Coming {
        bytes: Num,
    },
    DeviceScope {
        scope: DeviceScope,
    },
    Push {
        on: bool,
    },
    TrustNeeded {
        cwd: String,
        code: FolderCode,
    },
    Preferences {
        preferences: Box<Preferences>,
        roots: Vec<String>,
        onboarded: bool,
        claude_defaults: ClaudeDefaults,
    },
    RootSuggestions {
        suggestions: Vec<RootSuggestion>,
    },
    OtherApps {
        apps: Vec<OtherApp>,
        conversations: ConversationCounts,
        recent: Vec<Conversation>,
    },
    Setup {
        git: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        agents: Option<Record<AgentProgram>>,
    },
    AgentUpdate {
        cli: WorkerCli,
        update: ClaudeUpdate,
    },
    Forges {
        forges: Vec<ForgeStatus>,
    },
    Terminals {
        choices: Vec<TerminalChoice>,
    },
    TerminalTabs {
        available: bool,
        tabs: Vec<TerminalTab>,
    },
    /// its tab (`terminal_id`), or why none was opened (`error`)
    TerminalOpened {
        request_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        terminal_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    PointedElement {
        session_id: String,
        lane: Num,
        pick: bool,
        element: Option<PageElement>,
    },
    ProjectCommands {
        session_id: String,
        commands: Vec<ProjectCommand>,
    },
    DevServers {
        servers: Vec<DevServer>,
    },
    TerminalOutput {
        terminal_id: String,
        data: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        replay: Option<bool>,
    },
    Crew {
        crew: Vec<CrewMember>,
    },
    Agents {
        agents: Vec<LibraryAgent>,
    },
    Conversations {
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        query: Option<String>,
        conversations: Vec<Conversation>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        everywhere: bool,
    },
    FolderInfo {
        cwd: String,
        repo: Option<FolderRepo>,
    },
    StartPoints {
        cwd: String,
        points: StartPoints,
    },
    Branches {
        cwd: String,
        root: String,
        branches: Vec<BranchRow>,
        #[serde(skip_serializing_if = "Option::is_none")]
        failed: Option<Vec<String>>,
    },
    Session {
        session: Box<SessionInfo>,
    },
    Forgotten {
        session_id: String,
    },
    Ev {
        session_id: String,
        seq: Num,
        at: Num,
        ev: OfficeEvent,
    },
    Aside {
        session_id: String,
        aside: Option<Aside>,
    },
    Partial {
        session_id: String,
        who: String,
        text: String,
    },
    Log {
        session_id: String,
        events: Vec<LoggedEvent>,
        truncated: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        before: Option<Num>,
    },
    Commands {
        commands: Vec<SlashCommand>,
    },
    FolderCommands {
        cwd: String,
        commands: Vec<SlashCommand>,
    },
    Models {
        models: Vec<ModelChoice>,
    },
    Directories {
        directories: Vec<String>,
    },
    Claude {
        claude: ClaudeInfo,
    },
    ClaudeUpdate {
        update: ClaudeUpdate,
    },
    ClaudeAccount {
        account: ClaudeAccount,
    },
    Accounts {
        accounts: Vec<AccountInfo>,
    },
    AppUpdate {
        update: AppUpdate,
    },
    Changes {
        session_id: String,
        changes: SessionChanges,
    },
    Folder {
        session_id: String,
        folder: String,
        entries: Option<Vec<FileEntry>>,
    },
    File {
        session_id: String,
        file: SessionFile,
        outcome: FileOutcome,
    },
    Inspection {
        session_id: String,
        inspection: Inspection,
    },
    Quota {
        quota: Quota,
    },
    Notes {
        folder: String,
        files: Vec<NoteFile>,
    },
    Note {
        note: Note,
        outcome: FileOutcome,
    },
    NoteMatches {
        query: String,
        matches: Vec<NoteMatch>,
    },
    Automata {
        state: AutomataState,
    },
    AutomatonLog {
        run_id: String,
        events: Vec<LoggedEvent>,
        truncated: bool,
    },
    AutomatonEvents {
        run_id: String,
        events: Vec<LoggedEvent>,
    },
    Triggers {
        state: TriggersState,
    },
    Teams {
        state: TeamsState,
    },
    TeamError {
        error: String,
    },
    Keys {
        state: KeysState,
    },
    Memory {
        projects: Vec<String>,
        project: Option<String>,
        notes: Vec<MemoryNote>,
    },
    MemoryNote {
        project: String,
        name: String,
        text: String,
    },
    TriggerError {
        error: String,
    },
    AgentRoles {
        cwd: String,
        roles: Vec<AgentRole>,
    },
    SearchResults {
        id: Num,
        query: String,
        hits: Vec<SearchHit>,
    },
    Paths {
        id: Num,
        query: String,
        paths: Vec<PathEntry>,
    },
    /// where the files of a session's folder hold the query
    TextFound {
        id: Num,
        session_id: String,
        query: String,
        matches: Vec<TextPlace>,
        more: bool,
    },
    Costs {
        report: CostReport,
    },
    Mods {
        mods: Vec<ModInfo>,
    },
    ModCreated {
        id: String,
        session_id: String,
    },
    ModEnv {
        id: String,
        env: Record<Secret>,
    },
    ModStore {
        id: String,
        name: String,
        value: Value,
    },
    Toast {
        kind: ToastKind,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        r#ref: Option<String>,
        /// what was typed for a session of a machine and did not reach it: back in its field
        #[serde(skip_serializing_if = "Option::is_none")]
        back: Option<Vec<TypedText>>,
    },
    Logs {
        entries: Vec<LogEntry>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cleared: bool,
    },
    LogEntry {
        entry: LogEntry,
    },
    Browser {
        session_id: String,
        lane: Num,
        browser: Option<BrowserState>,
    },
    Computer {
        session_id: String,
        computer: Option<ComputerState>,
    },
    Devices {
        state: DevicesState,
    },
    Places {
        live: Num,
        max: Num,
        shared: Num,
        locked: bool,
        memory: Num,
        waiting: Vec<Waiting>,
    },
    MachineCut {
        id: String,
    },
    Tools {
        state: ToolsState,
    },
    Git {
        session_id: String,
        state: GitState,
    },
    GitStale {
        session_id: String,
    },
    GitFiles {
        session_id: String,
        root: String,
        range: GitRange,
        files: Vec<GitFile>,
    },
    GitDone {
        id: String,
        outcome: GitOutcome,
    },
    Pr {
        session_id: String,
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        detail: Option<PrDetail>,
        pilot: PrPilot,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    PrFiles {
        session_id: String,
        url: String,
        files: Vec<GitFile>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ModAnswer {
        call: String,
        answer: ModAnswer,
    },
    RewindPreview {
        session_id: String,
        before: Num,
        exchanges: Num,
        files: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    Simulator {
        session_id: String,
        simulator: Option<SimulatorState>,
    },
    SimulatorDevices {
        devices: Vec<SimulatorDevice>,
    },
    SimulatorElements {
        session_id: String,
        udid: String,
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
        app: Option<SimulatorApp>,
    },
    SimulatorSettings {
        session_id: String,
        settings: SimulatorSettings,
    },
    SimulatorLog {
        session_id: String,
        entries: Vec<AppLog>,
        cleared: bool,
    },
    InstalledApps {
        session_id: String,
        apps: Vec<InstalledApp>,
    },
    IosFolders {
        folders: Vec<String>,
    },
    ComputerApps {
        apps: Vec<ComputerApp>,
    },
    /// a message of another version, kept whole
    #[serde(untagged)]
    Other(Unread),
}
