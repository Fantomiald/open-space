//! The user's settings and what they hold (shared/protocol.ts `Preferences`, providers, tags, rules, styles, dashboards).

use serde::{Deserialize, Serialize};

use super::*;

words! { enum TerminalKind { Cmd = "cmd", Powershell = "powershell", GitBash = "git-bash" } }
words! { enum TerminalMode { External = "external", Internal = "internal" } }
words! { enum EditorKind { Vscode = "vscode", Cursor = "cursor", Zed = "zed" } }
words! { enum OpenTarget { Folder = "folder", Vscode = "vscode", Cursor = "cursor", Zed = "zed" } }
words! { enum ShellFamily { Cmd = "cmd", Powershell = "powershell", Posix = "posix" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalChoice {
    pub id: TerminalKind,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorChoice {
    pub id: EditorKind,
    pub name: String,
}

/// One shell of the integrated terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalTab {
    pub id: String,
    pub session_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<ShellFamily>,
    /// the project's command it runs, by its name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

words! { enum Language { Fr = "fr", En = "en" } }
words! { enum TimeFormat { Auto = "auto", H24 = "24h", H12 = "12h" } }
words! {
    enum WindowStyle {
        Classic = "classic", Light = "light", Githublight = "githublight", Latte = "latte", Dawn = "dawn", Gruvboxlight = "gruvboxlight",
        Terminal = "terminal", Catppuccin = "catppuccin", Dracula = "dracula", Tokyonight = "tokyonight", Nord = "nord",
        Gruvbox = "gruvbox", Rosepine = "rosepine", Nightowl = "nightowl", Onedark = "onedark", Github = "github", Monokai = "monokai", Hacker = "hacker", Custom = "custom",
    }
}
words! { enum ThreadFont { Ui = "ui", System = "system", Inter = "inter", Jakarta = "jakarta", Mono = "mono" } }
words! { enum CacheTtlChoice { Auto = "auto", FiveMinutes = "5m", OneHour = "1h" } }
words! { enum CacheCostStyle { Usd = "usd", Times = "times" } }

// ── Agents (shared/providers.ts) ────────────────────────────────────────────

words! { enum BuiltInCli { Codex = "codex", Gemini = "gemini", Kimi = "kimi", Opencode = "opencode" } }
/// "custom" or `acp-<id>`: an agent the user added.
pub type AddedCli = String;
/// A built-in agent's id or an added one's.
pub type WorkerCli = String;
/// A [`WorkerCli`] or "claude".
pub type Provider = String;
/// Who may take over at a usage limit: a [`Provider`] or `account:<id>`.
pub type Relay = String;

words! { enum ImageAgentChoice { Codex = "codex", Gemini = "gemini", Kimi = "kimi", Opencode = "opencode", Auto = "auto", Off = "off" } }
words! { enum AskMode { Manual = "manual", AcceptEdits = "acceptEdits", Auto = "auto" } }
words! {
    enum ProviderCapability {
        Effort = "effort", FastMode = "fastMode", Ultracode = "ultracode", Account = "account", Remote = "remote", Duplicate = "duplicate", Aside = "aside",
        Views = "views", Suggestions = "suggestions", CacheTimer = "cacheTimer", Compact = "compact", Chrome = "chrome", Testers = "testers",
        ResumeList = "resumeList", Roles = "roles", Restrict = "restrict", SlashCommands = "slashCommands",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallCommands {
    pub unix: String,
    pub windows: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub name: String,
    pub sign_in: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallCommands>,
}

/// An agent the user added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddedAgent {
    pub id: AddedCli,
    pub name: String,
    /// its launch line, which may set keys in its environment; absent on a linked device
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Secret>,
    pub on: bool,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerOptionValue {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerOption {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub current: String,
    pub values: Vec<WorkerOptionValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogInstall {
    pub unix: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<String>,
}

/// An agent of the ACP registry Snowkite knows how to start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogAgent {
    pub id: String,
    pub name: String,
    pub command: String,
    pub site: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install: Option<CatalogInstall>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub logo: bool,
}

/// The settings of each built-in agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerPreferences {
    pub codex_worker: bool,
    pub codex_model: String,
    pub gemini_worker: bool,
    pub gemini_model: String,
    pub kimi_worker: bool,
    pub kimi_model: String,
    pub opencode_worker: bool,
    pub opencode_model: String,
}

// ── Accounts (shared/api-accounts.ts) ───────────────────────────────────────

words! {
    enum ApiProvider { Anthropic = "anthropic", Deepseek = "deepseek", Openrouter = "openrouter", Bedrock = "bedrock", Ollama = "ollama", Lmstudio = "lmstudio", Custom = "custom" }
}
words! { enum ModelAlias { Opus = "opus", Sonnet = "sonnet", Haiku = "haiku" } }
words! { enum ApiError { Provider = "provider", Url = "url", Region = "region", Model = "model", Budget = "budget" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiModels {
    pub opus: String,
    pub sonnet: String,
    pub haiku: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountApi {
    pub provider: ApiProvider,
    pub url: String,
    pub region: String,
    pub models: ApiModels,
    pub budget: Num,
}

// ── Claude Code's own settings (shared/claude-settings.ts) ──────────────────

words! {
    enum ClaudeSwitch {
        AlwaysThinkingEnabled = "alwaysThinkingEnabled", AutoCompactEnabled = "autoCompactEnabled", AutoContinueAtUsageLimit = "autoContinueAtUsageLimit",
        EnableWorkflows = "enableWorkflows", WorkflowKeywordTriggerEnabled = "workflowKeywordTriggerEnabled", EnableArtifact = "enableArtifact",
        UseAutoModeDuringPlan = "useAutoModeDuringPlan",
    }
}
words! { enum WorkflowSize { Small = "small", Medium = "medium", Large = "large", Unrestricted = "unrestricted" } }
words! { enum InboundPolicy { Accept = "accept", Hold = "hold", Refuse = "refuse" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub always_thinking_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_compact_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_continue_at_usage_limit: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_workflows: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_keyword_trigger_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_artifact: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_auto_mode_during_plan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_size_guideline: Option<WorkflowSize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cross_session_inbound: Option<InboundPolicy>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeDefaults {
    pub current: ClaudeSettings,
    pub output_styles: Vec<String>,
}

/// A note the agents of a project share, as Settings > Memory lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryNote {
    /// its file
    pub name: String,
    pub title: String,
    pub description: String,
    /// who wrote it
    pub agent: Provider,
    pub at: Num,
}

// ── Styles (shared/custom-style.ts) ─────────────────────────────────────────

words! { enum CustomStyleKey { Bg = "bg", Surface = "surface", Border = "border", Text = "text", Muted = "muted", Accent = "accent" } }
words! {
    enum MoreStyleKey {
        Floor = "floor", Nav = "nav", Work = "work", Head = "head", Field = "field", Canvas = "canvas", Node = "node", Secondary = "secondary",
        AccentText = "accentText", Focus = "focus", Permission = "permission", Reply = "reply", Working = "working", Error = "error", Idle = "idle", Peer = "peer", Compact = "compact",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomStyle {
    pub bg: String,
    pub surface: String,
    pub border: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    /// by [`MoreStyleKey`]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<Record<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStyle {
    pub id: String,
    pub name: String,
    pub colors: CustomStyle,
}

// ── What is behind Snowkite (shared/wallpapers.ts) ──────────────────────────

words! { enum WallpaperVersion { Auto = "auto", Light = "light", Dark = "dark" } }

/// A picture of the user's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWallpaper {
    pub id: String,
    pub name: String,
}

// ── Dashboards (shared/dashboards.ts, dashboard-grid.ts) ────────────────────

/// One mod on a dashboard, in grid cells.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashboardTile {
    pub r#mod: String,
    pub x: Num,
    pub y: Num,
    pub w: Num,
    pub h: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dashboard {
    pub id: String,
    pub name: String,
    pub tiles: Vec<DashboardTile>,
}

/// A tile as asked by an agent: only the mod is needed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AskedTile {
    pub r#mod: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<Num>,
}

// ── Sections, tags and rules ────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListSection {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListSections {
    pub sections: Vec<ListSection>,
    /// session, `run:<id>`, pipeline or automation -> section, the latest placed last
    pub placed: Record<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagsByHand {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTag {
    pub name: String,
    pub hint: String,
    /// its colour, one of the twelve
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<Num>,
}

words! { enum TagFallback { Suggest = "suggest", None = "none" } }

words! { enum RulePrState { Open = "open", Draft = "draft", Approved = "approved", Changes = "changes", Merged = "merged", Shipped = "shipped", Closed = "closed", None = "none" } }
words! { enum RulePrTarget { Any = "any", Main = "main", Staging = "staging" } }
words! { enum RuleRunState { Working = "working", Waiting = "waiting", Idle = "idle" } }
words! { enum RuleTextField { Title = "title", Branch = "branch", Message = "message" } }
words! { enum RuleConditionKind { Repo = "repo", Text = "text", Pr = "pr", Run = "run" } }
words! { enum RuleActionKind { Add = "add", Remove = "remove", Section = "section" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RuleCondition {
    Repo { repos: Vec<String> },
    Text { text: String, fields: Vec<RuleTextField> },
    Pr { state: RulePrState, target: RulePrTarget },
    Run { state: RuleRunState },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleAction {
    pub kind: RuleActionKind,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagRule {
    pub id: String,
    pub on: bool,
    pub when: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusGroup {
    pub on: bool,
    pub repos: Vec<String>,
    pub rows: Vec<TagRule>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TagRules {
    pub rules: Vec<TagRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeRepo {
    pub root: String,
    pub main: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulePullRequest {
    pub state: PullRequestState,
    pub review: ReviewState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shipped: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BranchName {
    pub branch: String,
}

/// What the rules look at in a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSubject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<CodeRepo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<BranchName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_requests: Option<Vec<RulePullRequest>>,
    pub state: SessionState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resting: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual: Option<Manual>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleOutcome {
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeenRepo {
    pub main: String,
    pub count: Num,
    pub copies: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeenFolder {
    pub folder: String,
    pub count: Num,
    pub repos: Vec<SeenRepo>,
}

// ── The bar and the keyboard ────────────────────────────────────────────────

words! { enum RailShortcutKind { Pipeline = "pipeline", Trigger = "trigger", Command = "command", Session = "session" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RailShortcut {
    pub kind: RailShortcutKind,
    pub id: String,
}

words! {
    enum ShortcutAction {
        Search = "search", OpenFile = "openFile", SearchFiles = "searchFiles", Settings = "settings", Usage = "usage", Terminal = "terminal", ThreadSearch = "threadSearch", NewSession = "newSession",
        QuickSession = "quickSession", TagSession = "tagSession", NextWaiting = "nextWaiting", LastTab = "lastTab", Dictate = "dictate", WindowLeft = "windowLeft", WindowRight = "windowRight", WindowZoom = "windowZoom",
        NextSession = "nextSession", PreviousSession = "previousSession", PreviousAsk = "previousAsk", NextAsk = "nextAsk", FocusMessage = "focusMessage", RenameSession = "renameSession",
        PinSession = "pinSession", RestSession = "restSession", CloseSession = "closeSession", Changes = "changes", Files = "files", Browser = "browser",
    }
}

/// A combo by [`ShortcutAction`].
pub type Shortcuts = Record<String>;

/// How the modifiers are written on a computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyNames {
    pub r#mod: String,
    pub alt: String,
    pub shift: String,
    pub mac: bool,
}

words! { enum RailPage { Swarm = "swarm", Pipelines = "pipelines", Automata = "automata", Tools = "tools", Mods = "mods", Dashboards = "dashboards" } }
words! { enum GitStyle { Repo = "repo", Conventional = "conventional", Short = "short" } }
words! { enum SessionLayout { Windows = "windows", Tabs = "tabs" } }

/// The user's MCP servers each account's sessions start without, by account id.
pub type HiddenServers = Record<Vec<String>>;
/// The connection each account or agent uses of each tool, by runner then tool name.
pub type ToolUses = Record<Record<String>>;
/// The pictures chosen for the user's own servers, by server name.
pub type ToolLogos = Record<String>;

// ── The settings ────────────────────────────────────────────────────────────

// ── The app's own settings (shared/app-preferences.ts) ─────────────────────

words! { enum SendKey { Enter = "enter", Mod = "mod" } }
words! { enum ThreadSize { Small = "small", Medium = "medium", Large = "large", Larger = "larger" } }
words! { enum ThreadWidth { Narrow = "narrow", Medium = "medium", Full = "full" } }
words! { enum Banner { Aquarium = "aquarium", Train = "train", Kite = "kite" } }
words! { enum NotchSize { Small = "small", Medium = "medium", Large = "large" } }
words! { enum NotchOpens { Never = "never", Asks = "asks", All = "all" } }
words! { enum BannerPlace { Bottom = "bottom", Top = "top" } }
words! { enum AppIcon { Dark = "dark", Light = "light", Graphite = "graphite", Midnight = "midnight", Ember = "ember" } }
words! { enum GitModel { Haiku = "haiku", Sonnet = "sonnet", Opus = "opus" } }

/// The settings of a repository: its commands (one as its worktree is made, one before it goes), and what its sessions start on.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectScripts {
    pub setup: String,
    pub archive: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<String>,
    /// what the queue runs before it merges a branch, stopped after `check_minutes` (left out: 20)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    #[serde(rename = "checkMinutes", default, skip_serializing_if = "Option::is_none")]
    pub check_minutes: Option<Num>,
    /// what its new sessions start on, and how; left out: as any other
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    /// a model of `provider`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(rename = "permissionMode", default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

/// A command a project offers to run in a terminal tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectCommand {
    pub name: String,
    pub command: String,
}

/// A server a session's own programs listen with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevServer {
    pub session_id: String,
    pub port: Num,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

/// `AppPreferences` is part of [`Preferences`].
pub type AppPreferences = Preferences;

/// `Preferences`, and the `Partial<Preferences>` of a message that changes some of them.
macro_rules! preferences {
    (
        required { $($(#[$required_meta:meta])* $required:ident: $required_type:ty,)+ }
        optional { $($(#[$optional_meta:meta])* $optional:ident: $optional_type:ty,)+ }
    ) => {
        /// The user's settings. What each is for is in shared/protocol.ts.
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct Preferences {
            $($(#[$required_meta])* pub $required: $required_type,)+
            $($(#[$optional_meta])* #[serde(skip_serializing_if = "Option::is_none")] pub $optional: Option<$optional_type>,)+
        }

        /// `Partial<Preferences>`: every setting may be left out.
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct PartialPreferences {
            $(#[serde(skip_serializing_if = "Option::is_none")] pub $required: Option<$required_type>,)+
            $(#[serde(skip_serializing_if = "Option::is_none")] pub $optional: Option<$optional_type>,)+
        }
    };
}

preferences! {
    required {
        codex_worker: bool,
        codex_model: String,
        gemini_worker: bool,
        gemini_model: String,
        kimi_worker: bool,
        kimi_model: String,
        opencode_worker: bool,
        opencode_model: String,
        notifications: bool,
        roots: Vec<String>,
        default_folder: String,
        model: String,
        permission_mode: PermissionMode,
        agent_note: String,
        auto_tag: bool,
        auto_tag_rule: String,
        saved_tags: Vec<SavedTag>,
        tag_colors: bool,
        auto_tag_fallback: TagFallback,
        sections_by_tag: bool,
        pipeline_news: bool,
        absence_recap: bool,
        remote_by_default: bool,
        phone_access: bool,
        tailscale_trust: bool,
        device_permissions: DevicePermissions,
        push_detail: PushDetail,
        journal_folder: String,
        favorite_notes: Vec<String>,
        automata_folder: String,
        hooks_address: String,
        copy_on_select: bool,
        auto_pip: bool,
        agent_cursor: bool,
        effort: OrEmpty<Effort>,
        claude: ClaudeSettings,
        time_format: TimeFormat,
        timestamps: bool,
        turn_duration: bool,
        detailed_actions: bool,
        prompt_suggestions: bool,
        reduce_motion: bool,
        window_style: WindowStyle,
        thread_font: ThreadFont,
        terminal_thread: bool,
        aquarium: bool,
        idle_compact: Num,
        isolate: IsolateMode,
        accounts_browser: AccountsBrowser,
        kept_sites: Vec<String>,
        account_fallback: bool,
        automata_account: String,
        default_account: String,
        automata_paused: bool,
        run_permission_minutes: Num,
        provider_fallback: bool,
        provider_fallback_order: Vec<Relay>,
        image_agent: ImageAgentChoice,
        image_relay: bool,
        cache_timer: bool,
        cache_ttl: CacheTtlChoice,
        cache_lead: Num,
        cache_cost_limit: Num,
        cache_cost_style: CacheCostStyle,
        notify_asks: bool,
        notify_done: bool,
        notify_errors: bool,
        keep_awake: bool,
        lid_awake: bool,
        confirm_quit: bool,
        notch: bool,
        notch_opens: NotchOpens,
        notch_size: NotchSize,
        auto_update: bool,
        send_key: SendKey,
        thread_size: ThreadSize,
        thread_width: ThreadWidth,
        banner: Banner,
        banner_place: BannerPlace,
        app_icon: AppIcon,
        git_model: GitModel,
        git_draft: bool,
        branch_prefix: String,
        worktrees_folder: String,
        clean_worktrees_days: Num,
        clean_caches: bool,
        // by the path of each repository's main checkout
        project_scripts: Record<ProjectScripts>,
    }
    optional {
        terminal: TerminalKind,
        terminal_mode: TerminalMode,
        max_live: Num,
        language: Language,
        custom_styles: Vec<SavedStyle>,
        custom_style_id: String,
        // by [`WindowStyle`]
        style_overrides: Record<CustomStyle>,
        // one of those Snowkite comes with, one of the user's, or ''
        wallpaper: String,
        wallpapers: Vec<SavedWallpaper>,
        wallpaper_version: WallpaperVersion,
        // in percent; absent: 100
        panel_opacity: Num,
        // the mod shown in the banner, or '' for the one of `banner`
        banner_mod: String,
        dashboards: Vec<Dashboard>,
        list_sections: ListSections,
        // of the pipelines and the automations, by their ids
        automation_sections: ListSections,
        tag_rules: TagRules,
        rail_mods: Vec<String>,
        rail_shortcuts: Vec<RailShortcut>,
        default_provider: Provider,
        agents: Vec<AddedAgent>,
        shortcuts: Shortcuts,
        // by [`Forge`]
        forges: Record<bool>,
        // what a settings file or a page from before them leaves out; the server always has a value of each but the last six
        git_suggest: bool,
        git_style: GitStyle,
        git_rule: String,
        git_pull_rule: String,
        git_review: bool,
        // '' : as the repository says
        git_merge: OrEmpty<MergeMethod>,
        session_layout: SessionLayout,
        tabs_by_section: bool,
        quiet_tabs: Num,
        restore_tabs: bool,
        next_after_answer: bool,
        keep_checkpoints: bool,
        resume_work: bool,
        share_memory: bool,
        mod_sort: ModSort,
        rail_hidden: Vec<RailPage>,
        hidden_servers: HiddenServers,
        tool_uses: ToolUses,
        tool_logos: ToolLogos,
        relays_off: Vec<Relay>,
        // bytes, written by the server alone
        caches_freed: Num,
    }
}
