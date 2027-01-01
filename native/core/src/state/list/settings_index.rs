//! Every setting by its row, in its part of the settings (src/state/settings-index.ts): the settings' own search and
//! the search palette find them here by their words.

use crate::protocol::DeviceScope;
use crate::state::store::scope::{can, can_set, is_device, is_limited};
use crate::words::t;

/// The parts of the settings, in the order of its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Office,
    Sessions,
    Memory,
    Claude,
    Browser,
    Tags,
    Folders,
    Worktrees,
    Git,
    Accounts,
    Connections,
    Devices,
    Keys,
    Usage,
    Shortcuts,
    Logs,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 18] = [
        Self::General,
        Self::Office,
        Self::Sessions,
        Self::Memory,
        Self::Claude,
        Self::Browser,
        Self::Tags,
        Self::Folders,
        Self::Worktrees,
        Self::Git,
        Self::Accounts,
        Self::Connections,
        Self::Devices,
        Self::Keys,
        Self::Usage,
        Self::Shortcuts,
        Self::Logs,
        Self::About,
    ];

    /// The page's name for it.
    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Office => "office",
            Self::Sessions => "sessions",
            Self::Memory => "memory",
            Self::Tags => "tags",
            Self::Git => "git",
            Self::Claude => "claude",
            Self::Browser => "browser",
            Self::Worktrees => "worktrees",
            Self::Accounts => "accounts",
            Self::Folders => "folders",
            Self::Connections => "connections",
            Self::Devices => "devices",
            Self::Keys => "keys",
            Self::Usage => "usage",
            Self::Shortcuts => "shortcuts",
            Self::Logs => "logs",
            Self::About => "about",
        }
    }
}

/// The rows one system alone has.
const MAC_ROWS: [&str; 3] = ["computerApps", "lidAwake", "appIcon"];
const WINDOWS_ROW: &str = "terminal";

/// What a row changes: a setting, a message it sends, nothing of the server's (this window's own, or only shown), the
/// computer or the phone.
#[derive(Clone, Copy)]
enum Need {
    Set(&'static str),
    Send(&'static str),
    Nothing,
    /// shown on a window of this computer only, or a phone with full access
    Desktop,
    /// shown on a linked phone only: what is about the phone itself
    Phone,
}

struct Row {
    key: &'static str,
    section: SettingsSection,
    need: Need,
    /// its title and hint, in the language shown
    words: fn() -> (&'static str, &'static str),
}

macro_rules! hint {
    ($field:ident) => {
        ""
    };
    ($field:ident hinted) => {
        t().settings.prefs.rows.$field.hint
    };
}

macro_rules! rows {
    ($($field:ident $key:literal $section:ident $need:expr $(, $hinted:ident)?;)*) => {
        &[$(Row { key: $key, section: SettingsSection::$section, need: { use Need::*; $need }, words: || (t().settings.prefs.rows.$field.title, hint!($field $($hinted)?)) }),*]
    };
}

/// Where each row lives. A section without rows (keys, usage, shortcuts, logs) is found by its own name.
static ROWS: &[Row] = rows! {
    language "language" General Set("language"), hinted;
    time_format "timeFormat" General Set("timeFormat"), hinted;
    send_key "sendKey" General Set("sendKey"), hinted;
    copy_on_select "copyOnSelect" General Set("copyOnSelect"), hinted;
    next_after_answer "nextAfterAnswer" General Set("nextAfterAnswer"), hinted;
    notify_asks "notifyAsks" General Set("notifyAsks"), hinted;
    notify_done "notifyDone" General Set("notifyDone"), hinted;
    notify_errors "notifyErrors" General Set("notifyErrors"), hinted;
    notifications "notifications" General Set("notifications"), hinted;
    sound "sound" General Nothing, hinted;
    push_phone "pushPhone" General Phone, hinted;
    absence_recap "absenceRecap" General Set("absenceRecap"), hinted;
    keep_awake "keepAwake" General Set("keepAwake"), hinted;
    lid_awake "lidAwake" General Set("lidAwake"), hinted;
    confirm_quit "confirmQuit" General Desktop, hinted;
    notch "notch" General Desktop, hinted;
    notch_opens "notchOpens" General Desktop, hinted;
    notch_size "notchSize" General Desktop, hinted;
    terminal_mode "terminalMode" General Desktop, hinted;
    terminal "terminal" General Set("terminal"), hinted;
    window_style "windowStyle" Office Set("windowStyle"), hinted;
    wallpaper "wallpaper" Office Set("wallpaper"), hinted;
    wallpaper_version "wallpaperVersion" Office Set("wallpaperVersion"), hinted;
    panel_opacity "panelOpacity" Office Set("panelOpacity"), hinted;
    thread_font "threadFont" Office Set("threadFont"), hinted;
    thread_size "threadSize" Office Set("threadSize"), hinted;
    thread_width "threadWidth" Office Set("threadWidth"), hinted;
    terminal_thread "terminalThread" Office Set("terminalThread"), hinted;
    timestamps "timestamps" Office Set("timestamps"), hinted;
    turn_duration "turnDuration" Office Set("turnDuration"), hinted;
    detailed_actions "detailedActions" Office Set("detailedActions"), hinted;
    session_layout "sessionLayout" Office Set("sessionLayout"), hinted;
    tabs_by_section "tabsBySection" Office Set("tabsBySection"), hinted;
    quiet_tabs "quietTabs" Office Set("quietTabs"), hinted;
    restore_tabs "restoreTabs" Office Set("restoreTabs"), hinted;
    reduce_motion "reduceMotion" Office Set("reduceMotion"), hinted;
    aquarium "aquarium" Office Set("aquarium"), hinted;
    banner_place "bannerPlace" Office Set("bannerPlace"), hinted;
    app_icon "appIcon" Office Desktop, hinted;
    model "model" Sessions Set("model"), hinted;
    effort "effort" Sessions Set("effort"), hinted;
    permissions "permissions" Sessions Set("permissionMode"), hinted;
    agent_note "agentNote" Sessions Set("agentNote"), hinted;
    share_memory "shareMemory" Memory Set("shareMemory"), hinted;
    max_live "maxLive" Sessions Set("maxLive"), hinted;
    resume_work "resumeWork" Sessions Set("resumeWork"), hinted;
    keep_checkpoints "keepCheckpoints" Sessions Set("keepCheckpoints"), hinted;
    pipeline_news "pipelineNews" Sessions Set("pipelineNews"), hinted;
    accounts_browser "accountsBrowser" Browser Set("accountsBrowser"), hinted;
    kept_sites "keptSites" Browser Set("keptSites"), hinted;
    auto_pip "autoPip" Browser Set("autoPip"), hinted;
    agent_cursor "agentCursor" Browser Set("agentCursor"), hinted;
    computer_apps "computerApps" Browser Desktop, hinted;
    tag_rules "tagRules" Tags Set("tagRules"), hinted;
    tag_colors "tagColors" Tags Set("tagColors"), hinted;
    saved_tags "savedTags" Tags Set("savedTags"), hinted;
    auto_tag "autoTag" Tags Set("autoTag"), hinted;
    auto_tag_fallback "autoTagFallback" Tags Set("autoTagFallback"), hinted;
    auto_tag_rule "autoTagRule" Tags Set("autoTagRule"), hinted;
    sections_by_tag "sectionsByTag" Tags Set("sectionsByTag"), hinted;
    isolate "isolate" Worktrees Set("isolate"), hinted;
    branch_prefix "branchPrefix" Worktrees Set("branchPrefix"), hinted;
    worktrees_folder "worktreesFolder" Worktrees Set("worktreesFolder"), hinted;
    project_scripts "projectScripts" Worktrees Set("projectScripts"), hinted;
    clean_worktrees_days "cleanWorktreesDays" Worktrees Set("cleanWorktreesDays"), hinted;
    clean_caches "cleanCaches" Worktrees Set("cleanCaches"), hinted;
    git_suggest "gitSuggest" Git Set("gitSuggest"), hinted;
    git_model "gitModel" Git Set("gitModel"), hinted;
    git_style "gitStyle" Git Set("gitStyle");
    git_rule "gitRule" Git Set("gitRule"), hinted;
    git_draft "gitDraft" Git Set("gitDraft"), hinted;
    git_review "gitReview" Git Set("gitReview"), hinted;
    git_merge "gitMerge" Git Set("gitMerge"), hinted;
    git_pull_rule "gitPullRule" Git Set("gitPullRule"), hinted;
    cache_timer "cacheTimer" Claude Set("cacheTimer"), hinted;
    cache_ttl "cacheTtl" Claude Set("cacheTtl"), hinted;
    cache_lead "cacheLead" Claude Set("cacheLead"), hinted;
    cache_cost_limit "cacheCostLimit" Claude Set("cacheCostLimit"), hinted;
    cache_cost_style "cacheCostStyle" Claude Set("cacheCostStyle"), hinted;
    codex_worker "codexWorker" Accounts Set("codexWorker"), hinted;
    codex_model "codexModel" Accounts Set("codexModel"), hinted;
    gemini_worker "geminiWorker" Accounts Set("geminiWorker"), hinted;
    gemini_model "geminiModel" Accounts Set("geminiModel"), hinted;
    kimi_worker "kimiWorker" Accounts Set("kimiWorker"), hinted;
    kimi_model "kimiModel" Accounts Set("kimiModel"), hinted;
    opencode_worker "opencodeWorker" Accounts Set("opencodeWorker"), hinted;
    opencode_model "opencodeModel" Accounts Set("opencodeModel"), hinted;
    provider_fallback "providerFallback" Accounts Set("providerFallback"), hinted;
    provider_fallback_order "providerFallbackOrder" Accounts Set("providerFallbackOrder"), hinted;
    agents "agents" Accounts Set("agents"), hinted;
    default_provider "defaultProvider" Accounts Set("defaultProvider"), hinted;
    image_agent "imageAgent" Accounts Set("imageAgent"), hinted;
    image_relay "imageRelay" Accounts Set("imageRelay"), hinted;
    thinking "thinking" Claude Set("claude"), hinted;
    output_style "outputStyle" Claude Set("claude"), hinted;
    response_language "responseLanguage" Claude Set("claude"), hinted;
    prompt_suggestions "promptSuggestions" Claude Set("promptSuggestions"), hinted;
    auto_compact "autoCompact" Claude Set("claude"), hinted;
    idle_compact "idleCompact" Claude Set("idleCompact"), hinted;
    auto_continue "autoContinue" Claude Set("claude"), hinted;
    auto_mode_in_plan "autoModeInPlan" Claude Set("claude"), hinted;
    workflows "workflows" Claude Set("claude"), hinted;
    ultracode_keyword "ultracodeKeyword" Claude Set("claude"), hinted;
    workflow_size "workflowSize" Claude Set("claude"), hinted;
    inbound "inbound" Claude Set("claude"), hinted;
    remote_by_default "remoteByDefault" Claude Set("remoteByDefault"), hinted;
    artifacts "artifacts" Claude Set("claude"), hinted;
    roots "roots" Folders Set("roots"), hinted;
    default_folder "defaultFolder" Folders Set("defaultFolder"), hinted;
    automata "automata" Connections Send("saveTrigger"), hinted;
    automata_paused "automataPaused" Connections Set("automataPaused"), hinted;
    run_permission_minutes "runPermissionMinutes" Connections Set("runPermissionMinutes"), hinted;
    hooks_address "hooksAddress" Connections Set("hooksAddress"), hinted;
    tailscale_trust "tailscaleTrust" Devices Set("tailscaleTrust"), hinted;
    journal_folder "journalFolder" Folders Set("journalFolder"), hinted;
    automata_folder "automataFolder" Connections Set("automataFolder"), hinted;
    version "version" About Nothing, hinted;
    auto_update "autoUpdate" About Desktop, hinted;
    checkup "checkup" About Desktop, hinted;
    claude "claude" About Nothing, hinted;
    links "links" About Nothing;
    star "star" About Nothing, hinted;
};

/// The rows that are also in Claude Code's /config, by their name there: shown on the row, and found by it.
pub fn config_label(row: &str) -> Option<&'static str> {
    Some(match row {
        "timeFormat" => "Time format",
        "reduceMotion" => "Reduce motion",
        "notifications" => "Notifications",
        "timestamps" => "Show message timestamps",
        "turnDuration" => "Show turn duration",
        "copyOnSelect" => "Copy on select",
        "model" => "Model",
        "permissions" => "Default permission mode",
        "thinking" => "Thinking mode",
        "outputStyle" => "Output style",
        "responseLanguage" => "Language",
        "promptSuggestions" => "Prompt suggestions",
        "autoCompact" => "Auto-compact",
        "idleCompact" => "Idle compaction",
        "autoContinue" => "Continue automatically at usage limit",
        "autoModeInPlan" => "Use auto mode during plan",
        "workflows" => "Dynamic workflows",
        "ultracodeKeyword" => "Ultracode keyword trigger",
        "workflowSize" => "Dynamic workflow size",
        "inbound" => "Messages from your other sessions",
        "artifacts" => "Artifacts",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: u64,
    pub max: u64,
    pub fallback: u64,
}

/// What a number field keeps of what is typed: a whole number within bounds, else the value `before` the typing (the 4
/// of 41 is taken back). With none before, nothing is kept unless something was meanwhile (`current`), then the
/// fallback.
pub fn typed_number(text: &str, bounds: Bounds, before: Option<u64>, current: Option<u64>) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let value = digits.then(|| text.parse::<u64>().ok()).flatten().filter(|value| (bounds.min..=bounds.max).contains(value));
    value.or(before).or_else(|| current.map(|_| bounds.fallback))
}

fn allowed(scope: Option<&DeviceScope>, need: Need) -> bool {
    match need {
        Need::Desktop => !is_limited(scope),
        Need::Phone => is_device(scope) && can(scope, "pushSubscribe", None),
        Need::Nothing => true,
        Need::Set(key) => can_set(scope, key),
        Need::Send(kind) => can(scope, kind, None),
    }
}

pub fn section_of(row: &str) -> Option<SettingsSection> {
    ROWS.iter().find(|each| each.key == row).map(|each| each.section)
}

/// What only Claude Code reads, useless on a computer without it.
pub fn is_of_claude_code(row: &str) -> bool {
    matches!(row, "model" | "effort" | "gitModel") || section_of(row) == Some(SettingsSection::Claude)
}

/// Whether this window shows a row: every one on this computer, on a linked phone those it may use.
pub fn row_shown(scope: Option<&DeviceScope>, row: &str) -> bool {
    ROWS.iter().any(|each| each.key == row && allowed(scope, each.need))
}

/// The sections this window shows: those with a row it shows, or, without rows, whose messages it may send.
pub fn sections_shown(scope: Option<&DeviceScope>, sections: &[SettingsSection]) -> Vec<SettingsSection> {
    use SettingsSection::{Accounts, Devices, Keys, Logs, Shortcuts, Usage};
    sections
        .iter()
        .copied()
        .filter(|&section| {
            let need = match section {
                Accounts | Shortcuts => Need::Desktop,
                Devices => Need::Send("deviceOffer"),
                Keys => Need::Send("saveKey"),
                Usage => Need::Send("costs"),
                Logs => Need::Send("getLogs"),
                _ => {
                    let mut rows = ROWS.iter().filter(|row| row.section == section).peekable();
                    return rows.peek().is_none() || rows.any(|row| allowed(scope, row.need));
                }
            };
            allowed(scope, need)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingEntry {
    pub section: SettingsSection,
    /// the row a click scrolls to; the section's name for one without rows
    pub row: &'static str,
    pub label: &'static str,
    pub section_label: &'static str,
    /// what else it answers to
    pub words: String,
}

/// The rows and the sections without rows, with the words they answer to (their title, hint and section); those this
/// window shows, on a Mac (`mac`) or on Windows (`windows`).
pub fn setting_entries(scope: Option<&DeviceScope>, mac: bool, windows: bool) -> Vec<SettingEntry> {
    use SettingsSection::{Devices, Keys, Logs, Shortcuts, Usage};
    let words = &t().settings.prefs;
    let name = |section: SettingsSection| words.sections.get(section.key()).unwrap_or_default();
    let whole = sections_shown(scope, &[Devices, Keys, Usage, Shortcuts, Logs]).into_iter().map(|section| {
        let intro = words.intros.get(section.key()).unwrap_or_default();
        let mut found_by = format!("{intro} {}", words.keywords.get(section.key()).unwrap_or_default());
        if section == Logs {
            found_by = format!("{found_by} {}", t().settings.logs.words);
        }
        SettingEntry { section, row: section.key(), label: name(section), section_label: name(section), words: found_by }
    });
    let rows = ROWS.iter().filter(|row| (!MAC_ROWS.contains(&row.key) || mac) && (row.key != WINDOWS_ROW || windows) && allowed(scope, row.need)).map(|row| {
        let (title, hint) = (row.words)();
        let config = config_label(row.key).map_or_else(String::new, |label| format!("{label} /config"));
        SettingEntry { section: row.section, row: row.key, label: title, section_label: name(row.section), words: format!("{hint} {config}") }
    });
    whole.chain(rows).collect()
}
