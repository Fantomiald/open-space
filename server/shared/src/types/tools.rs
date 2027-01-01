//! What a session and the user use beside the thread: browsers, the Mac's apps, mods, bots, keys, the crew, costs
//! (shared/browser.ts, computer.ts, mods.ts, messengers.ts, secrets.ts, agents.ts, usage.ts, agent-usage.ts and the
//! small ones). What each field is for is in those files.

use serde::{Deserialize, Serialize};

use super::*;

// ── A session's browser ─────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserTab {
    pub id: String,
    pub url: String,
    pub title: String,
}

words! { enum BrowserFormat { Desktop = "desktop", Mobile = "mobile" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageSize {
    pub width: Num,
    pub height: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserState {
    pub tabs: Vec<BrowserTab>,
    pub active: Option<String>,
    pub format: BrowserFormat,
    pub size: Option<PageSize>,
    pub pointer: Option<BrowserPointer>,
    pub typing: bool,
    /// absent from a computer that runs an older version
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<bool>,
    #[serde(default, rename = "typingChecks", skip_serializing_if = "Option::is_none")]
    pub typing_checks: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserPointer {
    pub x: Num,
    pub y: Num,
    pub clicks: Num,
}

/// Where an element is in the picture of its page, as fractions of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElementBox {
    pub x: Num,
    pub y: Num,
    pub width: Num,
    pub height: Num,
}

/// An element of a page the user points at: `text`, for the agent, and `picture` (JPEG, base64) once picked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageElement {
    pub label: String,
    #[serde(rename = "box")]
    pub at: ElementBox,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserAction {
    Open,
    Navigate { url: String },
    Back,
    Forward,
    Reload,
    Stop,
    Tab { id: String },
    CloseTab { id: String },
    Format { format: BrowserFormat },
}

words! { enum MouseButton { Left = "left", Middle = "middle", Right = "right", None = "none" } }
words! { enum MouseEvent { Pressed = "mousePressed", Released = "mouseReleased", Moved = "mouseMoved" } }
words! { enum KeyEvent { Down = "keyDown", Up = "keyUp" } }

/// What the user does over the picture of the page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserInput {
    Mouse { r#type: MouseEvent, x: Num, y: Num, button: MouseButton, clicks: Num, modifiers: Num },
    Wheel { x: Num, y: Num, dx: Num, dy: Num },
    Key { r#type: KeyEvent, key: String, code: String, modifiers: Num },
    Text { text: String },
}

// ── The apps of the Mac ─────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerApp {
    pub bundle_id: String,
    pub name: String,
}

words! { enum ComputerPhase { Off = "off", Missing = "missing", Installing = "installing", Ready = "ready", Waiting = "waiting", Acting = "acting", Paused = "paused" } }
words! { enum ComputerMissing { System = "system", Install = "install", Screen = "screen", Accessibility = "accessibility" } }
words! {
    enum ComputerReason {
        New = "new", Files = "files", Passwords = "passwords", System = "system", Terminal = "terminal", Code = "code", Automation = "automation", Snowkite = "atrium",
    }
}
words! { enum ComputerHidden { Password = "password" } }
words! { enum ComputerSupport { Yes = "yes", NotMac = "notMac", OldMac = "oldMac" } }
words! { enum ComputerAnswer { Allow = "allow", Refuse = "refuse", Always = "always", Session = "session" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerCard {
    pub id: String,
    pub app: ComputerApp,
    pub once: bool,
    pub reason: ComputerReason,
    /// it may be agreed to for good: an ordinary app, alone to bear its identifier
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<bool>,
    /// with `once`: it may be agreed to for the session instead
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<bool>,
    /// what the agent wants to do
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<ComputerAsked>,
}

/// What the agent wants to do, as its card says it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ComputerAsked {
    Open,
    Look,
    Type {
        text: String,
    },
    Press {
        keys: String,
    },
    Click {
        button: String,
        double: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<ComputerPoint>,
    },
    Scroll {
        direction: String,
    },
}

/// A point in the pixels of a picture of this size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ComputerPoint {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputerState {
    pub on: bool,
    pub phase: ComputerPhase,
    pub app: Option<ComputerApp>,
    pub card: Option<ComputerCard>,
    pub holder: Option<String>,
    pub hidden: Option<ComputerHidden>,
    pub missing: Vec<ComputerMissing>,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

// ── Mods ────────────────────────────────────────────────────────────────────

words! {
    enum ModIcon {
        Puzzle = "puzzle", Chart = "chart", Bars = "bars", Coins = "coins", Timer = "timer", List = "list", Bell = "bell", Calendar = "calendar", Star = "star",
        Heart = "heart", Bolt = "bolt", Globe = "globe", Note = "note", Terminal = "terminal", Trophy = "trophy", Shield = "shield", Message = "message",
        Hourglass = "hourglass", PullRequest = "pull-request", Branch = "branch", Merge = "merge", Commit = "commit", Code = "code", Bug = "bug",
        Test = "test", Robot = "robot", Workflow = "workflow", Webhook = "webhook", Server = "server", Database = "database", Cloud = "cloud", Cpu = "cpu",
        Package = "package", Rocket = "rocket", Plug = "plug", Key = "key", Lock = "lock", Wrench = "wrench", Activity = "activity", Gauge = "gauge",
        Trend = "trend", Pie = "pie", Target = "target", Table = "table", Layers = "layers", Board = "board", Dashboard = "dashboard", Search = "search",
        Eye = "eye", Alert = "alert", Inbox = "inbox", Mail = "mail", Send = "send", Tasks = "tasks", Ticket = "ticket", Flag = "flag", Pin = "pin",
        Tag = "tag", Bookmark = "bookmark", Clock = "clock", Alarm = "alarm", Folder = "folder", File = "file", Book = "book", Link = "link",
        Briefcase = "briefcase", Building = "building", User = "user", Users = "users", Bulb = "bulb", Brain = "brain", Sparkles = "sparkles",
        Palette = "palette", Image = "image", Camera = "camera", Video = "video", Music = "music", Headphones = "headphones", Mic = "mic",
        Game = "game", Phone = "phone", Monitor = "monitor", Card = "card", Wallet = "wallet", Receipt = "receipt", Cart = "cart", Store = "store",
        Gift = "gift", Home = "home", Sun = "sun", Moon = "moon", Fire = "fire", Leaf = "leaf", Paw = "paw", Coffee = "coffee", Food = "food",
        Fitness = "fitness", School = "school", Car = "car", Plane = "plane", Map = "map", Compass = "compass",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModManifest {
    pub name: String,
    pub description: String,
    pub icon: ModIcon,
    /// a shipped logo or a PNG of its folder, which `ModInfo` gives as a picture
    pub logo: Option<String>,
    pub width: Num,
    pub height: Num,
    pub draft: bool,
    pub refresh: Num,
    pub env: Vec<ModEnvNeed>,
    pub trigger: Option<String>,
    pub pipeline: Option<String>,
    pub refresh_trigger: Option<String>,
    pub catalog: Option<ModOrigin>,
    /// the service its page works with, which the user connects it to
    pub connection: Option<ModService>,
    /// the files outside its folder its page asks to read and change, which the user allows first
    #[serde(default)]
    pub files: Vec<ModFile>,
    /// made to be shown in the banner
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub banner: bool,
}

/// A file a mod asks for: the name its page calls it by, its path (absolute or from the home) and what the mod says it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModFile {
    pub name: String,
    pub path: String,
    pub label: String,
}

// `ask`: no answer yet for where it leads; `closed`: Snowkite never opens it to a mod
words! { enum ModFileAccess { Ask = "ask", Allowed = "allowed", Denied = "denied", Closed = "closed", Missing = "missing" } }

/// Where a mod's file leads now, links followed, and what may be done with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModFileState {
    pub name: String,
    pub real: String,
    pub state: ModFileAccess,
}

/// A file as the user was shown it when answering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModFileAsked {
    pub name: String,
    pub real: String,
}

/// The mod of the catalogue a mod was installed from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModOrigin {
    pub id: String,
    pub version: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModEnvNeed {
    pub name: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<String>,
    /// not a secret, typed in clear
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
}

/// A mod its session is still writing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModMaking {
    pub request: String,
    pub at: Num,
    /// its page is no longer the starter
    pub written: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    #[serde(flatten)]
    pub manifest: ModManifest,
    pub id: String,
    pub folder: String,
    /// where its page is served, with the key that lets it in
    pub url: Secret,
    pub version: Num,
    pub unread: bool,
    pub data_at: Option<Num>,
    pub added_at: Num,
    pub opened: bool,
    pub env_set: Vec<String>,
    /// the connection of the Tools page the user gave it
    pub uses: Option<String>,
    /// it has what its service asks for
    pub connected: bool,
    /// one for each of its `files`
    #[serde(default)]
    pub file_states: Vec<ModFileState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub making: Option<ModMaking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made_in: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModEnvValue {
    pub name: String,
    pub value: Secret,
}

/// What the settings change in a mod.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSettings {
    pub name: String,
    pub description: String,
    pub icon: ModIcon,
    /// a shipped logo or a picture, `null` for none; left out, it stays as it is
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub logo: Option<Option<String>>,
    pub refresh: Num,
    pub refresh_trigger: Option<String>,
    pub env: Vec<ModEnvValue>,
}

// ── Messengers ──────────────────────────────────────────────────────────────

words! { enum MessengerKind { Telegram = "telegram", Discord = "discord", Slack = "slack" } }
words! { enum MessengerProblem { Token = "token", Elsewhere = "elsewhere", Network = "network", Chat = "chat" } }
words! { enum FollowMode { Follow = "follow", Unfollow = "unfollow", Mute = "mute" } }
words! { enum MessengerError { Token = "token", AppToken = "appToken", Model = "model", TooMany = "tooMany", Unknown = "unknown" } }

/// A bot as the page sees it: never its token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Messenger {
    pub id: String,
    pub kind: MessengerKind,
    pub name: String,
    pub username: Option<String>,
    /// where the user adds it to a server, once Discord said it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<String>,
    /// where the user opens its private chat
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    pub linked: bool,
    /// whoever sends it first gets the bot's chat
    pub link_code: Option<Secret>,
    pub all_sessions: bool,
    pub mark_relayed: bool,
    pub model: String,
    pub problem: Option<MessengerProblem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessengerInput {
    /// absent: Telegram
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<MessengerKind>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<Secret>,
    /// the second key of a Slack app, which opens its socket
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_token: Option<Secret>,
    pub all_sessions: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_relayed: Option<bool>,
    pub model: String,
}

// ── Keys ────────────────────────────────────────────────────────────────────

words! { enum PasteScope { Session = "session", Project = "project", All = "all" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecretEntry {
    pub name: String,
    pub value: Secret,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<PasteScope>,
}

words! { enum OfferScope { Project = "project", All = "all", Account = "account" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredOffer {
    pub name: String,
    pub scope: OfferScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// What an `os-secret ask` box shows besides the names to paste.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysCard {
    pub stored: Vec<StoredOffer>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
    /// a [`PasteScope`] by key name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Record<PasteScope>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_always: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub can_save: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

/// Where a key of the vault is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum VaultScope {
    Project { path: String },
    All,
    Trigger { id: String },
    Mod { id: String },
    Account { id: String },
    Tool { id: String },
}

words! { enum VaultScopeKind { Project = "project", All = "all", Trigger = "trigger", Mod = "mod", Account = "account", Tool = "tool" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastUsed {
    pub at: Num,
    pub by: String,
}

/// A key of the vault as the page sees it: never its value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredKey {
    pub id: String,
    pub name: String,
    pub scope: VaultScopeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    pub used_in: Vec<String>,
    /// the triggers it is linked to, by id
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triggers: Option<Vec<String>>,
    /// its value cannot be opened on this computer any more
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreadable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsaved: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<LastUsed>,
}

words! { enum KeyLinkProblem { Gone = "gone", Unreadable = "unreadable", OtherProject = "otherProject" } }
words! { enum KeyLinkScope { Project = "project", All = "all" } }

/// A saved key the user linked to a trigger: its name and scope, never its value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyLink {
    pub name: String,
    pub scope: KeyLinkScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<KeyLinkProblem>,
}

words! { enum KeysStorage { Keychain = "keychain", Windows = "windows", Linux = "linux", Memory = "memory" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unreachable {
    pub triggers: Record<Vec<String>>,
    pub mods: Record<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysState {
    pub storage: KeysStorage,
    pub keys: Vec<StoredKey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trashed_mods: Option<Record<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreachable: Option<Unreachable>,
}

// ── The crew ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub role: String,
    pub prompt: String,
    pub model: String,
    pub effort: OrEmpty<Effort>,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryAgent {
    #[serde(flatten)]
    pub agent: Agent,
    pub preset: bool,
    pub modified: bool,
}

words! {
    enum PresetId {
        Developer = "developer", CodeReviewer = "code-reviewer", QaTester = "qa-tester", Designer = "designer", Copywriter = "copywriter", Seo = "seo",
        Marketing = "marketing", Research = "research",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetWord {
    pub role: String,
}

/// The words of each preset, by [`PresetId`].
pub type PresetWords = Record<PresetWord>;

// ── What it costs ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: Num,
    pub output: Num,
    pub cache_write_5m: Num,
    pub cache_write_1h: Num,
    pub cache_read: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelDay {
    pub day: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    pub tokens: Tokens,
    pub turns: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectDay {
    pub day: String,
    pub project: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    pub tokens: Tokens,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelHour {
    pub hour: Num,
    pub project: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fast: bool,
    pub tokens: Tokens,
    pub turns: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveHour {
    pub day: String,
    pub hour: Num,
    pub minutes: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationSpan {
    pub id: String,
    pub project: String,
    pub start: Num,
    pub end: Num,
    pub minutes: Num,
    pub days: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RebuildDay {
    pub day: String,
    pub project: String,
    pub model: String,
    pub count: Num,
    pub usd: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostReport {
    pub generated_at: Num,
    pub scanning: bool,
    pub models: Vec<ModelDay>,
    pub projects: Vec<ProjectDay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent: Option<Vec<ModelHour>>,
    pub hours: Vec<ActiveHour>,
    pub conversations: Vec<ConversationSpan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuilds: Option<Vec<RebuildDay>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<AgentBucket>>,
}

/// One hour of turns of one folder on one agent and model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentBucket {
    pub hour: Num,
    pub provider: String,
    pub model: String,
    pub project: String,
    pub turns: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentTurn {
    pub at: Num,
    pub provider: String,
    pub model: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<Num>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRow {
    pub provider: String,
    pub model: String,
    pub turns: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<Num>,
}

// ── Small ones ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Absence {
    pub from: Num,
    pub to: Num,
}

words! {
    enum Capability {
        Protocol1 = "protocol-1", Seen1 = "seen-1", Apns1 = "apns-1", MobileUpdates1 = "mobile-updates-1", DeviceAllow1 = "device-allow-1",
        ActivityPush1 = "activity-push-1", Computer1 = "computer-1", Rewind1 = "rewind-1",
    }
}

/// The launch line of an added agent, split.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomCommand {
    /// what it sets before the program: keys, at times
    pub env: Record<Secret>,
    pub program: String,
    pub args: Vec<String>,
}

words! { enum CustomCommandError { Empty = "empty", Operator = "operator", Unclosed = "unclosed", NoProgram = "noProgram" } }

/// `ok` with the `command`, or not with the `error`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomCommandResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<CustomCommand>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CustomCommandError>,
}

/// A file or a folder of a session's folder, for "@".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PathEntry {
    pub path: String,
    pub folder: bool,
}

/// A file to open in an editor: `path` from `root`, a repository the session works in, else from the session's folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenedFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<Num>,
}

/// A line of a file that holds the text searched; `start` and `length`: where it is in `text`, in UTF-16 units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextPlace {
    pub path: String,
    pub line: Num,
    pub text: String,
    pub start: Num,
    pub length: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mention {
    pub start: Num,
    pub end: Num,
    pub name: String,
}
