//! The settings around their rows: the search and the menu on the side, the head of the section with a tab for each of
//! its groups, and what a search found.

use rune::{Cursor, Cx, El, Key, ScrollPos, ScrollSource, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::Locale;
use snowkite_core::protocol::{AppUpdate, ClientMessage, SessionState};
use snowkite_core::rules::search::matches_all;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::settings_index::{SettingEntry, is_of_claude_code, row_shown, setting_entries};
use snowkite_core::state::store::scope::{can, is_limited};
use snowkite_core::state::teams::agents::claude_found;
use snowkite_core::words::{server_on_windows, t};

use super::look::{self, BLOCK_SIDE, NARROW, PHONE};
use super::{Page, close, go_to, listed, logs, memory, rows, sections};
use super::{banner, preview, style, wallpaper};
use crate::desktop::wsl;
use crate::kit::autosave::Status;
use crate::kit::frames::{empty, page_head, page_title, side_head};
use crate::kit::shown::{kbd, save_note};
use crate::kit::{Button, Create, Field, Tone, digits, dot, icon_button, over, ring};
use crate::screens::accounts::{agents, claude};
use crate::screens::settings::{links, programs};
use crate::screens::settings::{saved, tags};
use crate::screens::usage::Usage;
use crate::screens::{notices, palette};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

pub const ROOT: &str = "settings";
pub const SEARCH: &str = "settings-search";
/// What scrolls: the section.
pub const SCROLLER: &str = "settings-page";

/// The menu, by group.
const MENU: [(Option<&str>, &[SettingsSection]); 5] = {
    use SettingsSection::{About, Accounts, Browser, Claude, Connections, Devices, Folders, General, Git, Keys, Logs, Memory, Office, Sessions, Shortcuts, Tags, Usage, Worktrees};
    [
        (None, &[General, Office, Shortcuts]),
        (Some("agents"), &[Sessions, Memory, Claude, Browser, Tags]),
        (Some("code"), &[Folders, Worktrees, Git]),
        (Some("access"), &[Accounts, Keys, Devices, Connections]),
        (Some("follow"), &[Usage, Logs, About]),
    ]
};

/// Only Windows has terminals to choose from.
const SYSTEM: &[&str] = if cfg!(windows) {
    &["keepAwake", "lidAwake", "confirmQuit", "notch", "notchOpens", "notchSize", "terminalMode", "terminal"]
} else {
    &["keepAwake", "lidAwake", "confirmQuit", "notch", "notchOpens", "notchSize", "terminalMode"]
};

/// Only a Mac has its apps: elsewhere the group has no row, and is not shown.
const COMPUTER: &[&str] = if cfg!(target_os = "macos") { &["computerApps"] } else { &[] };

/// Only a Mac has a Dock.
const WINDOWS: &[&str] = if cfg!(target_os = "macos") {
    &["sessionLayout", "tabsBySection", "quietTabs", "restoreTabs", "reduceMotion", "appIcon"]
} else {
    &["sessionLayout", "tabsBySection", "quietTabs", "restoreTabs", "reduceMotion"]
};

/// The rows of each section by group, in the order shown.
fn layout(section: SettingsSection) -> &'static [(&'static str, &'static [&'static str])] {
    use SettingsSection as S;
    match section {
        S::General => &[
            ("locale", &["language", "timeFormat"]),
            ("input", &["sendKey", "copyOnSelect", "nextAfterAnswer"]),
            ("news", &["notifyAsks", "notifyDone", "notifyErrors"]),
            ("alerts", &["notifications", "sound", "absenceRecap"]),
            ("system", SYSTEM),
        ],
        S::Office => &[
            ("theme", &["windowStyle"]),
            ("wallpaper", &["wallpaper", "wallpaperVersion", "panelOpacity"]),
            ("text", &["threadFont", "threadSize", "threadWidth", "terminalThread", "timestamps", "turnDuration", "detailedActions"]),
            ("banner", &["aquarium", "bannerPlace"]),
            ("openSessions", WINDOWS),
        ],
        S::Sessions => &[("defaults", &["model", "effort", "permissions", "agentNote"]), ("running", &["maxLive", "resumeWork", "keepCheckpoints", "pipelineNews"])],
        S::Memory => &[("sharing", &["shareMemory"])],
        S::Claude => &[
            ("reasoning", &["thinking", "outputStyle", "responseLanguage", "promptSuggestions"]),
            ("autonomy", &["autoCompact", "idleCompact", "autoContinue", "autoModeInPlan"]),
            ("workflows", &["workflows", "ultracodeKeyword", "workflowSize"]),
            ("together", &["inbound", "remoteByDefault", "artifacts"]),
            ("cache", &["cacheTimer", "cacheTtl", "cacheLead", "cacheCostLimit", "cacheCostStyle"]),
        ],
        S::Browser => &[("browser", &["accountsBrowser", "keptSites", "autoPip", "agentCursor"]), ("computer", COMPUTER)],
        S::Tags => &[("rules", &["tagRules"]), ("yourTags", &["tagColors", "savedTags"]), ("autoTag", &["autoTag", "autoTagFallback", "autoTagRule", "sectionsByTag"])],
        S::Folders => &[("places", &["roots", "defaultFolder"]), ("files", &["journalFolder"])],
        S::Worktrees => &[("creation", &["isolate", "branchPrefix", "worktreesFolder"]), ("scripts", &["projectScripts"]), ("cleanup", &["cleanCaches", "cleanWorktreesDays"])],
        S::Git => &[("commits", &["gitSuggest", "gitModel", "gitStyle", "gitRule"]), ("pullRequests", &["gitDraft", "gitReview", "gitMerge", "gitPullRule"])],
        // what starts sessions without the user at the keyboard, between the chat bots and the programs that reach Snowkite
        S::Connections => &[("automata", &["automata", "automataPaused", "runPermissionMinutes", "hooksAddress", "automataFolder"])],
        S::About => &[("app", &["autoUpdate"])],
        _ => &[],
    }
}

/// The groups other screens draw in a section, before and after its own: each id is the key of its title (`group-<id>`),
/// listed on this page once it is there.
fn drawn_elsewhere(section: SettingsSection) -> [&'static [&'static str]; 2] {
    use SettingsSection as S;
    match section {
        S::Accounts => [&["accounts", "atLimit", "uses"], &[]],
        S::Devices => [&["yours", "access", "push", "permissions"], &[]],
        S::Connections => [&["bots"], &["programs"]],
        S::Git => [&[], &["forges"]],
        S::About => [&["agents", "checkup"], &["more"]],
        S::Shortcuts => [&palette::GROUPS, &[]],
        S::Memory => [&[], &["notes"]],
        _ => [&[], &[]],
    }
}

/// The title of a group, as it is written above it.
fn group_name(section: SettingsSection, id: &str) -> &'static str {
    let (words, devices) = (t(), &t().settings.devices);
    match (section, id) {
        (SettingsSection::Accounts, "atLimit") => words.common.accounts.at_limit,
        (SettingsSection::Accounts, "uses") => words.common.accounts.uses,
        (SettingsSection::Devices, "yours") => devices.yours,
        (SettingsSection::Devices, "access") => devices.access,
        (SettingsSection::Devices, "push") => devices.push_detail.title,
        (SettingsSection::Devices, "permissions") => devices.permissions.title,
        (SettingsSection::Connections, "bots") => words.automata.connections.title,
        (SettingsSection::Connections, "programs") => words.automata.tabs.access,
        (SettingsSection::Memory, "notes") => words.settings.memory.title,
        (SettingsSection::Git, "forges") => words.automata.forges.title,
        (SettingsSection::Shortcuts, _) => palette::group_name(id).unwrap_or_default(),
        _ => words.settings.prefs.groups.get(id).unwrap_or_default(),
    }
}

/// The rows of the search that no window of a computer shows: what is about a linked phone.
const NOT_HERE: [&str; 1] = ["pushPhone"];

fn icon_of(section: SettingsSection) -> El {
    use SettingsSection as S;
    match section {
        S::General => icons::settings(),
        S::Sessions => icons::tune(),
        S::Memory => icons::memory(),
        S::Tags => icons::layers(),
        S::Git => icons::branch(),
        S::Claude => icons::terminal(),
        S::Accounts => icons::its_me(),
        S::Folders => icons::folder(),
        S::Office => icons::palette(),
        S::Connections => icons::automaton(),
        S::Devices => icons::phone(),
        S::Keys => icons::key(),
        S::Usage => icons::chart(),
        S::Shortcuts => icons::keyboard(),
        S::Logs => icons::logs(),
        S::About => icons::info(),
        S::Browser => icons::globe(),
        S::Worktrees => icons::worktrees(),
    }
}

/// On each side of a section, and of one in a narrow window.
const SIDE: f32 = 32.0;
const NARROW_SIDE: f32 = 16.0;
/// How high a tab is, and how near the top a group is the one in sight.
const TAB: f32 = 36.0;
const REACHED: f32 = 72.0;

fn name_of(section: SettingsSection) -> &'static str {
    t().settings.prefs.sections.get(listed(section).key()).unwrap_or_default()
}

fn intro_of(section: SettingsSection) -> &'static str {
    t().settings.prefs.intros.get(listed(section).key()).unwrap_or_default()
}

/// The update of Snowkite: this window's own, else the one the server tells of.
fn app_update(app: &Snowkite) -> Option<AppUpdate> {
    let own = crate::desktop::update::told(app).and_then(|told| serde_json::from_value(told).ok());
    own.or_else(|| app.state.store.app_update().cloned())
}

/// What the search finds, none while nothing is searched.
pub fn matches(app: &Snowkite) -> Option<Vec<SettingEntry>> {
    let query = app.settings.fields.query.text.trim();
    if query.is_empty() {
        return None;
    }
    let entries = setting_entries(app.state.store.scope(), cfg!(target_os = "macos"), server_on_windows()).into_iter();
    let claude = claude_found(&app.state.store);
    Some(
        entries
            .filter(|entry| {
                (claude || !is_of_claude_code(entry.row))
                    && !NOT_HERE.contains(&entry.row)
                    && matches_all(&format!("{} {} {}", entry.label, entry.section_label, entry.words), query)
            })
            .collect(),
    )
}

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_width();
    let phone = width <= PHONE;
    let nothing = snowkite_core::protocol::Preferences::default();
    let found = matches(app);
    let section = app.state.desk.ui().settings_section;
    let side_width = if width <= NARROW { 224.0 } else { 268.0 };
    let room = if phone { width - 32.0 } else { (width - side_width - 100.0).min(look::COLUMN) - 2.0 * BLOCK_SIDE }.max(240.0);
    let mut page = Page { app, theme, now: super::draft(app).unwrap_or(&nothing), width, room, searching: found.is_some(), layer: vec![] };

    let root = if phone { col() } else { row() }.padding(sizes::GAP).gap(sizes::GAP);
    let searching = found.is_some();
    let mut root = root.key(ROOT).w_full().h_full().min_h(0.0).role("region").label(t().settings.dialog.title);
    root = root.focusable(true).no_focus_ring().on_key(|app: &mut Snowkite, event, tx| super::key(app, event, tx));
    if !phone || searching || !app.settings.in_section {
        root = root.child(side(&page, searching, side_width));
    }
    if !phone || searching || app.settings.in_section {
        root = root.child(main(&mut page, section, found.as_deref(), cx));
    }
    over(root, page.layer)
}

fn search(page: &Page) -> El {
    let words = &t().settings.prefs;
    let edit = &page.app.settings.fields.query;
    let mut field = Field::new(SEARCH, words.search, edit).search().placeholder(words.search).on_edit(|app: &mut Snowkite| &mut app.settings.fields.query);
    if edit.text.is_empty() && page.width > NARROW {
        field = field.after(kbd(if cfg!(target_os = "macos") { "⌘F" } else { "Ctrl+F" }, false, page.theme));
    }
    let field = field.on_key(|app: &mut Snowkite, event, tx| {
        if event.key != Key::Escape {
            return false;
        }
        if app.settings.fields.query.text.is_empty() {
            close(app, tx);
        } else {
            app.settings.fields.query.clear();
        }
        true
    });
    field.build(page.theme)
}

fn side(page: &Page, searching: bool, width: f32) -> El {
    let (app, theme) = (page.app, page.theme);
    let words = &t().settings.prefs;
    let c = &theme.colors;
    let ground = col().key("settings-side").min_h(0.0).radius(sizes::RADIUS_LG);
    let head = side_head(theme).child(search(page));
    let ground = if page.width > PHONE {
        app.look.page(ground.w(width).h_full(), "settings-side").child(head)
    } else if searching {
        // what is found is under it
        return app.look.page(ground.w_full(), "settings-side").child(head);
    } else {
        app.look.page(ground.w_full().grow(1.0), "settings-side").child(head)
    };
    let shown = sections(app);
    let mut menu = col().key("settings-menu").w_full().pt(8.0).gap(14.0).role("navigation").label(words.menu);
    for (group, ids) in MENU {
        let there: Vec<SettingsSection> = ids.iter().copied().filter(|id| shown.contains(id)).collect();
        if there.is_empty() {
            continue;
        }
        let mut list = col().w_full().gap(2.0);
        if let Some(group) = group {
            let said = text(words.nav_groups.get(group).unwrap_or_default()).font(sizes::LABEL).color(c.text_faint);
            list = list.child(row().h(24.0).px(10.0).items_center().child(said.role("heading")));
        }
        menu = menu.child(list.children(there.into_iter().map(|id| menu_item(page, id, searching))));
    }
    let version = digits(text(programs::version()).font(sizes::LABEL)).color(c.text_muted);
    let foot = row().w_full().gap(4.0).px(16.0).py(14.0).child(text(words.rows.version.title).font(sizes::SMALL).color(c.text_faint)).child(version);
    let menu = col().key("settings-menu-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(menu.pb(16.0));
    let menu = col().w_full().grow(1.0).min_h(0.0).px(8.0).clip_fade(0.0, 0.0, 0.0, 24.0).child(menu);
    ground.child(menu).child(foot)
}

fn menu_item(page: &Page, id: SettingsSection, searching: bool) -> El {
    let (app, theme) = (page.app, page.theme);
    let c = &theme.colors;
    let state = &app.state;
    let count = match id {
        SettingsSection::Accounts => state.accounts.accounts().len() + state.store.home(None).worker_status.len(),
        SettingsSection::Keys => state.accounts.keys().map_or(0, |keys| keys.keys.len()),
        SettingsSection::Devices => app.settings.devices + state.store.machines().count(),
        _ => 0,
    };
    let news =
        id == SettingsSection::About && (matches!(app_update(app), Some(AppUpdate::Ready { .. } | AppUpdate::Downloading { .. })) || state.store.outdated().next().is_some());
    let on = !searching && app.state.desk.ui().settings_section == id;
    let (ink, picture) = if on { (c.text, c.text) } else { (c.text_secondary, c.text_muted) };
    let name = name_of(id);
    let words = text(name).font(sizes::BODY).color(ink).group_color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let body = row().key(format!("settings-to-{}", listed(id).key())).w_full().hover_group().items_center().cursor(Cursor::Pointer);
    let body = body.h(sizes::HEIGHT).px(10.0).gap(10.0).radius(sizes::RADIUS_MD).hover_fill(if on { c.tint_2 } else { c.tint_1 });
    let body = if on { body.fill(c.tint_2) } else { body };
    let body = body.child(icons::sized(icon_of(id), sizes::ICON_SM).color(picture)).child(words);
    let body = body.children((count > 0).then(|| digits(text(count.to_string()).font(sizes::SMALL)).color(c.text_muted).a11y_hidden()));
    let body = body.children(news.then(|| dot(c.working)));
    let said = if count > 0 { format!("{name} {count}") } else { name.to_owned() };
    let button = headless::Button::new(ring(body, theme)).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| go_to(app, id, tx)).build();
    if on { button.current(rune::Current::Page) } else { button }
}

fn main(page: &mut Page, section: SettingsSection, found: Option<&[SettingEntry]>, cx: &mut Cx<Snowkite>) -> El {
    let (app, theme) = (page.app, page.theme);
    let words = &t().settings.prefs;
    let phone = page.width <= PHONE;
    let title = if found.is_some() { words.search } else { name_of(section) };
    let action = if found.is_some() { None } else { head_action(app, section) };

    let mut body = vec![];
    if found.is_none() {
        if section != SettingsSection::About {
            body.extend(app_banner(app, cx));
        }
        body.extend(claude_banner(app));
    }
    match found {
        Some(found) => body.extend(results(page, found, cx)),
        None => body.extend(section_body(page, section, cx)),
    }
    let content = col().key("settings-content").w_full().children(body);
    let intro = found.is_none().then(|| intro_of(section));

    let scroller = col().key(SCROLLER).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
    let ground = app.look.page(col().grow(1.0).min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG), "settings-main");
    let groups = if found.is_some() { vec![] } else { groups(app, section, cx) };
    let scroller = if groups.is_empty() { scroller } else { follow(scroller, groups.clone()) };
    let tabs = (!groups.is_empty()).then(|| tabs(app, section, &groups));
    let side = if page.width <= NARROW { NARROW_SIDE } else { SIDE };
    if phone && found.is_none() {
        // one thing at a time: the way back to the list, and the name, are over it
        let back = icon_button("settings-back", words.back, icons::back()).on_press(|app: &mut Snowkite, _: &mut Tx| {
            app.settings.fields.query.clear();
            app.settings.in_section = false;
        });
        let bar = page_head("settings-bar", theme).pl(10.0).child(back.build(theme)).child(page_title(title, theme)).child(el().grow(1.0));
        let intro = intro.map(|intro| text(intro).font(sizes::BODY).color(theme.colors.text_muted).wrap());
        let sheet = look::column(col().children(intro).child(content), look::COLUMN, side);
        let tabs = tabs.map(|tabs| under(tabs.px(side), theme));
        return ground.w_full().child(bar.children(saving(app)).children(action)).children(tabs).child(scroller.child(sheet));
    }
    // what is not saved is said wherever one is: over what scrolls, where the head goes with it
    let failed = app.settings.draft.as_ref().is_some_and(|draft| matches!(draft.save.status(), Status::Blocked(_)));
    let (beside, over) = if tabs.is_none() && failed { (None, saving(app)) } else { (saving(app), None) };
    let over = over.map(|note| row().pin(None, Some(12.0), Some(16.0), None).child(note));
    let head = look::head_with(title, beside, intro, action, theme);
    // with tabs, the head stays over what scrolls: they say where one is in it
    let (head, sheet) = match tabs {
        Some(tabs) => {
            let inside = col().w_full().max_w(look::COLUMN).pt(look::TOP).child(head).child(tabs.pt(10.0));
            (Some(under(col().px(side).items_center().child(inside), theme)), look::column(content.mt(-look::TOP), look::COLUMN, side))
        }
        None => (None, look::column(col().child(head).child(content), look::COLUMN, side)),
    };
    let ground = if phone { ground.w_full() } else { ground.min_w(0.0).h_full() };
    ground.children(head).child(scroller.child(sheet)).children(over)
}

/// Where the draft stands.
fn saving(app: &Snowkite) -> Option<El> {
    let draft = app.settings.draft.as_ref()?;
    Some(save_note("settings-saved", draft.save.status(), draft.save.just_saved(), &app.look.theme))
}

fn head_action(app: &Snowkite, section: SettingsSection) -> Option<El> {
    match section {
        SettingsSection::Accounts if !is_limited(app.state.store.scope()) => {
            Some(Create::new("settings-add-account", t().common.accounts.add).on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.adding = true, &app.look.theme))
        }
        SettingsSection::Keys => links::new_key_button(app),
        SettingsSection::Logs => Some(logs::tools(app)),
        _ => None,
    }
}

/// While a new Snowkite downloads, then to restart on it.
fn app_banner(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !can(app.state.store.scope(), "restartApp", None) {
        return None;
    }
    let words = &t().settings.prefs.update;
    let (title, hint) = match app_update(app)? {
        AppUpdate::Ready { version } => ((words.app_ready)(&version), words.app_ready_hint),
        AppUpdate::Downloading { version, .. } => ((words.app_downloading)(&version), words.app_downloading_hint),
        _ => return None,
    };
    Some(col().key("settings-app-banner").w_full().pt(16.0).child(look::banner(
        "settings-app-update",
        icons::download(),
        &title,
        hint,
        Some(notices::update_action(app, cx)),
        &app.look.theme,
    )))
}

/// While sessions still run an older Claude Code than the one installed.
fn claude_banner(app: &Snowkite) -> Option<El> {
    let store = &app.state.store;
    let version = store.home(None).claude.as_ref()?.version.as_deref()?;
    let outdated: Vec<_> = store.outdated().collect();
    let first = outdated.first()?;
    let words = &t().settings.prefs.update;
    let waiting = outdated.iter().any(|session| session.state == SessionState::Wait) && can(store.scope(), "restartOutdated", None);
    let restart = waiting.then(|| {
        let restart = |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::RestartOutdated));
        };
        Button::new("settings-restart-outdated", words.restart).tone(Tone::Primary).on_press(restart).build(&app.look.theme)
    });
    let hint = (words.outdated)(outdated.len() as f64, first.claude_version.as_deref().unwrap_or_default());
    Some(col().key("settings-claude-banner").w_full().pt(16.0).child(look::banner(
        "settings-claude-update",
        icons::sparkles(),
        &(words.installed)(version),
        &hint,
        restart,
        &app.look.theme,
    )))
}

fn section_body(page: &mut Page, section: SettingsSection, cx: &mut Cx<Snowkite>) -> Vec<El> {
    use SettingsSection as S;
    let app = page.app;
    let phone = page.width <= PHONE;
    let scope = app.state.store.scope();
    match section {
        S::Usage => return vec![Usage::view(app, cx)],
        S::Keys => return vec![links::section(app, "keys", cx)],
        S::Devices if is_limited(scope) => return vec![],
        S::Devices => return vec![links::section(app, "devices", cx)],
        S::Shortcuts => return vec![palette::shortcuts(app, cx)],
        S::Logs => return vec![logs::panel(app, page.width)],
        S::Accounts => return vec![claude::panel(app, cx), agents::signed_in(app, cx)],
        _ => {}
    }
    let whole = !is_limited(scope);
    let mut body = vec![];
    match section {
        S::Connections if whole => body.push(links::section(app, "bots", cx)),
        S::About => {
            let update = row_shown(scope, "autoUpdate").then(|| rows::one(page, "autoUpdate", cx)).flatten();
            body.push(programs::hero(app, update, cx));
            body.push(programs::agents(page.app, cx));
            body.extend(whole.then(|| programs::tools(page.app, cx)));
            body.push(programs::more(page.app));
            return body;
        }
        S::Office if !phone => body.push(preview::view(page)),
        _ => {}
    }
    for (id, ids) in layout(section) {
        if !ids.iter().any(|id| row_shown(scope, id)) {
            continue;
        }
        let drawn: Vec<El> = ids.iter().filter(|id| **id != "terminal" || server_on_windows()).filter_map(|id| rows::one(page, id, cx)).collect();
        let around = around(page, id);
        body.push(look::group_with(id, Some(group_name(section, id)), around, look::rows(drawn, page.theme), page.theme));
    }
    match section {
        S::Connections if whole => body.push(links::section(app, "access", cx)),
        S::Git if whole => body.push(links::section(app, "forges", cx)),
        S::Memory if whole => body.push(memory::panel(page)),
        _ => {}
    }
    body
}

/// What is said of a group and done with it, where its one row would only say its title again.
fn around(page: &Page, id: &str) -> look::Around {
    if id == "places"
        && let Some((note, change)) = wsl::setting(page.app)
    {
        return look::Around { note: Some(note), action: Some(change), ..look::Around::default() };
    }
    let rows = &t().settings.prefs.rows;
    let (note, action) = match id {
        "theme" => (rows.window_style.hint, Some(style::tools(page))),
        "wallpaper" => (rows.wallpaper.hint, wallpaper::add_button(page)),
        "banner" => return look::Around { action: banner::new_button(page), ..look::Around::default() },
        "rules" => (t().settings.rules.intro, tags::new_rule_button(page.app)),
        "yourTags" => (rows.saved_tags.hint, Some(tags::new_tag_buttons(page.app))),
        "scripts" => (rows.project_scripts.hint, saved::add_button(page.app)),
        _ => return look::Around::default(),
    };
    look::Around { note: Some(note.to_owned()), action, ..look::Around::default() }
}

/// What a search found, under the name of each section.
fn results(page: &mut Page, found: &[SettingEntry], cx: &mut Cx<Snowkite>) -> Vec<El> {
    let theme = page.theme;
    let phone = page.width <= PHONE;
    let words = &t().settings.prefs;
    if found.is_empty() {
        let query = page.app.settings.fields.query.text.trim();
        return vec![empty(icons::search(), &(words.no_match)(query), Some(t().common.empty.settings), theme).key("settings-none").py(52.0)];
    }
    let mut body = vec![];
    for id in sections(page.app) {
        let (at, key) = (listed(id), listed(id).key());
        let here: Vec<&SettingEntry> = found.iter().filter(|entry| entry.section == at).collect();
        if here.is_empty() {
            continue;
        }
        let drawn = if here.iter().any(|entry| entry.row == key) {
            let open = Button::new(format!("settings-open-{key}"), words.open).on_press(move |app: &mut Snowkite, tx: &mut Tx| go_to(app, id, tx)).build(theme);
            vec![look::Row::new(key, name_of(id)).hint(intro_of(id), theme).control(open).build(theme, phone, false)]
        } else {
            here.iter().filter_map(|entry| if at == listed(SettingsSection::Accounts) { Some(rows::account(page, entry)) } else { rows::one(page, entry.row, cx) }).collect()
        };
        body.push(look::group(key, Some(name_of(id)), look::rows(drawn, theme), theme));
    }
    body
}

/// The groups of the section, for its tabs. Two are seen at once: they need none.
fn groups(app: &Snowkite, section: SettingsSection, cx: &Cx<Snowkite>) -> Vec<&'static str> {
    let [before, after] = drawn_elsewhere(section);
    let there = |id: &&str| cx.layout_with(&format!("group-{id}"), |_| ()).is_some();
    let groups: Vec<_> = before.iter().copied().filter(there).chain(own_groups(app, section)).chain(after.iter().copied().filter(there)).collect();
    if groups.len() < 3 { vec![] } else { groups }
}

/// What stays over the section, on a line as wide as the page.
fn under(head: El, theme: &Theme) -> El {
    head.w_full().shrink_by(0.0).border_sides([0.0, 0.0, 1.0, 0.0], theme.colors.tint_2)
}

/// A tab for each group, the one in sight underlined on the line of the head.
fn tabs(app: &Snowkite, section: SettingsSection, groups: &[&'static str]) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let at = app.settings.group.filter(|id| groups.contains(id)).or(groups.first().copied());
    let tabs = groups.iter().copied().map(|id| {
        let (name, on) = (group_name(section, id), at == Some(id));
        let ink = if on { c.text } else { c.text_muted };
        let said = text(name).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(ink).group_color(c.text).nowrap().a11y_hidden();
        let line = el().pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0).radius(1.0).fill(if on { c.text } else { rune::Color::TRANSPARENT });
        let body = row().key(format!("contents-{id}")).h(TAB).shrink_by(0.0).items_center().hover_group().cursor(Cursor::Pointer);
        let body = body.radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus).child(said).child(line);
        let go = move |app: &mut Snowkite, tx: &mut Tx| {
            app.settings.group = Some(id);
            tx.scroll_key_to(format!("group-{id}"), 0.0);
        };
        let button = headless::Button::new(body).label(name).on_press(go).build();
        if on { button.current(rune::Current::True) } else { button }
    });
    let list = row().key("settings-contents").w_full().gap(20.0).scroll_x().role("navigation").label(t().settings.prefs.on_this_page);
    row().w_full().child(list.children(tabs.collect::<Vec<_>>()))
}

/// The tab follows what the user scrolls to; a tab pressed stays the one shown, even when the page ends before its group.
fn follow(scroller: El, groups: Vec<&'static str>) -> El {
    scroller.on_scroll_offset_state(move |app: &mut Snowkite, at: ScrollPos, tx: &mut Tx| {
        if matches!(at.source, ScrollSource::Programmatic | ScrollSource::None) {
            tx.live_only();
            return;
        }
        if at.max[1] > 0.0 && at.offset[1] >= at.max[1] - 4.0 {
            app.settings.group = groups.last().copied();
            return;
        }
        let groups = groups.clone();
        tx.read_presented(SCROLLER, move |app: &mut Snowkite, page, tx: &mut Tx| {
            let Some(([_, top, ..], _)) = page else { return };
            app.settings.group = None;
            for id in groups {
                tx.read_presented(format!("group-{id}"), move |app: &mut Snowkite, title, _: &mut Tx| {
                    if title.is_some_and(|([_, y, ..], _)| y <= top + REACHED) {
                        app.settings.group = Some(id);
                    }
                });
            }
        });
    })
}

/// The groups of a section that have a title here: the row of About is under its top.
fn own_groups(app: &Snowkite, section: SettingsSection) -> impl Iterator<Item = &'static str> {
    let scope = app.state.store.scope();
    layout(section).iter().filter(move |_| section != SettingsSection::About).filter(move |(_, ids)| ids.iter().any(|id| row_shown(scope, id))).map(|(id, _)| *id)
}

/// Gigabytes, without decimals.
pub fn gigabytes(bytes: f64, locale: Locale) -> String {
    let count = (bytes / 1024.0_f64.powi(3)).round();
    match locale {
        Locale::Fr => format!("{count}\u{a0}Go"),
        Locale::En => format!("{count} GB"),
    }
}
