//! The settings around their rows: the search and the menu on the side, the head of the section, what a search found and
//! "On this page".

use std::sync::LazyLock;

use atrium_core::help::format::Locale;
use atrium_core::protocol::{AppUpdate, ClientMessage, SessionState};
use atrium_core::rules::search::matches_all;
use atrium_core::state::desk::SettingsSection;
use atrium_core::state::list::settings_index::{SettingEntry, row_shown, setting_entries};
use atrium_core::state::store::scope::{can, is_device, is_limited};
use atrium_core::words::t;
use rune::{Cursor, Cx, El, Key, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::look::{self, NARROW, PHONE};
use super::{Page, close, go_to, listed, logs, rows, sections};
use crate::kit::autosave::Status;
use crate::kit::frames::empty;
use crate::kit::shown::{kbd, save_note};
use crate::kit::{Button, Field, Tone, digits, icon_button, over, ring};
use crate::screens::accounts::{agents, claude};
use crate::screens::settings::links;
use crate::screens::usage::Usage;
use crate::screens::{notices, palette};
use crate::theme::{Theme, sizes};
use crate::{Atrium, Place, icons};

pub const ROOT: &str = "settings";
pub const SEARCH: &str = "settings-search";
/// What scrolls: the section.
pub const SCROLLER: &str = "settings-page";

/// The menu, by group.
const MENU: [(Option<&str>, &[SettingsSection]); 4] = {
    use SettingsSection::{About, Accounts, Claude, Connections, Devices, Folders, General, Git, Keys, Logs, Office, Sessions, Shortcuts, Tags, Usage};
    [
        (None, &[General, Office, Shortcuts]),
        (Some("sessions"), &[Sessions, Tags, Git, Claude, Folders]),
        (Some("access"), &[Accounts, Keys, Devices, Connections]),
        (Some("follow"), &[Usage, Logs, About]),
    ]
};

/// Only Windows has terminals to choose from.
const SYSTEM: &[&str] = if cfg!(windows) { &["terminalMode", "terminal"] } else { &["terminalMode"] };

/// Only a Mac has its apps: elsewhere the group has no row, and is not shown.
const COMPUTER: &[&str] = if cfg!(target_os = "macos") { &["computerApps"] } else { &[] };

/// The rows of each section by group, in the order shown.
fn layout(section: SettingsSection) -> &'static [(&'static str, &'static [&'static str])] {
    use SettingsSection as S;
    match section {
        S::General => &[
            ("appearance", &["language", "timeFormat"]),
            ("system", SYSTEM),
            ("text", &["timestamps", "turnDuration", "detailedActions", "copyOnSelect"]),
            ("alerts", &["sound", "notifications"]),
        ],
        S::Sessions => &[
            ("defaults", &["maxLive", "model", "effort", "permissions", "remoteByDefault"]),
            ("agents", &["agentNote", "nextAfterAnswer", "absenceRecap", "pipelineNews"]),
            ("branches", &["isolate"]),
            ("checkpoints", &["keepCheckpoints"]),
            ("browser", &["accountsBrowser", "keptSites", "autoPip", "agentCursor"]),
            ("computer", COMPUTER),
            ("cache", &["cacheTimer", "cacheTtl", "cacheLead", "cacheCostLimit", "cacheCostStyle"]),
        ],
        S::Tags => &[("rules", &["tagRules"]), ("yourTags", &["savedTags"]), ("autoTag", &["autoTag", "autoTagFallback", "autoTagRule"]), ("byTag", &["sectionsByTag"])],
        S::Git => &[("commits", &["gitSuggest", "gitStyle", "gitRule"]), ("pullRequests", &["gitReview", "gitPullRule", "gitMerge"])],
        S::Claude => &[
            ("reasoning", &["thinking", "outputStyle", "responseLanguage", "promptSuggestions"]),
            ("autonomy", &["autoCompact", "idleCompact", "autoContinue", "autoModeInPlan"]),
            ("workflows", &["workflows", "ultracodeKeyword", "workflowSize"]),
            ("together", &["inbound", "artifacts"]),
        ],
        S::Folders => &[("places", &["roots", "defaultFolder"]), ("files", &["journalFolder"])],
        S::Office => &[
            ("openSessions", &["sessionLayout", "tabsBySection", "quietTabs", "restoreTabs"]),
            ("appearance", &["windowStyle", "threadFont", "terminalThread", "aquarium", "reduceMotion"]),
        ],
        S::Connections => &[("automata", &["automata", "automataPaused", "runPermissionMinutes", "hooksAddress", "automataFolder"]), ("phone", &["phoneAccess", "tailscaleTrust"])],
        S::About => &[("appearance", &["version", "claude", "links", "star"])],
        _ => &[],
    }
}

/// The rows of the search that no window of a computer shows: what is about a linked phone, the page's advice to install
/// the app (this is the app), and one the page has no row for either.
const NOT_HERE: [&str; 3] = ["pushPhone", "dockApp", "account"];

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
    }
}

/// Those that take the whole width, with no "On this page".
fn is_wide(section: SettingsSection) -> bool {
    matches!(section, SettingsSection::Usage | SettingsSection::Keys | SettingsSection::Logs)
}

/// The version of Atrium: the one of the project it was built from.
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

/// The update of Atrium: this window's own, else the one the server tells of.
fn app_update(app: &Atrium) -> Option<AppUpdate> {
    let own = crate::desktop::update::told(app).and_then(|told| serde_json::from_value(told).ok());
    own.or_else(|| app.state.store.app_update().cloned())
}

/// What the search finds, none while nothing is searched.
pub fn matches(app: &Atrium) -> Option<Vec<SettingEntry>> {
    let query = app.settings.fields.query.text.trim();
    if query.is_empty() {
        return None;
    }
    let entries = setting_entries(app.state.store.scope(), cfg!(target_os = "macos"), cfg!(windows)).into_iter();
    Some(entries.filter(|entry| !NOT_HERE.contains(&entry.row) && matches_all(&format!("{} {} {}", entry.label, entry.section_label, entry.words), query)).collect())
}

pub fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_width();
    let phone = width <= PHONE;
    let nothing = atrium_core::protocol::Preferences::default();
    let found = matches(app);
    let section = app.state.desk.ui().settings_section;
    let side_width = if width <= NARROW { 216.0 } else { 256.0 };
    let room = if phone { width - 32.0 } else { width - side_width - 400.0 }.max(240.0);
    let mut page = Page { app, theme, now: super::draft(app).unwrap_or(&nothing), width, room, layer: vec![] };

    let root = if phone { col() } else { row() }.padding(sizes::GAP).gap(sizes::GAP);
    let searching = found.is_some();
    let mut root = root.key(ROOT).w_full().h_full().min_h(0.0).role("region").label(t().settings.dialog.title);
    root = root.focusable(true).no_focus_ring().on_key(|app: &mut Atrium, event, tx| super::key(app, event, tx));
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
    let mut field = Field::new(SEARCH, words.search, edit).tall().icon(icons::search()).placeholder(words.search).on_edit(|app: &mut Atrium| &mut app.settings.fields.query);
    if edit.text.is_empty() && page.width > NARROW {
        field = field.after(kbd(if cfg!(target_os = "macos") { "⌘F" } else { "Ctrl+F" }, false, page.theme));
    }
    let field = field.on_key(|app: &mut Atrium, event, tx| {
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
    let claude = app.state.store.home(None).claude.as_ref().filter(|claude| claude.found).and_then(|claude| claude.version.as_deref());
    let mut foot = row().w_full().flex_wrap().justify_between().gaps(4.0, 12.0).px(if phone { 16.0 } else { 6.0 }).pt(10.0);
    foot = foot.child(versions(words.rows.version.title, version())).children(claude.map(|version| versions(words.rows.claude.title, version)));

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
    let body = body.children((count > 0).then(|| digits(text(count.to_string()).font(sizes::SMALL)).color(c.text_faint).a11y_hidden()));
    let body = body.children(news.then(|| el().size(12.0, 12.0).center().radius(6.0).fill(c.working.alpha(0.16)).child(el().size(6.0, 6.0).radius(3.0).fill(c.working))));
    let body = body.children(phone.then(|| icons::sized(icons::chevron_right(), sizes::ICON_MD).color(c.text_faint)));
    let said = if count > 0 { format!("{name} {count}") } else { name.to_owned() };
    let button = headless::Button::new(ring(body, theme)).label(said).on_press(move |app: &mut Atrium, tx: &mut Tx| go_to(app, id, tx)).build();
    if on { button.current(rune::Current::Page) } else { button }
}

fn main(page: &mut Page, section: SettingsSection, found: Option<&[SettingEntry]>, cx: &mut Cx<Atrium>) -> El {
    let (app, theme) = (page.app, page.theme);
    let c = &theme.colors;
    let words = &t().settings.prefs;
    let phone = page.width <= PHONE;
    let narrow = page.width <= NARROW;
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
    let intro = found.is_none().then(|| text(intro_of(section)).font(TextStyle::new(12.5, sizes::REGULAR).lh(12.5 * 1.55)).color(c.text_muted).wrap().max_w(704.0));
    let toc = if found.is_some() || is_wide(section) || narrow { None } else { contents(app, section, theme) };

    let scroller = col().key(SCROLLER).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).on_scroll_offset_state(|app: &mut Atrium, _, tx| follow(app, tx));
    let ground = col().grow(1.0).min_h(0.0).radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border);
    if phone {
        let mut ground = ground.w_full();
        if found.is_none() {
            let back = icon_button("settings-back", words.back, icons::chevron_left()).on_press(|app: &mut Atrium, _: &mut Tx| {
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
    let sheet = row().w_full().pr(if narrow { 24.0 } else { 32.0 }).pt(28.0).pb(64.0).gap(56.0).items_start().child(page_of);
    // beside what scrolls, not in it: it stays in sight
    let toc = toc.map(|toc| col().pin(None, Some(28.0), Some(32.0), None).child(toc));
    let sheet = if found.is_some() || is_wide(section) || narrow { sheet } else { sheet.child(el().w(184.0)) };
    let scrolled = el().w_full().grow(1.0).min_h(0.0).child(col().w_full().h_full().child(scroller.child(sheet))).children(toc);
    ground.min_w(0.0).h_full().child(head).child(el().w_full().h(1.0).fill(c.tint_2)).child(scrolled)
}

/// Where the draft stands.
fn saving(app: &Atrium) -> Option<El> {
    let draft = app.settings.draft.as_ref()?;
    Some(save_note("settings-saved", draft.save.status(), draft.save.just_saved(), &app.look.theme))
}

fn head_action(app: &Atrium, section: SettingsSection) -> Option<El> {
    match section {
        SettingsSection::Accounts if !is_limited(app.state.store.scope()) => {
            let add = Button::new("settings-add-account", t().common.accounts.add).tone(Tone::Primary).icon(icons::plus());
            Some(add.on_press(|app: &mut Atrium, _: &mut Tx| app.settings.adding = true).build(&app.look.theme))
        }
        SettingsSection::Logs => Some(logs::tools(app)),
        _ => None,
    }
}

/// While a new Atrium downloads, then to restart on it.
fn app_banner(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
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
fn claude_banner(app: &Atrium) -> Option<El> {
    let store = &app.state.store;
    let version = store.home(None).claude.as_ref()?.version.as_deref()?;
    let outdated: Vec<_> = store.outdated().collect();
    let first = outdated.first()?;
    let words = &t().settings.prefs.update;
    let waiting = outdated.iter().any(|session| session.state == SessionState::Wait) && can(store.scope(), "restartOutdated", None);
    let restart = waiting.then(|| {
        let restart = |app: &mut Atrium, tx: &mut Tx| {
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

fn section_body(page: &mut Page, section: SettingsSection, cx: &mut Cx<Atrium>) -> Vec<El> {
    use SettingsSection as S;
    let app = page.app;
    let phone = page.width <= PHONE;
    let scope = app.state.store.scope();
    match section {
        S::Usage => return vec![Usage::view(app, cx)],
        S::Keys => return vec![links::section(app, "keys", cx)],
        S::Devices if is_limited(scope) => return vec![],
        // the computers this one drives: never from a phone, full access or not (server/device-scope.ts)
        S::Devices if is_device(scope) => return vec![links::section(app, "devices", cx)],
        S::Devices => {
            let machines = links::section(app, "machines", cx);
            let machines = look::group("machines", t().settings.prefs.sections.get("machines"), machines, false, page.theme, phone);
            return vec![links::section(app, "devices", cx), machines];
        }
        S::Shortcuts => return vec![palette::shortcuts(app, cx)],
        S::Logs => return vec![logs::panel(app, page.width)],
        S::Accounts => return vec![claude::panel(app, cx), agents::signed_in(app, cx)],
        _ => {}
    }
    let mut body = vec![];
    for (id, ids) in layout(section) {
        if !ids.iter().any(|id| row_shown(scope, id)) {
            continue;
        }
        let drawn: Vec<El> = ids.iter().filter_map(|id| rows::one(page, id, section == S::Claude, cx)).collect();
        let title = (section != S::About).then(|| t().settings.prefs.groups.get(id).unwrap_or_default());
        body.push(look::group(id, title, look::rows(drawn, page.theme, phone), body.is_empty(), page.theme, phone));
    }
    if section == S::Connections && !is_limited(scope) {
        body.push(links::section(app, "bots", cx));
    }
    body
}

/// What a search found, under the name of each section.
fn results(page: &mut Page, found: &[SettingEntry], cx: &mut Cx<Atrium>) -> Vec<El> {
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
            let open = Button::new(format!("settings-open-{key}"), words.open).on_press(move |app: &mut Atrium, tx: &mut Tx| go_to(app, id, tx)).build(theme);
            vec![look::Row::new(key, name_of(id)).hint(intro_of(id), theme).control(open).build(theme, phone, false)]
        } else {
            here.iter().filter_map(|entry| if at == listed(SettingsSection::Accounts) { Some(rows::account(page, entry)) } else { rows::one(page, entry.row, false, cx) }).collect()
        };
        body.push(look::group(key, Some(name_of(id)), look::rows(drawn, theme, phone), body.is_empty(), theme, phone));
    }
    body
}

/// "On this page": the groups of the section, and the one that is read.
fn contents(app: &Atrium, section: SettingsSection, theme: &Theme) -> Option<El> {
    let groups = heads(app, section);
    if groups.is_empty() {
        return None;
    }
    let c = &theme.colors;
    let words = &t().settings.prefs;
    let mut list = col().key("settings-contents").w(184.0).gap(2.0).role("navigation").label(words.on_this_page);
    list = list.child(row().h(24.0).items_center().child(text(words.on_this_page).font(sizes::LABEL).color(c.text_faint)));
    for (at, id) in groups.into_iter().enumerate() {
        let on = at == app.settings.at;
        let name = words.groups.get(id).or_else(|| palette::group_name(id)).unwrap_or_default();
        let dot = el().size(4.0, 4.0).radius(2.0).fill(if on { c.text } else { c.tint_4 });
        let said = text(name).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.35)).color(if on { c.text } else { c.text_muted }).group_color(c.text).wrap().shrink().a11y_hidden();
        let body = row().key(format!("contents-{id}")).w_full().min_h(26.0).px(8.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
        let body = body.hover_fill(c.tint_1).hover_group().cursor(Cursor::Pointer).child(dot).child(said);
        let go = move |app: &mut Atrium, tx: &mut Tx| {
            app.settings.at = at;
            tx.scroll_key_to(format!("group-{id}"), 0.0);
        };
        let button = headless::Button::new(ring(body, theme)).label(name).on_press(go).build().ml(-8.0);
        list = list.child(if on { button.current(rune::Current::True) } else { button });
    }
    Some(list)
}

/// The groups of a section that have a row here.
fn heads(app: &Atrium, section: SettingsSection) -> Vec<&'static str> {
    match section {
        SettingsSection::About => return vec![],
        SettingsSection::Shortcuts => return palette::GROUPS.to_vec(),
        _ => {}
    }
    layout(section).iter().filter(|(_, ids)| ids.iter().any(|id| row_shown(app.state.store.scope(), id))).map(|(id, _)| *id).collect()
}

/// The section scrolled: the last group whose title is above a line near its top is the one read.
fn follow(app: &mut Atrium, tx: &mut Tx) {
    const LINE: f32 = 96.0;
    let groups = heads(app, app.state.desk.ui().settings_section);
    tx.read_presented(SCROLLER, |app: &mut Atrium, scroller, _: &mut Tx| {
        app.settings.top = scroller.map_or(0.0, |([_, top, ..], _)| top);
    });
    for (at, id) in groups.into_iter().enumerate() {
        tx.read_presented(format!("group-{id}"), move |app: &mut Atrium, title, _: &mut Tx| {
            if at == 0 || title.is_some_and(|([_, y, ..], _)| y < app.settings.top + LINE) {
                app.settings.at = at;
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
