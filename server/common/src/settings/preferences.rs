//! The user's settings, kept in OFFICE_DIR/settings.json: chosen at the first start (the onboarding, see `onboarded`) and
//! changed later in the page. Before the onboarding, the file only holds the notifications, or does not exist
//!.

use shared::automation::triggers::is_account_id;
use shared::lists::js::once;
use std::io;
use std::path::{Path, PathBuf};

use crate::devices::rules::{DEFAULT_DEVICE_PERMISSIONS, DEFAULT_PUSH_DETAIL, is_push_detail, parse_device_permissions};
use serde_json::Value;
use shared::accounts::agents::MAX_CUSTOM_COMMAND;
use shared::accounts::app::{MAX_MAX_LIVE, MIN_MAX_LIVE};
use shared::accounts::browser::kept_sites_of;
use shared::accounts::cache::cache_preferences;
use shared::accounts::claude_settings::parse_claude_settings;
use shared::accounts::mods::{is_mod_id, parse_rail_mods};
use shared::accounts::providers::{BUILT_IN_CLIS, IMAGE_AGENTS, account_base, is_added_cli, is_worker_cli, provider_order};
use shared::accounts::tools::{NO_CONNECTION, is_connection_id, is_logo_picture, is_server_name};
use shared::automation::automata::is_automata_folder;
use shared::automation::triggers::hooks_address_of;
use shared::lists::app_preferences::{DEFAULT_BRANCH_PREFIX, parse_app_preferences};
use shared::lists::custom_style::{is_style_id, parse_saved_styles, parse_style_overrides};
use shared::lists::dashboards::parse_dashboards;
use shared::lists::i18n::is_language;
use shared::lists::journal::is_note_name;
use shared::lists::list_sections::parse_list_sections;
use shared::lists::paths::{expand_home_path, is_full_path};
use shared::lists::rail::{parse_rail_hidden, parse_rail_shortcuts};
use shared::lists::shortcuts::parse_shortcuts;
use shared::lists::tag_rules::parse_tag_rules;
use shared::lists::tags::{TAG_FALLBACKS, parse_saved_tags};
use shared::lists::wallpapers::{is_wallpaper, parse_wallpapers};
use shared::lists::worktrees::is_inside;

use crate::base::config::resolve;
use crate::base::json::{self, Json};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::text;
use shared::types::{
    AccountsBrowser, AddedAgent, CacheCostStyle, CacheTtlChoice, Effort, GitStyle, HiddenServers, ImageAgentChoice, IsolateMode, Language, MergeMethod, ModSort, Num, OrEmpty,
    PartialPreferences, PermissionMode, Preferences, PushDetail, Record, Secret, SessionLayout, TagFallback, TerminalKind, TerminalMode, ThreadFont, TimeFormat, ToolUses,
    WallpaperVersion, WindowStyle,
};
use shared::types::{AppIcon, Banner, BannerPlace, GitModel, NotchOpens, NotchSize, SendKey, ThreadSize, ThreadWidth};

pub const MAX_AGENT_NOTE: usize = 600;
pub const MAX_TAG_RULE: usize = 300;
const MAX_WORKER_MODEL: usize = 100;
const MAX_CUSTOM_NAME: usize = 30;
const MAX_ROOTS: usize = 20;
const MAX_FAVORITE_NOTES: usize = 200;
const MAX_ADDED_AGENTS: usize = 60;
pub const ONBOARDING: f64 = 2.0;

/// The settings nothing has changed yet. `home`: where the journal goes.
pub fn default_preferences(home: &str) -> Preferences {
    let cache = cache_preferences();
    let set = "the cache preferences are all set";
    Preferences {
        notifications: true,
        roots: Vec::new(),
        default_folder: String::new(),
        model: String::new(),
        permission_mode: PermissionMode::Auto,
        agent_note: String::new(),
        // its parts again, so that the separators are all the system's own, as `path.join` leaves them
        journal_folder: Path::new(home).join("Journal").components().collect::<PathBuf>().to_string_lossy().into_owned(),
        favorite_notes: Vec::new(),
        automata_folder: String::new(),
        hooks_address: String::new(),
        copy_on_select: false,
        auto_pip: true,
        agent_cursor: true,
        effort: OrEmpty(None),
        claude: parse_claude_settings(&Value::Null),
        time_format: TimeFormat::Auto,
        timestamps: false,
        turn_duration: true,
        detailed_actions: false,
        prompt_suggestions: true,
        reduce_motion: false,
        window_style: WindowStyle::Classic,
        thread_font: ThreadFont::Ui,
        terminal_thread: false,
        aquarium: true,
        idle_compact: Num(0.0),
        auto_tag: false,
        auto_tag_rule: String::new(),
        saved_tags: Vec::new(),
        tag_colors: true,
        auto_tag_fallback: TagFallback::Suggest,
        sections_by_tag: true,
        pipeline_news: true,
        absence_recap: true,
        remote_by_default: false,
        phone_access: false,
        tailscale_trust: false,
        // a settings file from before them has none: these
        device_permissions: DEFAULT_DEVICE_PERMISSIONS,
        // a settings file from before Web Push has none: the session's name
        push_detail: DEFAULT_PUSH_DETAIL,
        // a settings file from before worktrees has none: it gets this one
        isolate: IsolateMode::Busy,
        accounts_browser: AccountsBrowser::Shared,
        // Google's sites are kept without being listed: these are the user's own
        kept_sites: Vec::new(),
        default_account: String::new(),
        account_fallback: true,
        automata_account: String::new(),
        automata_paused: false,
        run_permission_minutes: Num(10.0),
        codex_worker: true,
        codex_model: String::new(),
        gemini_worker: true,
        gemini_model: String::new(),
        kimi_worker: true,
        kimi_model: String::new(),
        opencode_worker: true,
        opencode_model: String::new(),
        provider_fallback: false,
        provider_fallback_order: provider_order(&[], &[]),
        image_agent: ImageAgentChoice::Off,
        image_relay: true,
        default_provider: Some("claude".to_owned()),
        cache_timer: cache.cache_timer.expect(set),
        cache_ttl: cache.cache_ttl.expect(set),
        cache_lead: cache.cache_lead.expect(set),
        cache_cost_limit: cache.cache_cost_limit.expect(set),
        cache_cost_style: cache.cache_cost_style.expect(set),
        notify_asks: true,
        notify_done: true,
        notify_errors: true,
        keep_awake: true,
        lid_awake: false,
        confirm_quit: true,
        notch: true,
        notch_opens: NotchOpens::Asks,
        notch_size: NotchSize::Medium,
        auto_update: true,
        send_key: SendKey::Enter,
        thread_size: ThreadSize::Medium,
        thread_width: ThreadWidth::Full,
        banner: Banner::Aquarium,
        banner_place: BannerPlace::Bottom,
        app_icon: AppIcon::Dark,
        git_model: GitModel::Haiku,
        git_draft: false,
        branch_prefix: DEFAULT_BRANCH_PREFIX.to_owned(),
        worktrees_folder: String::new(),
        clean_worktrees_days: Num(7.0),
        clean_caches: true,
        project_scripts: Record::default(),
        relays_off: None,
        terminal: None,
        terminal_mode: None,
        max_live: None,
        language: None,
        custom_styles: None,
        custom_style_id: None,
        style_overrides: None,
        wallpaper: None,
        wallpapers: None,
        wallpaper_version: None,
        panel_opacity: None,
        banner_mod: None,
        dashboards: None,
        list_sections: None,
        automation_sections: None,
        tag_rules: None,
        rail_mods: None,
        rail_shortcuts: None,
        agents: None,
        shortcuts: None,
        forges: None,
        git_suggest: Some(true),
        git_style: Some(GitStyle::Repo),
        git_rule: Some(String::new()),
        git_pull_rule: Some(String::new()),
        git_review: Some(true),
        git_merge: Some(OrEmpty(None)),
        session_layout: Some(SessionLayout::Windows),
        tabs_by_section: Some(true),
        quiet_tabs: Some(Num(0.0)),
        restore_tabs: Some(true),
        next_after_answer: Some(false),
        keep_checkpoints: Some(true),
        resume_work: Some(true),
        share_memory: Some(false),
        mod_sort: None,
        rail_hidden: None,
        hidden_servers: None,
        tool_uses: None,
        tool_logos: None,
        caches_freed: None,
    }
}

/// The word `raw` says, when it is one of `known`.
fn word<W: for<'a> From<&'a str> + PartialEq>(raw: &Value, known: &[W]) -> Option<W> {
    Some(W::from(raw.as_str()?)).filter(|word| known.contains(word))
}

/// The number `raw` is, when it is one of `known`.
fn among(raw: &Value, known: &[f64]) -> Option<Num> {
    raw.as_f64().filter(|number| known.contains(number)).map(Num)
}

/// A text trimmed and cut.
fn short(text: &str, max: usize) -> String {
    text::slice(text::trim(text), 0, Some(max as i64))
}

/// `[...new Set(list)].slice(0, max)`.
fn once_up_to(list: impl Iterator<Item = String>, max: usize) -> Vec<String> {
    let mut kept = once(list);
    kept.truncate(max);
    kept
}

/// Node's `path.isAbsolute`: on Windows "\x" is absolute too.
fn is_absolute(path: &str) -> bool {
    Path::new(path).has_root()
}

fn resolved(path: &str) -> String {
    resolve(path).to_string_lossy().into_owned()
}

/// The agents the user added. One line, no control characters: the name shows in labels, the command is parsed at launch.
fn parse_agents(raw: &[Value]) -> Vec<AddedAgent> {
    let mut agents: Vec<AddedAgent> = Vec::new();
    for each in raw {
        let Some(id) = each["id"].as_str().filter(|id| is_added_cli(id)) else { continue };
        let command = each["command"].as_str().filter(|command| !text::trim(command).is_empty() && text::len(command) <= MAX_CUSTOM_COMMAND);
        // another account of an agent runs that agent's program: a command beside it would run anything under its name
        let account = account_base(id).is_some();
        if command.is_none() && !account {
            continue;
        }
        if agents.iter().any(|agent| agent.id == id) {
            continue;
        }
        let name: String = each["name"].as_str().unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        agents.push(AddedAgent {
            id: id.to_owned(),
            name: short(&name, MAX_CUSTOM_NAME),
            command: command.filter(|_| !account).map(|command| Secret::from(text::trim(command).to_owned())),
            on: each["on"] != Value::Bool(false),
            model: short(each["model"].as_str().unwrap_or_default(), MAX_WORKER_MODEL),
        });
    }
    agents.truncate(MAX_ADDED_AGENTS);
    agents
}

/// A settings file from before several agents could be added holds one, in fields of its own.
pub fn with_single_agent(mut raw: Value) -> Value {
    let none = match &raw["agents"] {
        Value::Null | Value::Bool(false) => true,
        Value::Number(number) => number.as_f64() == Some(0.0),
        Value::String(text) => text.is_empty(),
        _ => false,
    };
    let command = raw["customCommand"].as_str().is_some_and(|command| !text::trim(command).is_empty());
    if raw.is_object() && none && command {
        let agent = serde_json::json!({ "id": "custom", "name": raw["customName"], "command": raw["customCommand"], "on": raw["customWorker"], "model": raw["customModel"] });
        raw["agents"] = Value::Array(vec![agent]);
    }
    raw
}

/// The settings found in untrusted JSON: what is valid is kept, the rest left out. Folders must be absolute (the journal's
/// and the numbers file's may start with "~").
pub fn parse_preferences(raw: &Value, home: &str) -> PartialPreferences {
    let mut found = PartialPreferences::default();
    if !raw.is_object() {
        return found;
    }
    parse_app_preferences(raw, &mut found);
    // the projects and the folder by their full paths; never one that holds the home, which would open it to the sessions
    let full = |path: &str| resolved(&expand_home_path(path, home));
    found.project_scripts = found.project_scripts.take().map(|scripts| scripts.iter().map(|(root, scripts)| (full(root), scripts.clone())).collect());
    let chosen = found.worktrees_folder.take().map(|folder| if folder.is_empty() { folder } else { full(&folder) });
    found.worktrees_folder = chosen.filter(|folder| folder.is_empty() || !is_inside(home, folder));
    let flag = |key: &str| raw[key].as_bool();
    let string = |key: &str| raw[key].as_str();
    let list = |key: &str| raw[key].as_array();
    found.terminal = word(&raw["terminal"], &[TerminalKind::Cmd, TerminalKind::Powershell, TerminalKind::GitBash]);
    found.terminal_mode = word(&raw["terminalMode"], &[TerminalMode::External, TerminalMode::Internal]);
    found.notifications = flag("notifications");
    found.max_live = raw["maxLive"].as_f64().filter(|max| max.fract() == 0.0 && (f64::from(MIN_MAX_LIVE)..=f64::from(MAX_MAX_LIVE)).contains(max)).map(Num);
    found.copy_on_select = flag("copyOnSelect");
    found.auto_pip = flag("autoPip");
    found.agent_cursor = flag("agentCursor");
    found.timestamps = flag("timestamps");
    found.turn_duration = flag("turnDuration");
    found.detailed_actions = flag("detailedActions");
    found.prompt_suggestions = flag("promptSuggestions");
    found.reduce_motion = flag("reduceMotion");
    found.auto_tag = flag("autoTag");
    found.sections_by_tag = flag("sectionsByTag");
    found.tag_colors = flag("tagColors");
    found.pipeline_news = flag("pipelineNews");
    found.absence_recap = flag("absenceRecap");
    found.remote_by_default = flag("remoteByDefault");
    found.phone_access = flag("phoneAccess");
    found.tailscale_trust = flag("tailscaleTrust");
    found.aquarium = flag("aquarium");
    found.terminal_thread = flag("terminalThread");
    found.automata_paused = flag("automataPaused");
    found.account_fallback = flag("accountFallback");
    found.cache_timer = flag("cacheTimer");
    found.effort = if string("effort") == Some("") {
        Some(OrEmpty(None))
    } else {
        word(&raw["effort"], &[Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max]).map(|effort| OrEmpty(Some(effort)))
    };
    found.run_permission_minutes = among(&raw["runPermissionMinutes"], &[0.0, 5.0, 10.0, 30.0, 60.0]);
    found.idle_compact = among(&raw["idleCompact"], &[0.0, 15.0, 30.0, 60.0, 120.0, 240.0]);
    found.window_style = word(&raw["windowStyle"], &window_styles());
    found.thread_font = word(&raw["threadFont"], &[ThreadFont::Ui, ThreadFont::System, ThreadFont::Inter, ThreadFont::Jakarta, ThreadFont::Mono]);
    found.time_format = word(&raw["timeFormat"], &[TimeFormat::Auto, TimeFormat::H24, TimeFormat::H12]);
    found.isolate = word(&raw["isolate"], &[IsolateMode::Busy, IsolateMode::Always, IsolateMode::Never]);
    found.accounts_browser = word(&raw["accountsBrowser"], &[AccountsBrowser::Shared, AccountsBrowser::Chrome]);
    found.kept_sites = list("keptSites").map(|sites| kept_sites_of(sites));
    found.default_account = string("defaultAccount").filter(|id| is_account_id(id)).map(str::to_owned);
    found.automata_account = string("automataAccount").filter(|id| is_account_id(id)).map(str::to_owned);
    found.cache_ttl = word(&raw["cacheTtl"], &[CacheTtlChoice::Auto, CacheTtlChoice::FiveMinutes, CacheTtlChoice::OneHour]);
    found.cache_lead = among(&raw["cacheLead"], &[0.0, 1.0, 2.0, 5.0, 10.0]);
    found.cache_cost_limit = among(&raw["cacheCostLimit"], &[0.1, 0.25, 0.5, 1.0, 2.0, 5.0]);
    found.cache_cost_style = word(&raw["cacheCostStyle"], &[CacheCostStyle::Usd, CacheCostStyle::Times]);
    found.claude = raw.get("claude").map(parse_claude_settings);
    found.device_permissions = parse_device_permissions(&raw["devicePermissions"]);
    found.push_detail = string("pushDetail").filter(|detail| is_push_detail(detail)).map(PushDetail::from);
    found.dashboards = parse_dashboards(&raw["dashboards"]);
    found.list_sections = parse_list_sections(&raw["listSections"]);
    found.automation_sections = parse_list_sections(&raw["automationSections"]);
    found.tag_rules = parse_tag_rules(&raw["tagRules"]);
    found.rail_mods = parse_rail_mods(&raw["railMods"]);
    found.rail_shortcuts = parse_rail_shortcuts(&raw["railShortcuts"]);
    found.custom_styles = parse_saved_styles(&raw["customStyles"]);
    found.custom_style_id = string("customStyleId").filter(|id| is_style_id(id)).map(str::to_owned);
    found.wallpaper = string("wallpaper").filter(|id| is_wallpaper(id)).map(str::to_owned);
    found.banner_mod = string("bannerMod").filter(|id| id.is_empty() || is_mod_id(id)).map(str::to_owned);
    found.wallpapers = parse_wallpapers(&raw["wallpapers"]);
    found.wallpaper_version = word(&raw["wallpaperVersion"], &[WallpaperVersion::Auto, WallpaperVersion::Light, WallpaperVersion::Dark]);
    found.panel_opacity = raw["panelOpacity"].as_f64().filter(|percent| percent.fract() == 0.0 && (0.0..=100.0).contains(percent)).map(Num);
    found.rail_hidden = parse_rail_hidden(&raw["railHidden"]);
    found.mod_sort = word(&raw["modSort"], &[ModSort::Recent, ModSort::Oldest, ModSort::Name]);
    found.hidden_servers = raw["hiddenServers"].as_object().map(hidden_servers);
    found.tool_uses = raw["toolUses"].as_object().map(tool_uses);
    found.tool_logos = raw["toolLogos"].as_object().map(|logos| {
        let kept = logos.iter().filter_map(|(name, picture)| Some((name.clone(), picture.as_str().filter(|picture| is_server_name(name) && is_logo_picture(picture))?.to_owned())));
        kept.take(MAX_HIDDEN_SERVERS).collect()
    });
    found.session_layout = word(&raw["sessionLayout"], &[SessionLayout::Windows, SessionLayout::Tabs]);
    found.tabs_by_section = flag("tabsBySection");
    found.quiet_tabs = among(&raw["quietTabs"], &[0.0, 1.0, 7.0]);
    found.restore_tabs = flag("restoreTabs");
    found.next_after_answer = flag("nextAfterAnswer");
    found.keep_checkpoints = flag("keepCheckpoints");
    found.resume_work = flag("resumeWork");
    found.share_memory = flag("shareMemory");
    found.git_suggest = flag("gitSuggest");
    found.git_review = flag("gitReview");
    found.git_rule = string("gitRule").map(|rule| short(rule, MAX_TAG_RULE));
    found.git_pull_rule = string("gitPullRule").map(|rule| short(rule, MAX_TAG_RULE));
    found.git_style = word(&raw["gitStyle"], &[GitStyle::Repo, GitStyle::Conventional, GitStyle::Short]);
    found.git_merge = if string("gitMerge") == Some("") {
        Some(OrEmpty(None))
    } else {
        word(&raw["gitMerge"], &[MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase]).map(|method| OrEmpty(Some(method)))
    };
    let built_in: Vec<WindowStyle> = window_styles().into_iter().filter(|style| *style != WindowStyle::Custom).collect();
    found.style_overrides = parse_style_overrides(&raw["styleOverrides"], &built_in.iter().map(WindowStyle::as_str).collect::<Vec<_>>());
    found.shortcuts = raw.get("shortcuts").map(parse_shortcuts);
    found.roots = list("roots").map(|roots| {
        let full = roots.iter().filter_map(Value::as_str).filter(|root| is_full_path(root));
        once_up_to(full.map(|root| resolved(&expand_home_path(root, home))), MAX_ROOTS)
    });
    found.default_folder =
        string("defaultFolder").filter(|folder| folder.is_empty() || is_absolute(folder)).map(|folder| if folder.is_empty() { String::new() } else { resolved(folder) });
    found.model = string("model").filter(|model| model.len() <= 80 && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:[]-".contains(&byte))).map(str::to_owned);
    found.permission_mode = word(&raw["permissionMode"], &[PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan]);
    found.agent_note = string("agentNote").map(|note| short(note, MAX_AGENT_NOTE));
    found.saved_tags = parse_saved_tags(&raw["savedTags"]);
    found.auto_tag_fallback = word(&raw["autoTagFallback"], &TAG_FALLBACKS);
    found.auto_tag_rule = string("autoTagRule").map(|rule| short(rule, MAX_TAG_RULE));
    let model = |key: &str| string(key).map(|model| short(model, MAX_WORKER_MODEL));
    (found.codex_worker, found.codex_model) = (flag("codexWorker"), model("codexModel"));
    (found.gemini_worker, found.gemini_model) = (flag("geminiWorker"), model("geminiModel"));
    (found.kimi_worker, found.kimi_model) = (flag("kimiWorker"), model("kimiModel"));
    (found.opencode_worker, found.opencode_model) = (flag("opencodeWorker"), model("opencodeModel"));
    found.default_provider = string("defaultProvider").filter(|provider| *provider == "claude" || is_worker_cli(provider)).map(str::to_owned);
    found.agents = list("agents").map(|agents| parse_agents(agents));
    found.provider_fallback = flag("providerFallback");
    let known = |each: &&str| *each == "claude" || is_worker_cli(each) || each.strip_prefix("account:").is_some_and(|id| !id.is_empty() && is_account_id(id));
    found.relays_off = list("relaysOff").map(|off| once_up_to(off.iter().filter_map(Value::as_str).filter(known).map(str::to_owned), usize::MAX));
    found.provider_fallback_order = list("providerFallbackOrder").map(|order| {
        let order: Vec<&str> = order.iter().filter_map(Value::as_str).filter(known).collect();
        // an order saved before Claude was in it
        let claude = (!order.contains(&"claude")).then_some("claude");
        once_up_to(claude.into_iter().chain(order).chain(BUILT_IN_CLIS).map(str::to_owned), usize::MAX)
    });
    found.image_agent = string("imageAgent").filter(|agent| *agent == "auto" || *agent == "off" || IMAGE_AGENTS.contains(agent)).map(ImageAgentChoice::from);
    found.image_relay = flag("imageRelay");
    found.language = string("language").filter(|language| is_language(language)).map(Language::from);
    found.journal_folder = string("journalFolder")
        .map(text::trim)
        .filter(|folder| is_full_path(folder))
        .map(|folder| expand_home_path(folder, home))
        .filter(|folder| is_absolute(folder) && text::len(folder) <= 1000)
        .map(|folder| resolved(&folder));
    found.favorite_notes =
        list("favoriteNotes").map(|names| once_up_to(names.iter().filter_map(Value::as_str).filter(|name| is_note_name(name)).map(str::to_owned), MAX_FAVORITE_NOTES));
    found.automata_folder = string("automataFolder")
        .filter(|folder| is_automata_folder(folder))
        .map(|folder| expand_home_path(text::trim(folder), home))
        .filter(|folder| folder.is_empty() || is_absolute(folder))
        .map(|folder| if folder.is_empty() { folder } else { resolved(&folder) });
    // the forges whose CLI may be called: each true or false, the others left out (off)
    found.forges = raw["forges"].as_object().map(|forges| {
        ["github", "gitlab", "gitea"].iter().filter_map(|forge| forges.get(*forge).and_then(Value::as_bool).map(|on| ((*forge).to_owned(), on))).collect::<Record<bool>>()
    });
    found.hooks_address = string("hooksAddress").and_then(hooks_address_of);
    found
}

const MAX_HIDDEN_SERVERS: usize = 100;

/// The servers each account's sessions start without, by account id.
fn hidden_servers(accounts: &Json) -> HiddenServers {
    let kept = accounts.iter().filter_map(|(account, names)| {
        let names = once_up_to(json::as_array(names).iter().filter_map(Value::as_str).filter(|name| is_server_name(name)).map(str::to_owned), MAX_HIDDEN_SERVERS);
        (is_account_id(account) && !names.is_empty()).then(|| (account.clone(), names))
    });
    kept.collect()
}

/// The connection each account or agent uses of each tool.
fn tool_uses(runners: &Json) -> ToolUses {
    let kept = runners.iter().filter_map(|(runner, own)| {
        let uses = own.as_object().into_iter().flatten().filter_map(|(name, used)| {
            let used = used.as_str().filter(|used| is_server_name(name) && (*used == NO_CONNECTION || is_connection_id(used)))?;
            Some((name.clone(), used.to_owned()))
        });
        let uses: Record<String> = uses.take(MAX_HIDDEN_SERVERS).collect();
        let known = is_account_id(runner) || runner.strip_prefix("agent:").is_some_and(is_worker_cli);
        (known && !uses.is_empty()).then(|| (runner.clone(), uses))
    });
    kept.collect()
}

pub fn window_styles() -> [WindowStyle; 19] {
    use WindowStyle::*;
    [Classic, Light, Githublight, Latte, Dawn, Gruvboxlight, Terminal, Catppuccin, Dracula, Tokyonight, Nord, Gruvbox, Rosepine, Nightowl, Onedark, Github, Monokai, Hacker, Custom]
}

fn object(value: &impl serde::Serialize) -> Json {
    match serde_json::to_value(value) {
        Ok(Value::Object(object)) => object,
        _ => unreachable!("preferences are written as an object"),
    }
}

/// `{ ...preferences, ...changes }`.
fn changed(preferences: &Preferences, changes: &PartialPreferences) -> Preferences {
    let mut all = object(preferences);
    all.extend(object(changes));
    serde_json::from_value(Value::Object(all)).expect("preferences read back as written")
}

pub struct Settings {
    pub preferences: Preferences,
    /// false until the user went through the first start
    pub onboarded: bool,
    pub returning: bool,
    file: PathBuf,
    home: String,
}

impl Settings {
    pub fn new(file: PathBuf, home: String) -> Self {
        Self { preferences: default_preferences(&home), onboarded: false, returning: false, file, home }
    }

    /// The settings of the file; none (missing, or unreadable and moved aside): the defaults, and the onboarding.
    pub fn load(&mut self) {
        let Some(raw) = read_stored_json(&self.file, Value::is_object, |message| eprintln!("Snowkite: {message}")) else { return };
        let (returning, current) = (raw["onboarded"] == Value::Bool(true), raw["onboarding"].as_f64() == Some(ONBOARDING));
        self.preferences = changed(&default_preferences(&self.home), &parse_preferences(&with_single_agent(raw), &self.home));
        self.returning = returning;
        self.onboarded = returning && current;
    }

    pub fn notifications(&self) -> bool {
        self.preferences.notifications
    }

    /// `onboarded`: None leaves it as it is. The change holds even when it cannot be saved.
    pub fn update(&mut self, changes: PartialPreferences, onboarded: Option<bool>) -> io::Result<()> {
        self.preferences = changed(&self.preferences, &changes);
        self.onboarded = onboarded.unwrap_or(self.onboarded);
        self.returning |= self.onboarded;
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        let mut saved = Json::new();
        saved.insert("onboarded".into(), self.returning.into());
        if self.onboarded {
            saved.insert("onboarding".into(), ONBOARDING.into());
        }
        saved.extend(object(&self.preferences));
        write_whole(&self.file, &json::stringify_pretty(&saved))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::base::config::resolve;

    const HOME: &str = "/home/me";

    fn parsed(raw: Value) -> Value {
        serde_json::to_value(parse_preferences(&raw, HOME)).unwrap()
    }

    fn full(folder: &str) -> String {
        resolve(folder).to_str().unwrap().to_owned()
    }

    fn defaults() -> Value {
        serde_json::to_value(default_preferences(HOME)).unwrap()
    }

    /// The settings read from a file holding `content`.
    fn loaded(content: &Value) -> (tempfile::TempDir, Settings) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        std::fs::write(&file, content.to_string()).unwrap();
        let mut settings = Settings::new(file, HOME.into());
        settings.load();
        (folder, settings)
    }

    fn again(folder: &tempfile::TempDir) -> Settings {
        let mut settings = Settings::new(folder.path().join("settings.json"), HOME.into());
        settings.load();
        settings
    }

    fn pick(settings: &Settings, keys: &[&str]) -> Value {
        let all = serde_json::to_value(&settings.preferences).unwrap();
        Value::Object(keys.iter().filter_map(|key| all.get(key).map(|value| ((*key).to_owned(), value.clone()))).collect())
    }

    /// keeps a whole number from 3 to 40, else leaves it out
    #[test]
    fn keeps_a_live_session_count_from_3_to_40() {
        for max in [3, 12, 40] {
            assert_eq!(parsed(json!({ "maxLive": max })), json!({ "maxLive": max }));
        }
        assert_eq!(parsed(json!({ "maxLive": 12.0 })), json!({ "maxLive": 12 }));
        for max in [json!(0), json!(2), json!(41), json!(3.5), json!(-5), json!("12"), json!(""), json!(null)] {
            assert_eq!(parsed(json!({ "maxLive": max })), json!({}), "{max}");
        }
        assert_eq!(default_preferences(HOME).max_live, None, "absent means the default");
    }

    /// default to automatic with the relay on, keep an agent that draws, drop any other
    #[test]
    fn keeps_an_image_agent_that_draws() {
        assert_eq!((&defaults()["imageAgent"], &defaults()["imageRelay"]), (&json!("off"), &json!(true)), "no picture until the user chooses who draws");
        for raw in [json!({ "imageAgent": "off" }), json!({ "imageAgent": "auto" }), json!({ "imageAgent": "gemini", "imageRelay": false })] {
            assert_eq!(parsed(raw.clone()), raw);
        }
        assert_eq!(parsed(json!({ "imageAgent": "kimi" })), json!({}), "Kimi draws nothing");
        assert_eq!(parsed(json!({ "imageAgent": "claude", "imageRelay": "yes" })), json!({}));
    }

    /// keeps only what is valid from the page: absolute folders, known modes, a short note
    #[test]
    fn keeps_only_what_is_valid_from_the_page() {
        assert_eq!(parsed(json!({ "roots": ["~/radar", "~"] })), json!({ "roots": [full("/home/me/radar"), full("/home/me")] }));
        let raw = json!({ "roots": ["/a/b", "relative", "/a/b/", 3], "permissionMode": "bypassPermissions", "model": "opus; rm -rf", "agentNote": format!(" {} ", "x".repeat(700)), "festivals": "yes" });
        assert_eq!(parsed(raw), json!({ "roots": [full("/a/b")], "agentNote": "x".repeat(600) }));
        for kept in [
            json!({ "model": "claude-opus-5-5", "permissionMode": "plan", "defaultFolder": "" }),
            json!({ "language": "en" }),
            json!({ "windowStyle": "terminal" }),
            json!({ "terminalMode": "internal" }),
            json!({ "terminal": "git-bash" }),
            json!({ "threadFont": "mono" }),
            json!({ "remoteByDefault": true }),
            json!({ "tagColors": false }),
            json!({ "detailedActions": true }),
            json!({ "promptSuggestions": false }),
            json!({ "accountsBrowser": "chrome" }),
            json!({ "keptSites": [] }),
            json!({ "isolate": "always" }),
            json!({ "cacheTimer": true, "cacheTtl": "5m", "cacheLead": 2, "cacheCostLimit": 0.25, "cacheCostStyle": "times" }),
            json!({ "effort": "" }),
            json!({ "idleCompact": 30, "runPermissionMinutes": 0, "autoTagFallback": "none", "pushDetail": "discreet" }),
        ] {
            assert_eq!(parsed(kept.clone()), kept);
        }
        for dropped in [
            json!("nope"),
            json!({ "language": "de" }),
            json!({ "effort": "ultra", "timeFormat": "swatch" }),
            json!({ "terminalMode": "tmux" }),
            json!({ "terminal": "zsh" }),
            json!({ "windowStyle": "matrix" }),
            json!({ "remoteByDefault": "yes" }),
            json!({ "tagColors": "yes" }),
            json!({ "detailedActions": "yes" }),
            json!({ "promptSuggestions": "no" }),
            json!({ "accountsBrowser": "firefox" }),
            json!({ "keptSites": "example.org" }),
            json!({ "isolate": "sometimes" }),
            json!({ "cacheTimer": "on", "cacheTtl": "30m", "cacheLead": 3, "cacheCostLimit": 0.3, "cacheCostStyle": "eur" }),
            json!({ "idleCompact": 31, "runPermissionMinutes": "10", "autoTagFallback": "all", "pushDetail": "loud", "defaultFolder": "relative" }),
        ] {
            assert_eq!(parsed(dropped.clone()), json!({}), "{dropped}");
        }
        assert_eq!(
            parsed(json!({ "effort": "xhigh", "timeFormat": "12h", "timestamps": true, "turnDuration": false, "reduceMotion": "yes" })),
            json!({ "effort": "xhigh", "timeFormat": "12h", "timestamps": true, "turnDuration": false })
        );
        assert_eq!(
            parsed(json!({ "forges": { "github": true, "gitea": "yes", "gitlab": false, "bitbucket": true } })),
            json!({ "forges": { "github": true, "gitlab": false } }),
            "only the forges known, on or off"
        );
        assert_eq!(default_preferences(HOME).kept_sites, Vec::<String>::new(), "Google's sites are built in: the list holds the user's own");
        assert_eq!(
            parsed(json!({ "keptSites": [" SSO.Example.org ", "example.com", "sso.example.org", "xn--bcher-kva.example"] })),
            json!({ "keptSites": ["sso.example.org", "example.com", "xn--bcher-kva.example"] })
        );
        let long = format!("{}.example.org", "a".repeat(64));
        for entry in [
            json!("https://sso.example.org"),
            json!("sso.example.org/path"),
            json!("sso.example.org:8443"),
            json!("*.example.org"),
            json!(".example.org"),
            json!("example.org."),
            json!("localhost"),
            json!("com"),
            json!("192.168.1.10"),
            json!("exa mple.org"),
            json!("under_score.example.org"),
            json!("-bad.example.org"),
            json!(""),
            json!(long),
            json!(3),
            json!(null),
        ] {
            assert_eq!(parsed(json!({ "keptSites": [entry] })), json!({ "keptSites": [] }), "{entry}");
        }
        let many: Vec<String> = (0..80).map(|i| format!("s{i}.example.org")).collect();
        assert_eq!(parsed(json!({ "keptSites": many }))["keptSites"].as_array().unwrap().len(), 50);
        assert_eq!(
            parsed(json!({ "shortcuts": { "search": "Mod+p", "hide": "Escape" } })),
            json!({ "shortcuts": { "search": "Mod+p" } }),
            "the shortcuts the user changed, the invalid ones left out"
        );
        assert_eq!(
            parsed(
                json!({ "claude": { "enableWorkflows": false, "crossSessionInbound": "hold", "outputStyle": "Concis", "workflowSizeGuideline": "huge", "ultracode": true, "env": { "A": "1" } } })
            )["claude"],
            json!({ "enableWorkflows": false, "crossSessionInbound": "hold", "outputStyle": "Concis" }),
            "only the keys Snowkite offers, with known values"
        );
    }

    /// `path.join(home, 'Journal')`: the system's own separator all along, also after a home written with the other one
    #[test]
    fn joins_the_default_journal_folder_as_node_does() {
        let expected = ["", "home", "me", "Journal"].join(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(default_preferences("/home/me").journal_folder, expected);
    }

    #[test]
    fn reads_the_folders_and_lists_of_the_other_settings() {
        assert_eq!(
            parsed(json!({ "journalFolder": " ~/Notes ", "automataFolder": "~/runs", "hooksAddress": "", "favoriteNotes": ["a.md", "../b.md", 3, "a.md"] })),
            json!({ "journalFolder": full("/home/me/Notes"), "automataFolder": full("/home/me/runs"), "hooksAddress": "", "favoriteNotes": ["a.md"] })
        );
        assert_eq!(parsed(json!({ "journalFolder": "relative", "automataFolder": "relative", "hooksAddress": "ftp://x" })), json!({}));
        assert_eq!(parsed(json!({ "automataFolder": "", "autoTagRule": format!(" {} ", "r".repeat(400)) })), json!({ "automataFolder": "", "autoTagRule": "r".repeat(300) }));
        let many: Vec<String> = (0..30).map(|i| format!("/r/{i}")).collect();
        assert_eq!(parsed(json!({ "roots": many }))["roots"].as_array().unwrap().len(), 20);
        for raw in [
            json!({ "devicePermissions": { "notes": true, "files": true, "branches": false, "triggers": false, "preferences": false, "full": false } }),
            json!({ "dashboards": [] }),
            json!({ "listSections": { "sections": [{ "id": "work", "name": "Work" }], "placed": {} } }),
            json!({ "automationSections": { "sections": [{ "id": "work", "name": "Work" }], "placed": { "694ca02c139299e8": "work" } } }),
            json!({ "railMods": [] }),
            json!({ "railShortcuts": [] }),
            json!({ "savedTags": [{ "name": "bug", "hint": "" }] }),
        ] {
            assert_eq!(parsed(raw.clone()), raw);
        }
    }

    /// moves an unreadable settings file aside rather than writing over it
    #[test]
    fn moves_an_unreadable_settings_file_aside() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        let broken = r#"{"onboarded": true, "model": "op"#;
        std::fs::write(&file, broken).unwrap();
        let mut settings = again(&folder);
        assert!(!settings.onboarded);
        settings.update(PartialPreferences { model: Some("sonnet".into()), ..Default::default() }, None).unwrap();
        let aside: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("settings.json.corrupt-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read_to_string(folder.path().join(&aside[0])).unwrap(), broken);
    }

    /// a settings file from before worktrees offers to isolate when the folder is taken
    #[test]
    fn isolates_when_taken_for_a_file_from_before_worktrees() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true, "model": "opus", "idleCompact": 30 }));
        assert_eq!(defaults()["isolate"], "busy");
        assert_eq!(
            pick(&settings, &["isolate", "cacheTimer", "cacheTtl", "cacheLead", "cacheCostLimit", "cacheCostStyle"]),
            json!({ "isolate": "busy", "cacheTimer": false, "cacheTtl": "auto", "cacheLead": 0, "cacheCostLimit": 0.5, "cacheCostStyle": "usd" }),
            "the cache timer, off"
        );
    }

    /// a settings file from before the workers has both of them on, on their CLI’s own model
    #[test]
    fn turns_the_workers_on_for_a_file_from_before_them() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true, "model": "opus" }));
        assert_eq!(
            pick(&settings, &["codexWorker", "codexModel", "geminiWorker", "geminiModel"]),
            json!({ "codexWorker": true, "codexModel": "", "geminiWorker": true, "geminiModel": "" })
        );
    }

    /// a settings file from before the provider fallback asks at the limit, Codex first
    #[test]
    fn asks_at_the_limit_for_a_file_from_before_the_fallback() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true }));
        assert_eq!(
            pick(&settings, &["providerFallback", "providerFallbackOrder"]),
            json!({ "providerFallback": false, "providerFallbackOrder": ["claude", "codex", "gemini", "kimi", "opencode"] })
        );
    }

    /// a settings file from before an agent was added gets it on, last in the order
    #[test]
    fn puts_a_new_agent_last() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true, "geminiWorker": false, "geminiModel": "gemini-3", "providerFallbackOrder": ["gemini", "codex"] }));
        assert_eq!(
            pick(&settings, &["geminiWorker", "geminiModel", "kimiWorker", "kimiModel", "providerFallbackOrder"]),
            json!({ "geminiWorker": false, "geminiModel": "gemini-3", "kimiWorker": true, "kimiModel": "", "providerFallbackOrder": ["claude", "gemini", "codex", "kimi", "opencode"] })
        );
    }

    /// keeps the provider fallback on and its order, without unknown or repeated agents, the missing ones last
    #[test]
    fn keeps_the_provider_fallback_and_its_order() {
        for (raw, kept) in [
            (
                json!({ "providerFallback": true, "providerFallbackOrder": ["gemini", "codex"] }),
                json!({ "providerFallback": true, "providerFallbackOrder": ["claude", "gemini", "codex", "kimi", "opencode"] }),
            ),
            (
                json!({ "providerFallback": "yes", "providerFallbackOrder": ["gemini", "gemini", "claude", 3] }),
                json!({ "providerFallbackOrder": ["gemini", "claude", "codex", "kimi", "opencode"] }),
            ),
            (
                json!({ "providerFallbackOrder": ["claude", "codex", "account:second", "account:", "account:A b"] }),
                json!({ "providerFallbackOrder": ["claude", "codex", "account:second", "gemini", "kimi", "opencode"] }),
            ),
            (json!({ "providerFallbackOrder": "codex" }), json!({})),
            (json!({ "relaysOff": ["account:second", "codex", "codex", "account:", 3] }), json!({ "relaysOff": ["account:second", "codex"] })),
            (
                json!({ "worktreesFolder": "~/trees", "projectScripts": { "~/code/app": { "setup": "make" } } }),
                json!({ "worktreesFolder": full(&format!("{HOME}/trees")), "projectScripts": { full(&format!("{HOME}/code/app")): { "setup": "make", "archive": "" } } }),
            ),
            (json!({ "worktreesFolder": Path::new(HOME).parent().unwrap().to_string_lossy() }), json!({})),
        ] {
            assert_eq!(parsed(raw), kept);
        }
    }

    /// a settings file from before OpenCode and the custom agent has both on, no command, Claude as the default agent
    #[test]
    fn defaults_to_claude_for_a_file_from_before_opencode() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true, "kimiWorker": false }));
        assert_eq!(
            pick(&settings, &["opencodeWorker", "opencodeModel", "agents", "defaultProvider"]),
            json!({ "opencodeWorker": true, "opencodeModel": "", "defaultProvider": "claude" })
        );
    }

    /// keeps the one custom agent of a file from before there could be several, under the id its sessions know
    #[test]
    fn keeps_the_one_custom_agent_of_an_older_file() {
        let (folder, mut settings) =
            loaded(&json!({ "onboarded": true, "customName": "Goose", "customCommand": "goose acp", "customWorker": false, "customModel": "big", "defaultProvider": "custom" }));
        assert_eq!(
            pick(&settings, &["agents", "defaultProvider"]),
            json!({ "agents": [{ "id": "custom", "name": "Goose", "command": "goose acp", "on": false, "model": "big" }], "defaultProvider": "custom" })
        );
        settings.update(PartialPreferences { agents: Some(Vec::new()), ..Default::default() }, None).unwrap();
        assert_eq!(again(&folder).preferences.agents, Some(Vec::new()), "removed, it does not come back");
    }

    /// keeps the default agent among those a session may run on
    #[test]
    fn keeps_a_known_default_agent() {
        for provider in ["claude", "opencode", "custom", "acp-goose"] {
            assert_eq!(parsed(json!({ "defaultProvider": provider })), json!({ "defaultProvider": provider }));
        }
        for provider in ["gpt", "acp-", "acp-../x", "acp-Goose"] {
            assert_eq!(parsed(json!({ "defaultProvider": provider })), json!({}));
        }
    }

    /// keeps of the added agents a known id once, a name on one short line and a command
    #[test]
    fn keeps_well_formed_added_agents() {
        let agents = parsed(json!({ "agents": [
            { "id": "acp-goose", "name": "  My\nagent  ", "command": " goose acp ", "on": true, "model": " big ", "other": 1 },
            { "id": "acp-goose", "name": "Twice", "command": "goose acp" },
            { "id": "codex", "name": "Codex", "command": "codex" },
            { "id": "acp-empty", "name": "Empty", "command": "  " },
            { "id": "acp-long", "name": "Long", "command": "c".repeat(1001) },
            { "id": "acp-name", "name": "n".repeat(80), "command": "x" },
            "acp-text",
        ] }))["agents"]
            .take();
        assert_eq!(agents[0], json!({ "id": "acp-goose", "name": "My agent", "command": "goose acp", "on": true, "model": "big" }));
        assert_eq!((agents.as_array().unwrap().len(), &agents[1]["id"], agents[1]["name"].as_str().unwrap().len()), (2, &json!("acp-name"), 30));
        let many: Vec<Value> = (0..70).map(|i| json!({ "id": format!("acp-{i}"), "command": "x" })).collect();
        assert_eq!(parsed(json!({ "agents": many }))["agents"].as_array().unwrap().len(), 60);
    }

    /// keeps a worker turned off, and a model trimmed to 100 characters
    #[test]
    fn keeps_a_worker_turned_off_and_a_short_model() {
        assert_eq!(
            parsed(json!({ "codexWorker": false, "geminiWorker": "no", "codexModel": "  gpt-5.5-codex  ", "geminiModel": 42 })),
            json!({ "codexWorker": false, "codexModel": "gpt-5.5-codex" })
        );
        assert_eq!(parsed(json!({ "geminiModel": "g".repeat(150) }))["geminiModel"].as_str().unwrap().len(), 100);
    }

    /// a settings file from before the phones’ permissions lets them have the notes, and nothing else
    #[test]
    fn gives_the_phones_the_notes_alone_for_an_older_file() {
        let (_folder, settings) = loaded(&json!({ "onboarded": true, "phoneAccess": true }));
        assert_eq!(
            pick(&settings, &["devicePermissions"])["devicePermissions"],
            json!({ "notes": true, "files": false, "branches": false, "triggers": false, "preferences": false, "full": false })
        );
    }

    /// needs the first start until it is done, and keeps the notifications of an older file
    #[test]
    fn needs_the_first_start_until_it_is_done() {
        let (folder, mut settings) = loaded(&json!({ "notifications": false }));
        assert!(!settings.onboarded);
        assert!(!settings.notifications());
        let changes = PartialPreferences { roots: Some(vec!["/w".into()]), agent_note: Some("Tutoie-moi.".into()), ..Default::default() };
        settings.update(changes, Some(true)).unwrap();
        let reloaded = again(&folder);
        assert!(reloaded.onboarded);
        let expected = Preferences { notifications: false, roots: vec![full("/w")], agent_note: "Tutoie-moi.".into(), ..default_preferences(HOME) };
        assert_eq!(reloaded.preferences, expected);
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(folder.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!((&saved["onboarded"], &saved["onboarding"]), (&json!(true), &json!(2)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(folder.path().join("settings.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    /// shows a new onboarding once to those who went through an older one, and keeps them returning meanwhile
    #[test]
    fn shows_a_new_onboarding_once() {
        let (folder, mut settings) = loaded(&json!({ "onboarded": true, "agentNote": "Tutoie-moi." }));
        assert_eq!((settings.onboarded, settings.returning), (false, true));
        settings.update(PartialPreferences { model: Some("opus".into()), ..Default::default() }, None).unwrap();
        let mut meanwhile = again(&folder);
        assert!(meanwhile.returning);
        meanwhile.update(PartialPreferences::default(), Some(true)).unwrap();
        let done = again(&folder);
        assert!(done.onboarded);
        assert_eq!(done.preferences.agent_note, "Tutoie-moi.");
    }

    const COLORS: [(&str, &str); 6] = [("bg", "#21222C"), ("surface", "#282932"), ("border", "#44475a"), ("text", "#f8f8f2"), ("muted", "#7a86b8"), ("accent", "#ff7ab6")];

    fn colors(changed: &[(&str, &str)]) -> Value {
        Value::Object(COLORS.iter().chain(changed).map(|(key, value)| ((*key).to_owned(), json!(value))).collect())
    }

    /// keeps valid styles with a trimmed name and lowercase colours, and drops the broken ones
    #[test]
    fn keeps_valid_styles() {
        let found = parsed(json!({ "customStyleId": "style-a", "customStyles": [
            { "id": "style-a", "name": "  Rose   de nuit ", "colors": colors(&[]) },
            { "id": "style-a", "name": "Twice", "colors": colors(&[]) },
            { "id": "style-b", "name": "   ", "colors": colors(&[]) },
            { "id": "style-c", "name": "Broken", "colors": colors(&[("accent", "pink")]) },
        ] }));
        assert_eq!(found["customStyleId"], "style-a");
        assert_eq!(found["customStyles"], json!([{ "id": "style-a", "name": "Rose de nuit", "colors": colors(&[("bg", "#21222c")]) }]));
    }

    /// keeps the colours changed on a built-in style, and nothing for an unknown one
    #[test]
    fn keeps_the_colours_of_a_built_in_style() {
        let found = parsed(json!({ "styleOverrides": { "terminal": colors(&[]), "custom": colors(&[]), "unknown": colors(&[]), "nord": colors(&[("bg", "nope")]) } }));
        assert_eq!(found["styleOverrides"], json!({ "terminal": colors(&[("bg", "#21222c")]) }));
    }

    /// ignores styles that are not a list
    #[test]
    fn ignores_styles_that_are_not_a_list() {
        assert_eq!(parsed(json!({ "customStyles": { "id": "style-a" } })), json!({}));
    }

    // what arrived on main after the server was rewritten (server/settings.test.ts)

    /// keeps how the open sessions show, and refuses what is not a choice
    #[test]
    fn keeps_how_the_open_sessions_show() {
        let chosen = json!({ "sessionLayout": "tabs", "tabsBySection": false, "quietTabs": 7, "restoreTabs": false, "nextAfterAnswer": true });
        assert_eq!(parsed(chosen.clone()), chosen);
        assert_eq!(parsed(json!({ "sessionLayout": "grid", "tabsBySection": 1, "quietTabs": 3, "restoreTabs": "no" })), json!({}));
    }

    /// keeps the checkpoints by default, until they are turned off
    #[test]
    fn keeps_the_checkpoints_until_turned_off() {
        assert_eq!(defaults()["keepCheckpoints"], true);
        assert_eq!(parsed(json!({ "keepCheckpoints": false })), json!({ "keepCheckpoints": false }));
        assert_eq!(parsed(json!({ "keepCheckpoints": "no" })), json!({}));
        assert_eq!(defaults()["resumeWork"], true);
        assert_eq!(parsed(json!({ "resumeWork": false })), json!({ "resumeWork": false }));
        assert_eq!(defaults()["shareMemory"], false, "the user's notes go to no one else unless they say so");
        assert_eq!(parsed(json!({ "shareMemory": true })), json!({ "shareMemory": true }));
    }

    /// has of each new setting the value main starts with
    #[test]
    fn starts_with_what_main_starts_with() {
        let found = defaults();
        let new = ["gitSuggest", "gitStyle", "gitRule", "gitPullRule", "gitReview", "gitMerge", "sessionLayout", "tabsBySection", "quietTabs", "restoreTabs", "nextAfterAnswer"];
        assert_eq!(Value::Array(new.iter().map(|key| found[*key].clone()).collect()), json!([true, "repo", "", "", true, "", "windows", true, 0, true, false]));
        for left_out in ["modSort", "railHidden", "hiddenServers", "toolUses", "toolLogos", "wallpaper", "wallpapers", "wallpaperVersion", "panelOpacity", "bannerMod"] {
            assert_eq!(found[left_out], Value::Null, "{left_out}");
        }
    }

    /// keeps the Git panel’s choices, its rules trimmed and cut
    #[test]
    fn keeps_the_choices_of_the_git_panel() {
        let chosen = json!({ "gitSuggest": false, "gitStyle": "short", "gitReview": false, "gitMerge": "rebase" });
        assert_eq!(parsed(chosen.clone()), chosen);
        assert_eq!(parsed(json!({ "gitMerge": "" })), json!({ "gitMerge": "" }));
        assert_eq!(parsed(json!({ "gitStyle": "long", "gitMerge": "force", "gitRule": 1 })), json!({}));
        let found = parsed(json!({ "gitRule": format!(" {} ", "a".repeat(400)), "gitPullRule": " p " }));
        assert_eq!((found["gitRule"].as_str().unwrap().len(), &found["gitPullRule"]), (300, &json!("p")));
    }

    #[test]
    fn keeps_what_is_behind_the_window() {
        let chosen = json!({ "wallpaper": "halo", "wallpapers": [{ "id": "0123456789abcdef.jpg", "name": "Sea" }], "wallpaperVersion": "dark", "panelOpacity": 0 });
        assert_eq!(parsed(chosen.clone()), chosen);
        assert_eq!(parsed(json!({ "wallpaper": "" })), json!({ "wallpaper": "" }));
        assert_eq!(parsed(json!({ "wallpaper": "/etc/passwd", "wallpapers": "all", "wallpaperVersion": "night", "panelOpacity": 100.5 })), json!({}));
        assert_eq!(parsed(json!({ "wallpaper": 4, "panelOpacity": -1 })), json!({}));
        assert_eq!(parsed(json!({ "bannerMod": "my-prs" })), json!({ "bannerMod": "my-prs" }));
        assert_eq!(parsed(json!({ "bannerMod": "../secret" })), json!({}));
    }

    /// hides only the pages that can be, once each, and keeps the order of the mods
    #[test]
    fn hides_only_the_pages_that_can_be() {
        assert_eq!(parsed(json!({ "railHidden": ["mods", "tools", "mods", "sessions", "settings", 4] })), json!({ "railHidden": ["tools", "mods"] }));
        assert_eq!(parsed(json!({ "railHidden": [] })), json!({ "railHidden": [] }));
        assert_eq!(parsed(json!({ "railHidden": "tools", "modSort": "size" })), json!({}));
        assert_eq!(parsed(json!({ "modSort": "name" })), json!({ "modSort": "name" }));
    }

    /// keeps the pictures chosen for the user’s servers, PNG in base64 only
    #[test]
    fn keeps_the_logos_of_the_users_servers() {
        let picture = "data:image/png;base64,iVBORw0KGgo=";
        let found = parsed(json!({ "toolLogos": { "mine": picture, "x y": picture, "other": "data:image/svg+xml;base64,PHN2Zz4=", "url": "https://x/y.png" } }));
        assert_eq!(found, json!({ "toolLogos": { "mine": picture } }));
    }

    /// saves native Windows notes settings and expands legacy native home paths
    #[cfg(windows)]
    #[test]
    fn expands_a_windows_home_path_of_the_notes() {
        let found = parse_preferences(&json!({ "journalFolder": "~\\Journal" }), "C:\\Users\\Test");
        assert_eq!(found.journal_folder.as_deref(), Some("C:\\Users\\Test\\Journal"));
    }
}
