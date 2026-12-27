//! The user's settings (`Preferences` of `shared/protocol.ts`), and the types only they hold. The same type reads them
//! and writes a change of some of them: what is not set is not written.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AccountsBrowser, AddedAgent, Dashboard, DevicePermissions, Effort, MergeMethod, ModSort, PermissionMode, TerminalKind, TerminalMode};

words!(Language { Fr = "fr", En = "en" });
words!(TimeFormat { Auto = "auto", H24 = "24h", H12 = "12h" });
words!(ThreadFont { Ui = "ui", System = "system", Inter = "inter", Jakarta = "jakarta", Mono = "mono" });
words!(WindowStyle {
    Classic = "classic",
    Light = "light",
    Terminal = "terminal",
    Catppuccin = "catppuccin",
    Dracula = "dracula",
    Tokyonight = "tokyonight",
    Nord = "nord",
    Gruvbox = "gruvbox",
    Rosepine = "rosepine",
    Nightowl = "nightowl",
    Onedark = "onedark",
    Github = "github",
    Monokai = "monokai",
    Hacker = "hacker",
    Custom = "custom",
});
words!(Isolate { Busy = "busy", Always = "always", Never = "never" });
words!(TagFallback { Suggest = "suggest", None = "none" });
words!(PushDetail { Discreet = "discreet", Name = "name", Full = "full" });
words!(CacheTtlChoice { Auto = "auto", FiveMinutes = "5m", OneHour = "1h" });
words!(CacheCostStyle { Usd = "usd", Times = "times" });
words!(ShortcutKind { Pipeline = "pipeline", Trigger = "trigger", Command = "command", Snippet = "snippet", Session = "session" });
words!(SendKey { Enter = "enter", Mod = "mod" });
words!(ThreadSize { Small = "small", Medium = "medium", Large = "large", Larger = "larger" });
words!(ThreadWidth { Narrow = "narrow", Medium = "medium", Full = "full" });
words!(Banner { Aquarium = "aquarium", Train = "train", Kite = "kite" });
words!(BannerPlace { Bottom = "bottom", Top = "top" });
words!(GitModel { Haiku = "haiku", Sonnet = "sonnet", Opus = "opus" });
words!(WorkflowSize { Small = "small", Medium = "medium", Large = "large", Unrestricted = "unrestricted" });
words!(InboundPolicy { Accept = "accept", Hold = "hold", Refuse = "refuse" });
words!(GitStyle { Repo = "repo", Conventional = "conventional", Short = "short" });
words!(SessionLayout { Windows = "windows", Tabs = "tabs" });
words!(
    /// The pages of the rail that can be hidden.
    RailPage { Pipelines = "pipelines", Automata = "automata", Tools = "tools", Mods = "mods", Dashboards = "dashboards" }
);

/// The six colours of a style of one's own, and some more.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomStyle {
    pub bg: String,
    pub surface: String,
    pub border: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedStyle {
    pub id: String,
    pub name: String,
    pub colors: CustomStyle,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTag {
    pub name: String,
    pub hint: String,
    /// the colour chosen for it, one of the twelve; none: the one of its name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hue: Option<u8>,
}

/// The commands of a repository, run when a worktree of it is made and before it goes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectScripts {
    pub setup: String,
    pub archive: String,
}

/// A prompt or a terminal command ("!…") kept under a name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub id: String,
    pub name: String,
    pub text: String,
}

partial!(
    /// Claude Code's own settings for Snowkite's sessions; what is not set is Claude Code's.
    ClaudeSettings {
        always_thinking_enabled: bool,
        auto_compact_enabled: bool,
        auto_continue_at_usage_limit: bool,
        enable_workflows: bool,
        workflow_keyword_trigger_enabled: bool,
        enable_artifact: bool,
        use_auto_mode_during_plan: bool,
        output_style: String,
        language: String,
        workflow_size_guideline: WorkflowSize,
        cross_session_inbound: InboundPolicy,
    }
);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeDefaults {
    pub current: ClaudeSettings,
    pub output_styles: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListSection {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListSections {
    pub sections: Vec<ListSection>,
    pub placed: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<String>>,
}

words!(RulePrState { Open = "open", Draft = "draft", Approved = "approved", Changes = "changes", Merged = "merged", Closed = "closed", None = "none" });
words!(RulePrTarget { Any = "any", Main = "main", Staging = "staging" });
words!(RuleRunState { Working = "working", Waiting = "waiting", Idle = "idle" });
words!(RuleTextField { Title = "title", Branch = "branch", Message = "message" });
words!(RuleActionKind { Add = "add", Remove = "remove", Section = "section" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RuleCondition {
    Repo {
        #[serde(default)]
        repos: Vec<String>,
    },
    Text {
        #[serde(default)]
        text: String,
        #[serde(default)]
        fields: Vec<RuleTextField>,
    },
    Pr {
        #[serde(default)]
        state: RulePrState,
        #[serde(default)]
        target: RulePrTarget,
    },
    Run {
        #[serde(default)]
        state: RuleRunState,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleAction {
    pub kind: RuleActionKind,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TagRule {
    pub id: String,
    pub on: bool,
    pub when: Vec<RuleCondition>,
    pub actions: Vec<RuleAction>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusGroup {
    pub on: bool,
    pub repos: Vec<String>,
    pub rows: Vec<TagRule>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TagRules {
    pub rules: Vec<TagRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusGroup>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RailShortcut {
    pub kind: ShortcutKind,
    pub id: String,
}

partial!(Preferences {
    codex_worker: bool,
    codex_model: String,
    gemini_worker: bool,
    gemini_model: String,
    kimi_worker: bool,
    kimi_model: String,
    opencode_worker: bool,
    opencode_model: String,
    terminal: TerminalKind,
    terminal_mode: TerminalMode,
    notifications: bool,
    roots: Vec<String>,
    max_live: u64,
    default_folder: String,
    model: String,
    permission_mode: PermissionMode,
    agent_note: String,
    auto_tag: bool,
    auto_tag_rule: String,
    saved_tags: Vec<SavedTag>,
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
    language: Language,
    copy_on_select: bool,
    auto_pip: bool,
    agent_cursor: bool,
    effort: Effort,
    claude: ClaudeSettings,
    time_format: TimeFormat,
    timestamps: bool,
    turn_duration: bool,
    detailed_actions: bool,
    prompt_suggestions: bool,
    reduce_motion: bool,
    window_style: WindowStyle,
    custom_styles: Vec<SavedStyle>,
    custom_style_id: String,
    style_overrides: BTreeMap<String, CustomStyle>,
    thread_font: ThreadFont,
    terminal_thread: bool,
    aquarium: bool,
    idle_compact: u64,
    isolate: Isolate,
    accounts_browser: AccountsBrowser,
    kept_sites: Vec<String>,
    account_fallback: bool,
    automata_account: String,
    default_account: String,
    dashboards: Vec<Dashboard>,
    list_sections: ListSections,
    tag_rules: TagRules,
    rail_mods: Vec<String>,
    rail_shortcuts: Vec<RailShortcut>,
    automata_paused: bool,
    run_permission_minutes: u64,
    provider_fallback: bool,
    provider_fallback_order: Vec<String>,
    image_agent: String,
    image_relay: bool,
    default_provider: String,
    agents: Vec<AddedAgent>,
    shortcuts: BTreeMap<String, String>,
    cache_timer: bool,
    cache_ttl: CacheTtlChoice,
    cache_lead: u64,
    cache_cost_limit: f64,
    cache_cost_style: CacheCostStyle,
    forges: BTreeMap<String, bool>,
    git_suggest: bool,
    git_style: GitStyle,
    git_rule: String,
    git_pull_rule: String,
    git_review: bool,
    git_merge: MergeMethod,
    session_layout: SessionLayout,
    tabs_by_section: bool,
    quiet_tabs: u64,
    restore_tabs: bool,
    next_after_answer: bool,
    keep_checkpoints: bool,
    mod_sort: ModSort,
    rail_hidden: Vec<RailPage>,
    /// the user's servers each account's sessions start without, by account id
    hidden_servers: BTreeMap<String, Vec<String>>,
    /// the connection each account or agent uses of each tool, by runner then tool name
    tool_uses: BTreeMap<String, BTreeMap<String, String>>,
    /// the pictures chosen for the user's own servers
    tool_logos: BTreeMap<String, String>,
    /// the accounts and agents that never take over, nor are offered at a limit
    relays_off: Vec<String>,
    /// what the last cleaning of the caches freed, in bytes
    caches_freed: f64,
    // the settings of the app (shared/app-preferences.ts), read through rules::app_preferences
    notify_asks: bool,
    notify_done: bool,
    notify_errors: bool,
    keep_awake: bool,
    lid_awake: bool,
    confirm_quit: bool,
    auto_update: bool,
    send_key: SendKey,
    thread_size: ThreadSize,
    thread_width: ThreadWidth,
    banner: Banner,
    banner_place: BannerPlace,
    git_model: GitModel,
    git_draft: bool,
    branch_prefix: String,
    worktrees_folder: String,
    clean_worktrees_days: u64,
    clean_caches: bool,
    project_scripts: BTreeMap<String, ProjectScripts>,
    snippets: Vec<Snippet>,
});

impl Preferences {
    /// What main starts the settings it added with (`default_preferences`, server/src/settings/preferences.rs): what a screen takes for
    /// those not said. `modSort` and the lists and maps have none: left out, they are empty.
    pub fn added_by_main() -> Self {
        Self {
            git_suggest: Some(true),
            git_style: Some(GitStyle::Repo),
            git_rule: Some(String::new()),
            git_pull_rule: Some(String::new()),
            git_review: Some(true),
            git_merge: Some(MergeMethod::default()),
            session_layout: Some(SessionLayout::Windows),
            tabs_by_section: Some(true),
            quiet_tabs: Some(0),
            restore_tabs: Some(true),
            next_after_answer: Some(false),
            keep_checkpoints: Some(true),
            ..Self::default()
        }
    }
}
