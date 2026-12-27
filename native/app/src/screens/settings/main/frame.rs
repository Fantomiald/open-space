//! The settings around their rows: the search and the menu on the side, the head of the section, what a search found and
//! "On this page".

use std::sync::LazyLock;

use rune::{Cursor, Cx, El, Key, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::Locale;
use snowkite_core::protocol::{AppUpdate, ClientMessage, SessionState};
use snowkite_core::rules::search::matches_all;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::settings_index::{SettingEntry, row_shown, setting_entries};
use snowkite_core::state::store::scope::{can, is_limited};
use snowkite_core::words::t;

use super::look::{self, NARROW, NO_CONTENTS, PHONE};
use super::{Page, close, go_to, listed, logs, rows, sections};
use crate::kit::autosave::Status;
use crate::kit::frames::empty;
use crate::kit::shown::{kbd, save_note};
use crate::kit::{Button, Field, Tone, digits, icon_button, over, ring};
use crate::screens::accounts::{agents, claude};
use crate::screens::settings::{links, programs};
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
    use SettingsSection::{
        About, Accounts, Browser, Claude, Connections, Devices, Folders, General, Git, Keys, Logs, Office, Sessions, Shortcuts, Snippets, Tags, Usage, Worktrees,
    };
    [
        (None, &[General, Office, Shortcuts]),
        (Some("agents"), &[Sessions, Claude, Browser, Snippets, Tags]),
        (Some("code"), &[Folders, Worktrees, Git]),
        (Some("access"), &[Accounts, Keys, Devices, Connections]),
        (Some("follow"), &[Usage, Logs, About]),
    ]
};

/// Only Windows has terminals to choose from.
const SYSTEM: &[&str] =
    if cfg!(windows) { &["keepAwake", "lidAwake", "confirmQuit", "terminalMode", "terminal"] } else { &["keepAwake", "lidAwake", "confirmQuit", "terminalMode"] };

/// Only a Mac has its apps: elsewhere the group has no row, and is not shown.
const COMPUTER: &[&str] = if cfg!(target_os = "macos") { &["computerApps"] } else { &[] };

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
            ("text", &["threadFont", "threadSize", "threadWidth", "terminalThread", "timestamps", "turnDuration", "detailedActions"]),
            ("openSessions", &["sessionLayout", "tabsBySection", "quietTabs", "restoreTabs"]),
            ("banner", &["aquarium", "bannerPlace"]),
            ("motion", &["reduceMotion"]),
        ],
        S::Sessions => &[("defaults", &["model", "effort", "permissions", "agentNote"]), ("running", &["maxLive", "keepCheckpoints", "pipelineNews"])],
        S::Claude => &[
            ("reasoning", &["thinking", "outputStyle", "responseLanguage", "promptSuggestions"]),
            ("autonomy", &["autoCompact", "idleCompact", "autoContinue", "autoModeInPlan"]),
            ("workflows", &["workflows", "ultracodeKeyword", "workflowSize"]),
            ("together", &["inbound", "remoteByDefault", "artifacts"]),
            ("cache", &["cacheTimer", "cacheTtl", "cacheLead", "cacheCostLimit", "cacheCostStyle"]),
        ],
        S::Browser => &[("browser", &["accountsBrowser", "keptSites", "autoPip", "agentCursor"]), ("computer", COMPUTER)],
        S::Snippets => &[("snippets", &["snippets"])],
        S::Tags => &[("rules", &["tagRules"]), ("yourTags", &["savedTags"]), ("autoTag", &["autoTag", "autoTagFallback", "autoTagRule", "sectionsByTag"])],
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
        S::About => [&["agents", "checkup"], &[]],
        S::Shortcuts => [&palette::GROUPS, &[]],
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
        S::Snippets => icons::notes(),
        S::Worktrees => icons::folder_open(),
    }
}

/// Those that take the whole width, with no "On this page".
fn is_wide(section: SettingsSection) -> bool {
    matches!(section, SettingsSection::Usage | SettingsSection::Keys | SettingsSection::Logs)
}

/// The version of Snowkite: the one of the project it was built from.
pub fn version() -> &'static str {
    static VERSION: LazyLock<String> = LazyLock::new(|| {
        let package: serde_json::Value = serde_json::from_str(include_str!("../../../../../../package.json")).unwrap_or_default();
        package["version"].as_str().unwrap_or_default().to_owned()
    });
    &VERSION
}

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
    let entries = setting_entries(app.state.store.scope(), cfg!(target_os = "macos"), cfg!(windows)).into_iter();
    Some(entries.filter(|entry| !NOT_HERE.contains(&entry.row) && matches_all(&format!("{} {} {}", entry.label, entry.section_label, entry.words), query)).collect())
}

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_width();
    let phone = width <= PHONE;
    let nothing = snowkite_core::protocol::Preferences::default();
    let found = matches(app);
    let section = app.state.desk.ui().settings_section;
    let side_width = if width <= NARROW { 216.0 } else { 256.0 };
    let room = if phone { width - 32.0 } else { width - side_width - 400.0 }.max(240.0);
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
    let mut field = Field::new(SEARCH, words.search, edit).tall().icon(icons::search()).placeholder(words.search).on_edit(|app: &mut Snowkite| &mut app.settings.fields.query);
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

/// The bar of a narrow window: a way out, and where one is.
fn bar(button: El, title: &str, after: Option<El>, theme: &Theme) -> El {
    let title = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(theme.colors.text).truncate().role("heading");
    let end = row().w(44.0).items_center().justify_center();
    row()
        .w_full()
        .h(56.0)
        .items_center()
        .child(end.child(button))
        .child(row().grow(1.0).min_w(0.0).justify_center().child(title))
        .child(row().w(44.0).justify_center().children(after))
}

fn side(page: &Page, searching: bool, width: f32) -> El {
    let (app, theme) = (page.app, page.theme);
    let phone = page.width <= PHONE;
    let words = &t().settings.prefs;
    let c = &theme.colors;
    let shown = sections(app);
    let mut menu = col().key("settings-menu").w_full().gap(if phone { 24.0 } else { 14.0 }).role("navigation").label(words.menu);
    for (group, ids) in MENU {
        let there: Vec<SettingsSection> = ids.iter().copied().filter(|id| shown.contains(id)).collect();
        if there.is_empty() {
            continue;
        }
        let mut list = col().w_full();
        if let Some(group) = group {
            let said = text(words.nav_groups.get(group).unwrap_or_default()).font(if phone { look::heavier(sizes::BODY, sizes::MEDIUM) } else { sizes::LABEL }).color(c.text_faint);
            list = list.child(row().h(24.0).px(if phone { 16.0 } else { 10.0 }).items_center().child(said.role("heading")));
        }
        let mut items = col().w_full().gap(if phone { 0.0 } else { 2.0 });
        for (at, id) in there.into_iter().enumerate() {
            if phone && at > 0 {
                items = items.child(el().w_full().h(1.0).fill(c.border));
            }
            items = items.child(menu_item(page, id, searching));
        }
        menu = menu.child(list.gap(2.0).child(items));
    }
    let versions = |name: &str, version: &str| {
        let version = digits(text(version.to_owned()).font(sizes::LABEL)).color(c.text_muted);
        row().gap(4.0).child(text(name.to_owned()).font(sizes::SMALL).color(c.text_faint)).child(version)
    };
    let foot = row().w_full().px(if phone { 16.0 } else { 6.0 }).pt(10.0).child(versions(words.rows.version.title, version()));

    if phone {
        let leave = icon_button("settings-close", words.close, icons::close()).on_press(close).build(theme);
        let head = col().w_full().px(12.0).fill(c.floor).child(bar(leave, t().settings.dialog.title, None, theme));
        let ground = col().w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border).child(head);
        let field = col().w_full().px(16.0).pt(12.0).pb(12.0).child(search(page));
        if searching {
            return ground.child(field);
        }
        let list = col().w_full().px(16.0).pb(24.0).gap(12.0).child(menu).child(foot);
        return ground.grow(1.0).min_h(0.0).child(field).child(col().key("settings-side").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(list));
    }
    let ground = col().key("settings-side").w(width).h_full().min_h(0.0).px(12.0).py(16.0).gap(16.0);
    let ground = ground.radius(sizes::RADIUS_LG).linear_gradient(std::f32::consts::PI, theme.nav_fill()).border(1.0, c.border);
    let menu = col().key("settings-menu-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(menu);
    ground.child(search(page)).child(menu).child(col().w_full().child(el().w_full().h(1.0).fill(c.tint_1)).child(foot))
}

fn menu_item(page: &Page, id: SettingsSection, searching: bool) -> El {
    let (app, theme) = (page.app, page.theme);
    let phone = page.width <= PHONE;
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
    let (ink, picture) = if phone {
        (c.text, c.text_muted)
    } else if on {
        (c.text, c.text)
    } else {
        (c.text_secondary, c.text_muted)
    };
    let name = name_of(id);
    let words = text(name).font(if phone { sizes::READING } else { sizes::BODY }).color(ink).group_color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden();
    let body = row().key(format!("settings-to-{}", listed(id).key())).w_full().hover_group().items_center().cursor(Cursor::Pointer);
    let body = if phone { body.h(48.0).px(12.0).gap(12.0) } else { body.h(30.0).px(10.0).gap(10.0).radius(sizes::RADIUS_MD).hover_fill(if on { c.tint_2 } else { c.tint_1 }) };
    let body = if on && !phone { body.fill(c.tint_2) } else { body };
    let size = if phone { sizes::ICON_MD } else { sizes::ICON_SM };
    let body = body.child(icons::sized(icon_of(id), size).color(picture)).child(words);
    let body = body.children((count > 0).then(|| digits(text(count.to_string()).font(sizes::SMALL)).color(c.text_muted).a11y_hidden()));
    let body = body.children(news.then(|| el().size(12.0, 12.0).center().radius(6.0).fill(c.working.alpha(0.16)).child(el().size(6.0, 6.0).radius(3.0).fill(c.working))));
    let body = body.children(phone.then(|| icons::sized(icons::chevron_right(), sizes::ICON_MD).color(c.text_faint)));
    let said = if count > 0 { format!("{name} {count}") } else { name.to_owned() };
    let button = headless::Button::new(ring(body, theme)).label(said).on_press(move |app: &mut Snowkite, tx: &mut Tx| go_to(app, id, tx)).build();
    if on { button.current(rune::Current::Page) } else { button }
}

fn main(page: &mut Page, section: SettingsSection, found: Option<&[SettingEntry]>, cx: &mut Cx<Snowkite>) -> El {
    let (app, theme) = (page.app, page.theme);
    let c = &theme.colors;
    let words = &t().settings.prefs;
    let phone = page.width <= PHONE;
    let narrow = page.width <= NO_CONTENTS;
    let title = if found.is_some() { words.search } else { name_of(section) };
    let action = if found.is_some() { None } else { head_action(app, section, cx) };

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
    let intro = found.is_none().then(|| text(intro_of(section)).font(TextStyle::new(12.5, sizes::REGULAR).lh(12.5 * 1.55)).color(c.text_muted).wrap().max_w(704.0));
    let toc = if found.is_some() || is_wide(section) || narrow { None } else { contents(app, section, cx) };

    let scroller = col().key(SCROLLER).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).on_scroll_offset_state(|app: &mut Snowkite, _, tx| follow(app, tx));
    let ground = col().grow(1.0).min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border);
    if phone {
        let mut ground = ground.w_full();
        if found.is_none() {
            let back = icon_button("settings-back", words.back, icons::chevron_left()).on_press(|app: &mut Snowkite, _: &mut Tx| {
                app.settings.fields.query.clear();
                app.settings.in_section = false;
            });
            ground = ground.child(col().w_full().px(12.0).fill(c.floor).child(bar(back.build(theme), title, None, theme)));
        }
        // the page of a phone has no room for them: here what is not saved must be said
        let unsaved = app.settings.draft.as_ref().is_some_and(|draft| *draft.save.status() != Status::Saved);
        let state = (action.is_some() || unsaved).then(|| row().w_full().px(look::PHONE_SIDE).pt(8.0).gap(8.0).justify_end().children(action).children(saving(app)));
        let intro = intro.map(|intro| col().w_full().px(look::PHONE_SIDE).pt(16.0).child(intro));
        return ground.child(scroller.child(col().w_full().pb(40.0).children(state).children(intro).child(content)));
    }
    let crumb = MENU.iter().find(|(_, ids)| ids.contains(&section)).and_then(|(group, _)| group.and_then(|group| words.nav_groups.get(group))).filter(|_| found.is_none());
    let left = row().grow(1.0).flex_basis(0.0).min_w(0.0).child(text(crumb.unwrap_or_default()).font(sizes::SMALL).color(c.text_faint).truncate());
    let middle = text(title).font(TextStyle::new(15.0, sizes::SEMIBOLD).tracking(-0.15)).color(c.text).truncate().role("heading");
    let right = row().grow(1.0).flex_basis(0.0).min_w(0.0).gap(8.0).items_center().justify_end().children(action).children(saving(app));
    let head = row().w_full().h(48.0).pl(16.0).pr(10.0).gap(12.0).items_center().fill(c.head).child(left).child(middle).child(right);
    let side = if narrow { 24.0 } else { 40.0 };
    let page_of = col().grow(1.0).min_w(0.0).pl(side).children(intro.map(|intro| intro.key("settings-intro"))).child(content);
    let sheet = row().w_full().pr(if narrow { 24.0 } else { 32.0 }).pt(if found.is_some() { 0.0 } else { 28.0 }).pb(64.0).gap(56.0).items_start().child(page_of);
    // beside what scrolls, not in it: it stays in sight
    let toc = toc.map(|toc| col().pin(None, Some(28.0), Some(32.0), None).child(toc));
    let sheet = if found.is_some() || is_wide(section) || narrow { sheet } else { sheet.child(el().w(184.0)) };
    let scrolled = el().w_full().grow(1.0).min_h(0.0).child(col().w_full().h_full().child(scroller.child(sheet))).children(toc);
    ground.min_w(0.0).h_full().child(head).child(el().w_full().h(1.0).fill(c.tint_2)).child(scrolled)
}

/// Where the draft stands.
fn saving(app: &Snowkite) -> Option<El> {
    let draft = app.settings.draft.as_ref()?;
    Some(save_note("settings-saved", draft.save.status(), draft.save.just_saved(), &app.look.theme))
}

fn head_action(app: &Snowkite, section: SettingsSection, cx: &mut Cx<Snowkite>) -> Option<El> {
    match section {
        SettingsSection::Accounts if !is_limited(app.state.store.scope()) => {
            let add = Button::new("settings-add-account", t().common.accounts.add).tone(Tone::Primary).icon(icons::plus());
            Some(add.on_press(|app: &mut Snowkite, _: &mut Tx| app.settings.adding = true).build(&app.look.theme))
        }
        SettingsSection::About if !is_limited(app.state.store.scope()) => Some(programs::check_again(app, cx)),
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
            body.extend([programs::hero(app, cx), programs::agents(app, cx)]);
            body.extend(whole.then(|| programs::tools(app, cx)));
        }
        _ => {}
    }
    for (id, ids) in layout(section) {
        if !ids.iter().any(|id| row_shown(scope, id)) {
            continue;
        }
        let drawn: Vec<El> = ids.iter().filter_map(|id| rows::one(page, id, cx)).collect();
        body.push(look::group(id, Some(group_name(section, id)), look::rows(drawn, page.theme, phone), body.is_empty(), page.theme, phone));
    }
    match section {
        S::Connections if whole => body.push(links::section(app, "access", cx)),
        S::Git if whole => body.push(links::section(app, "forges", cx)),
        _ => {}
    }
    body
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
        body.push(look::group(key, Some(name_of(id)), look::rows(drawn, theme, phone), body.is_empty(), theme, phone));
    }
    body
}

/// "On this page": the groups of the section, and the one that is read.
fn contents(app: &Snowkite, section: SettingsSection, cx: &Cx<Snowkite>) -> Option<El> {
    let theme = &app.look.theme;
    let [before, after] = drawn_elsewhere(section);
    let there = |id: &&str| cx.layout_with(&format!("group-{id}"), |_| ()).is_some();
    let groups: Vec<_> = before.iter().copied().filter(there).chain(own_groups(app, section)).chain(after.iter().copied().filter(there)).collect();
    if groups.is_empty() {
        return None;
    }
    let c = &theme.colors;
    let words = &t().settings.prefs;
    let mut list = col().key("settings-contents").w(184.0).gap(2.0).role("navigation").label(words.on_this_page);
    list = list.child(row().h(24.0).items_center().child(text(words.on_this_page).font(sizes::LABEL).color(c.text_faint)));
    let read = app.settings.at.filter(|at| groups.contains(at)).or(groups.first().copied());
    for id in groups {
        let on = read == Some(id);
        let name = group_name(section, id);
        let dot = el().size(4.0, 4.0).radius(2.0).fill(if on { c.text } else { c.tint_4 });
        let said = text(name).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.35)).color(if on { c.text } else { c.text_muted }).group_color(c.text).wrap().shrink().a11y_hidden();
        let body = row().key(format!("contents-{id}")).w_full().min_h(26.0).px(8.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
        let body = body.hover_fill(c.tint_1).hover_group().cursor(Cursor::Pointer).child(dot).child(said);
        let go = move |app: &mut Snowkite, tx: &mut Tx| {
            app.settings.at = Some(id);
            tx.scroll_key_to(format!("group-{id}"), 0.0);
        };
        let button = headless::Button::new(ring(body, theme)).label(name).on_press(go).build().ml(-8.0);
        list = list.child(if on { button.current(rune::Current::True) } else { button });
    }
    Some(list)
}

/// The groups of a section that have a row here.
fn own_groups(app: &Snowkite, section: SettingsSection) -> impl Iterator<Item = &'static str> {
    let scope = app.state.store.scope();
    layout(section).iter().filter(move |(_, ids)| ids.iter().any(|id| row_shown(scope, id))).map(|(id, _)| *id)
}

/// The section scrolled: the last group whose title is above a line near its top is the one read.
fn follow(app: &mut Snowkite, tx: &mut Tx) {
    const LINE: f32 = 96.0;
    let section = app.state.desk.ui().settings_section;
    let [before, after] = drawn_elsewhere(section);
    let groups: Vec<_> = before.iter().copied().chain(own_groups(app, section)).chain(after.iter().copied()).collect();
    tx.read_presented(SCROLLER, |app: &mut Snowkite, scroller, _: &mut Tx| {
        app.settings.top = scroller.map_or(0.0, |([_, top, ..], _)| top);
        app.settings.at = None;
    });
    for id in groups {
        tx.read_presented(format!("group-{id}"), move |app: &mut Snowkite, title, _: &mut Tx| {
            if title.is_some_and(|([_, y, ..], _)| y < app.settings.top + LINE) {
                app.settings.at = Some(id);
            }
        });
    }
}

/// Gigabytes, without decimals.
pub fn gigabytes(bytes: f64, locale: Locale) -> String {
    let count = (bytes / 1024.0_f64.powi(3)).round();
    match locale {
        Locale::Fr => format!("{count}\u{a0}Go"),
        Locale::En => format!("{count} GB"),
    }
}
