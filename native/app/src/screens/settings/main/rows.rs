//! Every row: what it shows of the settings, and what it changes in them.

use std::rc::Rc;

use rune::{Cx, El, Key, TextEdit, Tx, col, el, row, text};
use snowkite_core::help::format::{dollars, home_relative};
use snowkite_core::protocol::{ClaudeSettings, ClientMessage, ComputerApp, Preferences, SavedTag, SessionLayout};
use snowkite_core::rules::app_preferences::{AppPreferences, CLEAN_WORKTREES_DAYS, MAX_BRANCH_PREFIX};
use snowkite_core::rules::js;
use snowkite_core::rules::places::{DEFAULT_MAX_LIVE, MAX_MAX_LIVE, MIN_MAX_LIVE, SESSION_MEMORY_MB, heavy_for};
use snowkite_core::rules::wallpapers::{WALLPAPER_VERSIONS, is_built_in_wallpaper};
use snowkite_core::rules::worktrees::worktree_names;
use snowkite_core::state::accounts::star::{ended, parse_prompt};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::{locale, mode_label, models};
use snowkite_core::state::list::settings_index::{SettingEntry, is_of_claude_code, row_shown};
use snowkite_core::state::store::scope::{is_device, is_limited};
use snowkite_core::state::teams::agents::claude_found;
use snowkite_core::words::{language, t};

use super::look;
use super::look::{BLOCK_SIDE, CONTROL, HINT, NARROW, PHONE, Row, heavier, quiet, words};
use super::{Fields, Page, app_icon as dock_icon, banner, change, close, folders, frame, go_to, style, wallpaper};
use crate::desktop::files::open_link;
use crate::desktop::update;
use crate::kit::shown::{Copied, copy_button, copyable};
use crate::kit::{Button, Choice, Field, NumberField, Opt, Tone, segmented, select, switch};
use crate::screens::computer::{IconSize, app_icon};
use crate::screens::settings::{programs, saved, tags};
use crate::screens::{notices, onboarding};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub const REPOSITORY: &str = "https://github.com/Fantomiald/snowkite";

const IDLE_MINUTES: [u64; 6] = [0, 15, 30, 60, 120, 240];
const RUN_MINUTES: [u64; 5] = [0, 5, 10, 30, 60];
const CACHE_LEADS: [u64; 5] = [0, 1, 2, 5, 10];
const CACHE_COSTS: [f64; 6] = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0];
const AGENT_NOTE: usize = 600;
/// A rule for the tags, the commits or the pull requests.
const RULE: usize = 300;
const QUIET_DAYS: [u64; 3] = [0, 1, 7];
const LANGUAGE: usize = 40;
const GIGABYTE: f64 = 1e9;

/// The title and the hint of a row.
macro_rules! said {
    ($row:ident) => {
        (t().settings.prefs.rows.$row.title, t().settings.prefs.rows.$row.hint)
    };
}

/// The words of `keys`, each with its key.
macro_rules! options {
    ($row:ident: $($key:literal),*) => {
        vec![$(($key.to_owned(), t().settings.prefs.rows.$row.options.get($key).unwrap_or($key).to_owned())),*]
    };
}

type Set = fn(&mut Preferences, &str);

struct Drawer<'a, 'p> {
    page: &'a mut Page<'p>,
    id: &'static str,
    title: &'static str,
}

impl Drawer<'_, '_> {
    fn theme(&self) -> &Theme {
        self.page.theme
    }

    fn row(&self, hint: &str) -> Row {
        Row::new(self.id, self.title).hint(hint, self.page.theme)
    }

    fn end(&self, row: Row) -> El {
        let lit = self.page.app.settings.lit.as_ref().is_some_and(|(id, _)| id == self.id);
        row.build(self.page.theme, self.page.width <= PHONE, lit)
    }

    fn switch(&self, row: Row, on: bool, set: impl Fn(&mut Preferences, bool) + 'static) -> El {
        let set = Rc::new(set);
        let control = switch(format!("{}-switch", self.id), self.title, on).on_change(move |app: &mut Snowkite, on, tx| {
            let set = set.clone();
            change(app, tx, |now| set(now, on));
        });
        self.end(row.beside().control(control.build(self.theme())))
    }

    /// One of a few, side by side.
    fn choice(&self, row: Row, options: Vec<(String, String)>, chosen: &str, off: &[&str], disabled: bool, set: Set) -> El {
        let at = options.iter().position(|(id, _)| id == chosen);
        let ids: Vec<String> = options.iter().map(|(id, _)| id.clone()).collect();
        // an empty value has a name in its key: the model's own effort
        let choices = options.into_iter().map(|(id, name)| Choice::new(if id.is_empty() { "auto" } else { &id }, name).disabled(off.contains(&id.as_str()))).collect();
        let control = segmented(self.id, self.title, choices, at).disabled(disabled).on_choose(move |app: &mut Snowkite, at, tx| {
            let id = ids[at].clone();
            change(app, tx, |now| set(now, &id));
        });
        // as the page's
        let control = if self.id == "effort" { control.mono() } else { control };
        self.end(row.control(control.build(self.theme())))
    }

    /// One of a list that opens.
    fn select(&mut self, row: Row, options: Vec<(String, String)>, chosen: &str, disabled: bool, set: Set) -> El {
        let key = self.id;
        let width = menu_width(&options, self.page.width);
        let options = options.into_iter().map(|(id, name)| Opt::new(id, name)).collect();
        let menu = select(key, self.title, options, Some(chosen), self.page.is_open(key)).disabled(disabled).list_width(CONTROL);
        let menu = menu.on_open(move |app: &mut Snowkite, open, _| app.settings.fields.open = open.then(|| key.to_owned()));
        let menu = menu.on_choose(move |app: &mut Snowkite, id: &str, tx| change(app, tx, |now| set(now, id)));
        let phone = self.page.width <= PHONE;
        let (theme, layer) = (self.page.theme, &mut self.page.layer);
        let control = menu.build(theme, layer);
        let control = if phone { col().w_full().child(control) } else { col().w(width).child(control) };
        self.end(row.control(control))
    }

    /// What is typed goes to the draft as it is, `most` letters at the most.
    fn field(&self, placeholder: &str, edit: fn(&mut Fields) -> &mut TextEdit, shown: &TextEdit, most: usize, set: Set) -> Field {
        self.field_of(placeholder, edit, shown, move |typed| js::head(typed, most), set)
    }

    /// The same, `clean` saying what is kept of what is typed.
    fn field_of(&self, placeholder: &str, edit: fn(&mut Fields) -> &mut TextEdit, shown: &TextEdit, clean: impl Fn(&str) -> String + 'static, set: Set) -> Field {
        let field = Field::new(format!("{}-field", self.id), self.title, shown).placeholder(placeholder).on_edit(move |app: &mut Snowkite| edit(&mut app.settings.fields));
        let field = field.on_change(move |app: &mut Snowkite, tx| {
            let edit = edit(&mut app.settings.fields);
            let kept = clean(&edit.text);
            if kept != edit.text {
                edit.replace_text(&kept);
            }
            change(app, tx, |now| set(now, &kept));
        });
        field.on_key(|_: &mut Snowkite, event, tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                tx.blur();
            }
            leaves
        })
    }
}

/// What another screen draws, under what it is for (`Block` of `src/command/PrefsRow.tsx`).
fn block(page: &Page, id: &str, title: &str, hint: &str, body: El) -> El {
    let c = &page.theme.colors;
    // in its section, the head of its group says it
    let hint = page.searching.then(|| text(hint.to_owned()).font(HINT).color(c.text_muted).wrap().max_w(640.0));
    let lit = page.app.settings.lit.as_ref().is_some_and(|(lit, _)| lit == id);
    let all = col().key(format!("setting-{id}")).w_full().py(14.0).px(BLOCK_SIDE).gap(12.0).role("group").label(title.to_owned());
    let all = if lit { all.fill(c.flash) } else { all };
    all.children(hint).child(body)
}

/// Awake with its lid closed too: the server asks for the password of the Mac first, so it is on once the server says so
/// (never when the password is refused), and it is not one of the settings saved together.
fn lid_awake(draw: &Drawer, awake: bool) -> El {
    let on = awake && draw.page.app.state.store.preferences().is_some_and(|told| told.lid_awake.unwrap_or_default());
    let control = switch("lidAwake-switch", draw.title, on).disabled(!awake).on_change(|app: &mut Snowkite, on, tx| {
        let preferences = Preferences { lid_awake: Some(on), ..Preferences::default() };
        app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }));
    });
    draw.end(draw.row(t().settings.prefs.rows.lid_awake.hint).beside().control(control.build(draw.theme())))
}

/// How wide a menu is: in a window with less room, no wider than its longest choice asks.
fn menu_width(options: &[(String, String)], window: f32) -> f32 {
    let longest = options.iter().map(|(_, name)| name.chars().count()).max().unwrap_or_default();
    if window <= NARROW { (40.0 + 6.8 * longest as f32).clamp(176.0, CONTROL) } else { CONTROL }
}

/// A row of an agent, which lives in Accounts: a search finds it, and leads there.
pub fn account(page: &Page, entry: &SettingEntry) -> El {
    let open = Button::new(format!("open-{}", entry.row), t().settings.prefs.open).on_press(|app: &mut Snowkite, tx: &mut Tx| go_to(app, SettingsSection::Accounts, tx));
    Row::new(&format!("found-{}", entry.row), entry.label).hint(entry.words.trim(), page.theme).control(open.build(page.theme)).build(page.theme, page.width <= PHONE, false)
}

/// Claude Code's settings with one changed, or left to Claude Code when that is what it does anyway.
fn set_claude(app: &mut Snowkite, tx: &mut Tx, edit: impl FnOnce(&mut ClaudeSettings, &ClaudeSettings)) {
    let own = app.state.store.claude_defaults().map(|defaults| defaults.current.clone()).unwrap_or_default();
    change(app, tx, |now| edit(now.claude.get_or_insert_default(), &own));
}

/// `value`, unless it is what is there anyway.
fn unless<T: PartialEq>(value: Option<T>, own: &Option<T>) -> Option<T> {
    value.filter(|value| Some(value) != own.as_ref())
}

/// One of Claude Code's own settings, on or off.
fn claude_switch(draw: &Drawer, hint: &str, field: fn(&mut ClaudeSettings) -> &mut Option<bool>) -> El {
    let prefs = &t().settings.prefs;
    let mut own = draw.page.app.state.store.claude_defaults().map(|defaults| defaults.current.clone()).unwrap_or_default();
    let mut now = draw.page.now.claude.clone().unwrap_or_default();
    let (own, here) = (*field(&mut own), *field(&mut now));
    let mut row = draw.row(hint);
    if here.is_some() {
        let shown = (prefs.inherit)(if own == Some(false) { prefs.off } else { prefs.on });
        let back = move |app: &mut Snowkite, tx: &mut Tx| set_claude(app, tx, |now, _| *field(now) = None);
        row = row.extra(quiet(&format!("{}-inherit", draw.id), &shown, back, draw.theme()));
    }
    let control = switch(format!("{}-switch", draw.id), draw.title, here.or(own).unwrap_or(true)).on_change(move |app: &mut Snowkite, on, tx| {
        set_claude(app, tx, |now, own| {
            let own = *field(&mut own.clone());
            *field(now) = unless(Some(on), &own);
        });
    });
    draw.end(row.beside().control(control.build(draw.theme())))
}

/// Whether a row waits for the one it depends on: a search, or what leads to it, shows it all the same.
fn is_folded(page: &Page, id: &str) -> bool {
    let (app, now) = (page.app, page.now);
    if page.searching || app.state.desk.ui().settings_row.as_deref() == Some(id) {
        return false;
    }
    let workflows = || {
        let own = app.state.store.claude_defaults().and_then(|defaults| defaults.current.enable_workflows);
        now.claude.as_ref().and_then(|claude| claude.enable_workflows).or(own).unwrap_or(true)
    };
    match id {
        "cacheTtl" | "cacheLead" | "cacheCostLimit" | "cacheCostStyle" => !now.cache_timer.unwrap_or_default(),
        "ultracodeKeyword" | "workflowSize" => !workflows(),
        "lidAwake" => !AppPreferences::of(now).keep_awake,
        _ => false,
    }
}

/// A row, none for one this window does not show now.
#[allow(clippy::too_many_lines)] // one arm a row, as the page
pub fn one(page: &mut Page, id: &str, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (app, now) = (page.app, page.now);
    let scope = app.state.store.scope();
    if !row_shown(scope, id) || is_folded(page, id) || (is_of_claude_code(id) && !claude_found(&app.state.store)) {
        return None;
    }
    let rows = &t().settings.prefs.rows;
    let prefs = &t().settings.prefs;
    macro_rules! draw {
        ($id:literal, $title:expr) => {
            Drawer { page, id: $id, title: $title }
        };
    }
    // a switch of the settings: its row, and the field of the same name
    macro_rules! toggle {
        ($id:literal $field:ident) => {{
            let (title, hint) = said!($field);
            let draw = draw!($id, title);
            draw.switch(draw.row(hint), now.$field.unwrap_or_default(), |now, on| now.$field = Some(on))
        }};
    }
    // the same for a setting of the app, on or off as main starts it when the server says nothing of it
    let of_app = AppPreferences::of(now);
    macro_rules! app_toggle {
        ($id:literal $field:ident) => {{
            let (title, hint) = said!($field);
            let draw = draw!($id, title);
            draw.switch(draw.row(hint), of_app.$field, |now, on| now.$field = Some(on))
        }};
    }
    macro_rules! app_choice {
        ($id:literal $field:ident: $($key:literal),*) => {{
            let (title, hint) = said!($field);
            let draw = draw!($id, title);
            draw.choice(draw.row(hint), options!($field: $($key),*), of_app.$field.as_str(), &[], false, |now, id| now.$field = Some(id.into()))
        }};
    }
    macro_rules! claude {
        ($id:literal $row:ident $field:ident) => {{
            let (title, hint) = said!($row);
            claude_switch(&draw!($id, title), hint, |claude| &mut claude.$field)
        }};
    }
    let written = |value: Option<&str>| value.unwrap_or_default().to_owned();
    Some(match id {
        "language" => {
            let mut draw = draw!("language", rows.language.title);
            let chosen = now.language.as_ref().map_or(language(), |language| language.as_str()).to_owned();
            let options = vec![("fr".to_owned(), "Français".to_owned()), ("en".to_owned(), "English".to_owned())];
            draw.select(draw.row(rows.language.hint), options, &chosen, false, |now, id| now.language = Some(id.into()))
        }
        "timeFormat" => {
            let draw = draw!("timeFormat", rows.time_format.title);
            let chosen = written(now.time_format.as_ref().map(|format| format.as_str()));
            draw.choice(draw.row(rows.time_format.hint), options!(time_format: "auto", "24h", "12h"), &chosen, &[], false, |now, id| now.time_format = Some(id.into()))
        }
        "reduceMotion" => toggle!("reduceMotion" reduce_motion),
        "windowStyle" => {
            let picker = style::view(page, cx);
            block(page, "windowStyle", rows.window_style.title, rows.window_style.hint, picker)
        }
        "wallpaper" => {
            let room = cx.layout_size("styles").map_or(page.room, |[width, _]| width);
            let picker = wallpaper::view(page, room);
            block(page, "wallpaper", rows.wallpaper.title, rows.wallpaper.hint, picker)
        }
        "wallpaperVersion" if !is_built_in_wallpaper(wallpaper::chosen(now)) => return None,
        "wallpaperVersion" => {
            let version = now.wallpaper_version.as_ref().map_or("auto", |version| version.as_str()).to_owned();
            let options = WALLPAPER_VERSIONS.map(|key| (key.to_owned(), rows.wallpaper_version.options.get(key).unwrap_or(key).to_owned()));
            let choices = options.iter().map(|(key, name)| Choice::new(key, name.clone())).collect();
            let at = options.iter().position(|(key, _)| *key == version);
            let choice = segmented("wallpaperVersion", rows.wallpaper_version.title, choices, at).on_choose(|app: &mut Snowkite, at, tx| {
                style::restyle(app, tx, |now| now.wallpaper_version = Some(WALLPAPER_VERSIONS[at].into()));
            });
            let draw = draw!("wallpaperVersion", rows.wallpaper_version.title);
            draw.end(draw.row(rows.wallpaper_version.hint).control(choice.build(draw.theme())))
        }
        "panelOpacity" => {
            let words = &rows.panel_opacity;
            let hint = if wallpaper::chosen(now).is_empty() { words.hint } else { words.hint_over };
            let slider = wallpaper::opacity(page);
            let draw = draw!("panelOpacity", words.title);
            draw.end(draw.row(hint).control(slider))
        }
        "threadFont" => {
            let mut draw = draw!("threadFont", rows.thread_font.title);
            let chosen = written(now.thread_font.as_ref().map(|font| font.as_str()));
            draw.select(draw.row(rows.thread_font.hint), options!(thread_font: "ui", "system", "inter", "jakarta", "mono"), &chosen, false, |now, id| {
                now.thread_font = Some(id.into())
            })
        }
        "terminalThread" => toggle!("terminalThread" terminal_thread),
        "aquarium" => {
            let picker = (now.aquarium == Some(true)).then(|| banner::view(page, cx));
            let picker = picker.map(|picker| col().w_full().px(BLOCK_SIDE).pb(14.0).child(picker));
            col().w_full().child(toggle!("aquarium" aquarium)).children(picker)
        }
        "bannerPlace" if now.aquarium != Some(true) => return None,
        "bannerPlace" => app_choice!("bannerPlace" banner_place: "bottom", "top"),
        "appIcon" if cfg!(target_os = "macos") => {
            let picker = dock_icon::view(page);
            let draw = draw!("appIcon", rows.app_icon.title);
            draw.end(draw.row(rows.app_icon.hint).control(picker))
        }
        "sound" => {
            let draw = draw!("sound", rows.sound.title);
            let sound = switch("sound-switch", rows.sound.title, !app.state.desk.ui().muted).on_change(|app: &mut Snowkite, _, tx| app.act(tx, |desk| desk.toggle_sound()));
            draw.end(draw.row(rows.sound.hint).beside().control(sound.build(draw.theme())))
        }
        "notifications" => toggle!("notifications" notifications),
        "timestamps" => toggle!("timestamps" timestamps),
        "turnDuration" => toggle!("turnDuration" turn_duration),
        "detailedActions" => toggle!("detailedActions" detailed_actions),
        "copyOnSelect" => toggle!("copyOnSelect" copy_on_select),
        "sendKey" => app_choice!("sendKey" send_key: "enter", "mod"),
        "notifyAsks" => app_toggle!("notifyAsks" notify_asks),
        "notifyDone" => app_toggle!("notifyDone" notify_done),
        "notifyErrors" => app_toggle!("notifyErrors" notify_errors),
        "keepAwake" => app_toggle!("keepAwake" keep_awake),
        "lidAwake" if cfg!(target_os = "macos") => lid_awake(&draw!("lidAwake", rows.lid_awake.title), of_app.keep_awake),
        "confirmQuit" => app_toggle!("confirmQuit" confirm_quit),
        "notch" => app_toggle!("notch" notch),
        "notchOpens" | "notchSize" if !of_app.notch => return None,
        "notchOpens" => app_choice!("notchOpens" notch_opens: "never", "asks", "all"),
        "notchSize" => app_choice!("notchSize" notch_size: "small", "medium", "large"),
        "autoUpdate" if update::by_hand(app) => {
            let draw = draw!("autoUpdate", rows.auto_update.title);
            let releases = Button::new("update-releases", rows.auto_update.releases).on_press(|_: &mut Snowkite, tx: &mut Tx| {
                open_link(update::RELEASES, tx);
            });
            draw.end(draw.row(rows.auto_update.by_hand).control(releases.build(draw.theme())))
        }
        "autoUpdate" => app_toggle!("autoUpdate" auto_update),
        "threadSize" => app_choice!("threadSize" thread_size: "small", "medium", "large", "larger"),
        "threadWidth" => app_choice!("threadWidth" thread_width: "narrow", "medium", "full"),
        "gitModel" => app_choice!("gitModel" git_model: "haiku", "sonnet", "opus"),
        "gitDraft" => app_toggle!("gitDraft" git_draft),
        "branchPrefix" => {
            let words = &rows.branch_prefix;
            let draw = draw!("branchPrefix", words.title);
            let branch = worktree_names("", "apple pay", 1, js::trim(&of_app.branch_prefix)).branch;
            let hint = look::words(&[(words.hint, false), (" ", false), (&branch, true)], HINT, draw.theme()).color(draw.theme().colors.text_muted);
            let clean = |typed: &str| js::trim(&js::head(typed, MAX_BRANCH_PREFIX)).to_owned();
            let field = draw.field_of("", |fields| &mut fields.branch_prefix, &app.settings.fields.branch_prefix, clean, |now, said| now.branch_prefix = Some(said.to_owned()));
            let field = field.build(draw.theme());
            let field = if draw.page.width <= PHONE { field } else { col().w(CONTROL).child(field) };
            draw.end(draw.row("").extra(hint).control(field))
        }
        "worktreesFolder" => {
            let words = &rows.worktrees_folder;
            let draw = draw!("worktreesFolder", words.title);
            let set: Set = |now, said| now.worktrees_folder = Some(said.to_owned());
            let field = draw.field(words.placeholder, |fields| &mut fields.worktrees_folder, &app.settings.fields.worktrees_folder, usize::MAX, set);
            draw.end(draw.row(words.hint).wide().control(field.build(draw.theme())))
        }
        "cleanCaches" => {
            let words = &rows.clean_caches;
            let draw = draw!("cleanCaches", words.title);
            let freed = (now.caches_freed.unwrap_or_default() / GIGABYTE).round();
            let hint = if freed > 0.0 { format!("{} {}", words.hint, (words.freed)(freed)) } else { words.hint.to_owned() };
            draw.switch(draw.row(&hint), of_app.clean_caches, |now, on| now.clean_caches = Some(on))
        }
        "cleanWorktreesDays" => {
            let words = &rows.clean_worktrees_days;
            let draw = draw!("cleanWorktreesDays", words.title);
            let options = CLEAN_WORKTREES_DAYS.map(|days| (days.to_string(), if days == 0 { words.never.to_owned() } else { (words.after)(days as f64) })).to_vec();
            let chosen = of_app.clean_worktrees_days.to_string();
            draw.choice(draw.row(words.hint), options, &chosen, &[], false, |now, id| now.clean_worktrees_days = id.parse().ok())
        }
        "projectScripts" => block(page, "projectScripts", rows.project_scripts.title, rows.project_scripts.hint, saved::scripts(app, cx)),
        "tagRules" => block(page, "tagRules", rows.tag_rules.title, t().settings.rules.intro, tags::rules(app, cx)),
        "savedTags" => block(page, "savedTags", rows.saved_tags.title, rows.saved_tags.hint, tags::saved(app, cx)),
        "terminalMode" => {
            let words = &rows.terminal_mode;
            let draw = draw!("terminalMode", words.title);
            let available = app.state.workspace.tabs.available();
            let chosen = now.terminal_mode.as_ref().map_or("external", |mode| mode.as_str()).to_owned();
            let hint = if available { words.hint } else { words.unavailable };
            let off: &[&str] = if available || chosen == "internal" { &[] } else { &["internal"] };
            draw.choice(draw.row(hint), options!(terminal_mode: "external", "internal"), &chosen, off, false, |now, id| now.terminal_mode = Some(id.into()))
        }
        "terminal" => {
            let mut draw = draw!("terminal", rows.terminal.title);
            let chosen = now.terminal.as_ref().map_or("cmd", |terminal| terminal.as_str()).to_owned();
            let there = &app.settings.terminals;
            let mut options: Vec<(String, String)> = there.iter().map(|choice| (choice.id.as_str().to_owned(), choice.name.clone())).collect();
            if !options.iter().any(|(id, _)| *id == chosen) {
                options.insert(0, (chosen.clone(), rows.terminal.unavailable.to_owned()));
            }
            draw.select(draw.row(rows.terminal.hint), options, &chosen, there.is_empty(), |now, id| now.terminal = Some(id.into()))
        }
        "maxLive" => live_sessions(&draw!("maxLive", rows.max_live.title)),
        "model" => {
            let mut draw = draw!("model", rows.model.title);
            let options = models().map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec();
            let chosen = now.model.clone().unwrap_or_default();
            draw.select(draw.row(rows.model.hint), options, &chosen, false, |now, id| now.model = Some(id.to_owned()))
        }
        "effort" => {
            let draw = draw!("effort", rows.effort.title);
            let tune = &t().composer.tune;
            let steps = ["low", "medium", "high", "xhigh", "max"].map(|step| (step.to_owned(), tune.effort_steps.get(step).unwrap_or(step).to_owned()));
            let options = std::iter::once((String::new(), tune.default_effort.to_owned())).chain(steps).collect();
            let chosen = written(now.effort.as_ref().map(|effort| effort.as_str()));
            draw.choice(draw.row(rows.effort.hint), options, &chosen, &[], false, |now, id| now.effort = Some(id.into()))
        }
        "permissions" => permissions(&draw!("permissions", rows.permissions.title)),
        "remoteByDefault" => toggle!("remoteByDefault" remote_by_default),
        "absenceRecap" => toggle!("absenceRecap" absence_recap),
        "pipelineNews" => toggle!("pipelineNews" pipeline_news),
        "autoPip" => toggle!("autoPip" auto_pip),
        "agentCursor" => toggle!("agentCursor" agent_cursor),
        "autoTag" => toggle!("autoTag" auto_tag),
        "sectionsByTag" => toggle!("sectionsByTag" sections_by_tag),
        "tagColors" => {
            let (title, hint) = said!(tag_colors);
            let draw = draw!("tagColors", title);
            draw.switch(draw.row(hint), now.tag_colors.unwrap_or(true), |now, on| now.tag_colors = Some(on))
        }
        "promptSuggestions" => toggle!("promptSuggestions" prompt_suggestions),
        "cacheTimer" => toggle!("cacheTimer" cache_timer),
        "automataPaused" => toggle!("automataPaused" automata_paused),
        "tailscaleTrust" => toggle!("tailscaleTrust" tailscale_trust),
        "agentNote" => {
            let draw = draw!("agentNote", rows.agent_note.title);
            let placeholder = t().settings.habits.agent_note_placeholder;
            let field = draw.field(placeholder, |fields| &mut fields.agent_note, &app.settings.fields.agent_note, AGENT_NOTE, |now, said| now.agent_note = Some(said.to_owned()));
            draw.end(draw.row(rows.agent_note.hint).wide().control(field.rows(3, 10).build(draw.theme())))
        }
        "isolate" => {
            let mut draw = draw!("isolate", rows.isolate.title);
            let chosen = written(now.isolate.as_ref().map(|mode| mode.as_str()));
            draw.select(draw.row(rows.isolate.hint), options!(isolate: "busy", "always", "never"), &chosen, false, |now, id| now.isolate = Some(id.into()))
        }
        "accountsBrowser" => {
            let draw = draw!("accountsBrowser", rows.accounts_browser.title);
            let chosen = written(now.accounts_browser.as_ref().map(|browser| browser.as_str()));
            draw.choice(draw.row(rows.accounts_browser.hint), options!(accounts_browser: "shared", "chrome"), &chosen, &[], false, |now, id| now.accounts_browser = Some(id.into()))
        }
        "keptSites" => {
            let draw = draw!("keptSites", rows.kept_sites.title);
            let set: Set = |now, said| now.kept_sites = Some(said.split('\n').map(str::to_owned).collect());
            let field = draw.field(rows.kept_sites.placeholder, |fields| &mut fields.kept_sites, &app.settings.fields.kept_sites, usize::MAX, set);
            draw.end(draw.row(rows.kept_sites.hint).wide().control(field.rows(3, 10).build(draw.theme())))
        }
        "cacheTtl" => {
            let draw = draw!("cacheTtl", rows.cache_ttl.title);
            let chosen = written(now.cache_ttl.as_ref().map(|ttl| ttl.as_str()));
            let off = !now.cache_timer.unwrap_or_default();
            draw.choice(draw.row(rows.cache_ttl.hint), options!(cache_ttl: "auto", "5m", "1h"), &chosen, &[], off, |now, id| now.cache_ttl = Some(id.into()))
        }
        "cacheLead" => {
            let words = &rows.cache_lead;
            let mut draw = draw!("cacheLead", words.title);
            let options = CACHE_LEADS.map(|minutes| (minutes.to_string(), if minutes == 0 { words.auto.to_owned() } else { (words.before)(minutes as f64) })).to_vec();
            let (chosen, off) = (now.cache_lead.unwrap_or_default().to_string(), !now.cache_timer.unwrap_or_default());
            draw.select(draw.row(words.hint), options, &chosen, off, |now, id| now.cache_lead = id.parse().ok())
        }
        "cacheCostLimit" => {
            let mut draw = draw!("cacheCostLimit", rows.cache_cost_limit.title);
            let options = CACHE_COSTS.map(|limit| (limit.to_string(), dollars(locale(), limit, false))).to_vec();
            let (chosen, off) = (now.cache_cost_limit.unwrap_or(0.5).to_string(), !now.cache_timer.unwrap_or_default());
            draw.select(draw.row(rows.cache_cost_limit.hint), options, &chosen, off, |now, id| now.cache_cost_limit = id.parse().ok())
        }
        "cacheCostStyle" => {
            let draw = draw!("cacheCostStyle", rows.cache_cost_style.title);
            let chosen = written(now.cache_cost_style.as_ref().map(|style| style.as_str()));
            let off = !now.cache_timer.unwrap_or_default();
            draw.choice(draw.row(rows.cache_cost_style.hint), options!(cache_cost_style: "usd", "times"), &chosen, &[], off, |now, id| now.cache_cost_style = Some(id.into()))
        }
        "autoTagFallback" => {
            if !now.auto_tag.unwrap_or_default() || now.saved_tags.as_ref().is_none_or(Vec::<SavedTag>::is_empty) {
                return None;
            }
            let draw = draw!("autoTagFallback", rows.auto_tag_fallback.title);
            let chosen = now.auto_tag_fallback.as_ref().map_or("suggest", |fallback| fallback.as_str()).to_owned();
            draw.choice(draw.row(rows.auto_tag_fallback.hint), options!(auto_tag_fallback: "suggest", "none"), &chosen, &[], false, |now, id| {
                now.auto_tag_fallback = Some(id.into())
            })
        }
        "autoTagRule" => {
            if !now.auto_tag.unwrap_or_default() {
                return None;
            }
            let words = &rows.auto_tag_rule;
            let draw = draw!("autoTagRule", words.title);
            let field =
                draw.field(words.placeholder, |fields| &mut fields.auto_tag_rule, &app.settings.fields.auto_tag_rule, RULE, |now, said| now.auto_tag_rule = Some(said.to_owned()));
            draw.end(draw.row(words.hint).wide().control(field.rows(2, 8).build(draw.theme())))
        }
        "sessionLayout" => {
            let draw = draw!("sessionLayout", rows.session_layout.title);
            let chosen = written(now.session_layout.as_ref().map(|layout| layout.as_str()));
            draw.choice(draw.row(rows.session_layout.hint), options!(session_layout: "windows", "tabs"), &chosen, &[], false, |now, id| now.session_layout = Some(id.into()))
        }
        "tabsBySection" | "quietTabs" | "restoreTabs" if now.session_layout != Some(SessionLayout::Tabs) => return None,
        "tabsBySection" => toggle!("tabsBySection" tabs_by_section),
        "quietTabs" => {
            let words = &rows.quiet_tabs;
            let draw = draw!("quietTabs", words.title);
            let options = QUIET_DAYS.map(|days| (days.to_string(), if days == 0 { words.never.to_owned() } else { (words.after)(days as f64) })).to_vec();
            let chosen = now.quiet_tabs.unwrap_or_default().to_string();
            draw.choice(draw.row(words.hint), options, &chosen, &[], false, |now, id| now.quiet_tabs = id.parse().ok())
        }
        "restoreTabs" => toggle!("restoreTabs" restore_tabs),
        "nextAfterAnswer" => toggle!("nextAfterAnswer" next_after_answer),
        "shareMemory" => {
            let draw = draw!("shareMemory", rows.share_memory.title);
            draw.switch(draw.row(rows.share_memory.hint), now.share_memory.unwrap_or(false), |now, on| now.share_memory = Some(on))
        }
        "resumeWork" => {
            let draw = draw!("resumeWork", rows.resume_work.title);
            draw.switch(draw.row(rows.resume_work.hint), now.resume_work.unwrap_or(true), |now, on| now.resume_work = Some(on))
        }
        "keepCheckpoints" => {
            let draw = draw!("keepCheckpoints", rows.keep_checkpoints.title);
            // an older server says nothing of it, and keeps them
            draw.switch(draw.row(rows.keep_checkpoints.hint), now.keep_checkpoints.unwrap_or(true), |now, on| now.keep_checkpoints = Some(on))
        }
        "computerApps" => {
            if is_device(scope) {
                return None;
            }
            agreed_apps(&draw!("computerApps", rows.computer_apps.title))
        }
        "gitSuggest" => toggle!("gitSuggest" git_suggest),
        "gitStyle" => {
            let words = &rows.git_style;
            let draw = draw!("gitStyle", words.title);
            let chosen = written(now.git_style.as_ref().map(|style| style.as_str()));
            let hint = words.hints.get(&chosen).unwrap_or_default();
            draw.choice(draw.row(hint), options!(git_style: "repo", "conventional", "short"), &chosen, &[], false, |now, id| now.git_style = Some(id.into()))
        }
        "gitRule" => {
            let words = &rows.git_rule;
            let draw = draw!("gitRule", words.title);
            let field = draw.field(words.placeholder, |fields| &mut fields.git_rule, &app.settings.fields.git_rule, RULE, |now, said| now.git_rule = Some(said.to_owned()));
            draw.end(draw.row(words.hint).wide().control(field.rows(2, 8).build(draw.theme())))
        }
        "gitReview" => toggle!("gitReview" git_review),
        "gitPullRule" => {
            let words = &rows.git_pull_rule;
            let draw = draw!("gitPullRule", words.title);
            let set: Set = |now, said| now.git_pull_rule = Some(said.to_owned());
            let field = draw.field(words.placeholder, |fields| &mut fields.git_pull_rule, &app.settings.fields.git_pull_rule, RULE, set);
            draw.end(draw.row(words.hint).wide().control(field.rows(2, 8).build(draw.theme())))
        }
        "gitMerge" => {
            let words = &rows.git_merge;
            let draw = draw!("gitMerge", words.title);
            let methods = ["squash", "merge", "rebase"].map(|method| (method.to_owned(), t().git.pr.methods.get(method).unwrap_or(method).to_owned()));
            let options = std::iter::once((String::new(), words.repository.to_owned())).chain(methods).collect();
            let chosen = written(now.git_merge.as_ref().map(|method| method.as_str()));
            draw.choice(draw.row(words.hint), options, &chosen, &[], false, |now, id| now.git_merge = Some(id.into()))
        }
        "thinking" => claude!("thinking" thinking always_thinking_enabled),
        "autoCompact" => claude!("autoCompact" auto_compact auto_compact_enabled),
        "autoContinue" => claude!("autoContinue" auto_continue auto_continue_at_usage_limit),
        "autoModeInPlan" => claude!("autoModeInPlan" auto_mode_in_plan use_auto_mode_during_plan),
        "workflows" => claude!("workflows" workflows enable_workflows),
        "ultracodeKeyword" => claude!("ultracodeKeyword" ultracode_keyword workflow_keyword_trigger_enabled),
        "artifacts" => claude!("artifacts" artifacts enable_artifact),
        "outputStyle" => {
            let words = &rows.output_style;
            let mut draw = draw!("outputStyle", words.title);
            let defaults = app.state.store.claude_defaults();
            let name = |style: &str| if style.is_empty() || style == "default" { words.default.to_owned() } else { style.to_owned() };
            let own = defaults.and_then(|defaults| defaults.current.output_style.clone()).unwrap_or_default();
            let chosen = now.claude.as_ref().and_then(|claude| claude.output_style.clone()).unwrap_or_default();
            let mut styles = defaults.map(|defaults| defaults.output_styles.clone()).unwrap_or_default();
            if !chosen.is_empty() && !styles.contains(&chosen) {
                styles.push(chosen.clone());
            }
            let options = std::iter::once((String::new(), (prefs.inherit)(&name(&own)))).chain(styles.into_iter().map(|style| (style.clone(), name(&style)))).collect();
            claude_select(&mut draw, words.hint, options, &chosen, |now, own, id| now.output_style = unless(id, &own.output_style))
        }
        "responseLanguage" => {
            let words = &rows.response_language;
            let draw = draw!("responseLanguage", words.title);
            let own = app.state.store.claude_defaults().and_then(|defaults| defaults.current.language.clone());
            let set: Set = |now, said| now.claude.get_or_insert_default().language = (!said.trim().is_empty()).then(|| said.to_owned());
            let field = draw.field(own.as_deref().unwrap_or(words.english), |fields| &mut fields.response_language, &app.settings.fields.response_language, LANGUAGE, set);
            let field = field.build(draw.theme());
            let field = if draw.page.width <= PHONE { field } else { col().w(CONTROL).child(field) };
            draw.end(draw.row(words.hint).control(field))
        }
        "idleCompact" => {
            let words = &rows.idle_compact;
            let mut draw = draw!("idleCompact", words.title);
            let options = IDLE_MINUTES.map(|minutes| (minutes.to_string(), if minutes == 0 { words.off.to_owned() } else { (words.after)(minutes as f64) })).to_vec();
            let chosen = now.idle_compact.unwrap_or_default().to_string();
            draw.select(draw.row(words.hint), options, &chosen, false, |now, id| now.idle_compact = id.parse().ok())
        }
        "workflowSize" => {
            let words = &rows.workflow_size;
            let mut draw = draw!("workflowSize", words.title);
            let own = app.state.store.claude_defaults().and_then(|defaults| defaults.current.workflow_size_guideline.clone());
            let inherited = words.options.get(own.as_ref().map_or("medium", |size| size.as_str())).unwrap_or_default();
            let mut options = vec![(String::new(), (prefs.inherit)(inherited))];
            options.extend(options!(workflow_size: "small", "medium", "large", "unrestricted"));
            let chosen = written(now.claude.as_ref().and_then(|claude| claude.workflow_size_guideline.as_ref()).map(|size| size.as_str()));
            claude_select(&mut draw, words.hint, options, &chosen, |now, own, id| {
                now.workflow_size_guideline = unless(id.map(|id| id.as_str().into()), &own.workflow_size_guideline)
            })
        }
        "inbound" => {
            let words = &rows.inbound;
            let mut draw = draw!("inbound", words.title);
            let own = app.state.store.claude_defaults().and_then(|defaults| defaults.current.cross_session_inbound.clone());
            let inherited = words.options.get(own.as_ref().map_or("default", |policy| policy.as_str())).unwrap_or_default();
            let mut options = vec![(String::new(), (prefs.inherit)(inherited))];
            options.extend(options!(inbound: "accept", "hold", "refuse"));
            let chosen = written(now.claude.as_ref().and_then(|claude| claude.cross_session_inbound.as_ref()).map(|policy| policy.as_str()));
            claude_select(&mut draw, words.hint, options, &chosen, |now, own, id| now.cross_session_inbound = unless(id.map(|id| id.as_str().into()), &own.cross_session_inbound))
        }
        "roots" => roots(&draw!("roots", rows.roots.title)),
        "defaultFolder" => {
            let mut draw = draw!("defaultFolder", rows.default_folder.title);
            let roots = now.roots.as_deref().unwrap_or_default();
            let options: Vec<(String, String)> = roots.iter().map(|root| (root.clone(), home_relative(root))).collect();
            let kept = now.default_folder.as_ref().filter(|folder| roots.contains(folder)).or(roots.first()).cloned().unwrap_or_default();
            let alone = roots.len() < 2;
            draw.select(draw.row(rows.default_folder.hint), options, &kept, alone, |now, id| now.default_folder = Some(id.to_owned()))
        }
        "journalFolder" => {
            let draw = draw!("journalFolder", rows.journal_folder.title);
            let field =
                draw.field("", |fields| &mut fields.journal_folder, &app.settings.fields.journal_folder, usize::MAX, |now, said| now.journal_folder = Some(said.to_owned()));
            draw.end(draw.row(rows.journal_folder.hint).wide().control(field.build(draw.theme())))
        }
        "automataFolder" => {
            let draw = draw!("automataFolder", rows.automata_folder.title);
            let placeholder = t().settings.dialog.automata_folder_placeholder;
            let field = draw.field(
                placeholder,
                |fields| &mut fields.automata_folder,
                &app.settings.fields.automata_folder,
                usize::MAX,
                |now, said| now.automata_folder = Some(said.to_owned()),
            );
            draw.end(draw.row(rows.automata_folder.hint).wide().control(field.build(draw.theme())))
        }
        "automata" => {
            let draw = draw!("automata", rows.automata.title);
            let open = Button::new("automata-open", rows.automata.action).on_press(|app: &mut Snowkite, tx: &mut Tx| {
                close(app, tx);
                app.act(tx, |desk| desk.open_automata(true, None, None, false));
            });
            draw.end(draw.row(rows.automata.hint).control(open.build(draw.theme())))
        }
        "runPermissionMinutes" => {
            let words = &rows.run_permission_minutes;
            let mut draw = draw!("runPermissionMinutes", words.title);
            let options = RUN_MINUTES.map(|minutes| (minutes.to_string(), if minutes == 0 { words.off.to_owned() } else { (words.after)(minutes as f64) })).to_vec();
            let chosen = now.run_permission_minutes.unwrap_or_default().to_string();
            draw.select(draw.row(words.hint), options, &chosen, false, |now, id| now.run_permission_minutes = id.parse().ok())
        }
        "hooksAddress" => hooks_address(&draw!("hooksAddress", rows.hooks_address.title)),
        "version" => {
            let draw = draw!("version", rows.version.title);
            let row = draw.row(if is_limited(scope) { "" } else { rows.version.hint }).mark(icons::marks::snowkite(24.0)).badge(programs::version());
            draw.end(if is_device(scope) { row } else { row.control(notices::update_action(app, cx)) })
        }
        "claude" => programs::agents(app, cx),
        "checkup" => programs::tools(app, cx),
        "links" => links(&draw!("links", rows.links.title)),
        "star" => {
            let draw = draw!("star", rows.star.title);
            let star = Button::new("star-open", rows.star.action).icon(icons::star()).on_press(|app: &mut Snowkite, tx: &mut Tx| {
                // asked no more
                let over = ended(parse_prompt(app.state.desk.kept("star-prompt").unwrap_or(&serde_json::Value::Null)));
                app.act(tx, |desk| desk.keep("star-prompt", serde_json::to_value(over).unwrap_or_default()));
                open_link(REPOSITORY, tx);
            });
            draw.end(draw.row(rows.star.hint).control(star.build(draw.theme())))
        }
        _ => return None,
    })
}

type SetClaude = fn(&mut ClaudeSettings, &ClaudeSettings, Option<String>);

/// One of a list, the first being what Claude Code does anyway.
fn claude_select(draw: &mut Drawer, hint: &str, options: Vec<(String, String)>, chosen: &str, set: SetClaude) -> El {
    let key = draw.id;
    let row = draw.row(hint);
    let width = menu_width(&options, draw.page.width);
    let options = options.into_iter().map(|(id, name)| Opt::new(id, name)).collect();
    let menu = select(key, draw.title, options, Some(chosen), draw.page.is_open(key)).list_width(CONTROL);
    let menu = menu.on_open(move |app: &mut Snowkite, open, _| app.settings.fields.open = open.then(|| key.to_owned()));
    let menu = menu.on_choose(move |app: &mut Snowkite, id: &str, tx| set_claude(app, tx, |now, own| set(now, own, (!id.is_empty()).then(|| id.to_owned()))));
    let phone = draw.page.width <= PHONE;
    let (theme, layer) = (draw.page.theme, &mut draw.page.layer);
    let control = menu.build(theme, layer);
    let control = if phone { col().w_full().child(control) } else { col().w(width).child(control) };
    draw.end(row.control(control))
}

/// The apps of the Mac every session may use without asking, each to take back (`src/command/AgreedAppsRow.tsx`).
fn agreed_apps(draw: &Drawer) -> El {
    let words = &t().settings.prefs.rows.computer_apps;
    let (app, c) = (draw.page.app, &draw.theme().colors);
    let apps = &app.settings.computer_apps;
    let row = draw.row(words.hint);
    if apps.is_empty() {
        return draw.end(row.beside().control(text(words.none).key("computerApps-none").font(sizes::BODY).color(c.text_muted)));
    }
    let mut list = col().key("computerApps-list").w_full().role("list").label(draw.title);
    for (at, one) in apps.iter().enumerate() {
        if at > 0 {
            list = list.child(el().w_full().h(1.0).fill(c.tint_2));
        }
        list = list.child(agreed_app(draw, one));
    }
    draw.end(row.wide().control(list))
}

fn agreed_app(draw: &Drawer, one: &ComputerApp) -> El {
    let words = &t().settings.prefs.rows.computer_apps;
    let id = one.bundle_id.clone();
    let forget = Button::new(format!("computerApps-remove-{id}"), words.remove).tone(Tone::Quiet);
    let forget = forget.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::ComputerForget { bundle_id: id.clone() }));
    });
    let name = text(one.name.clone()).font(sizes::BODY).color(draw.theme().colors.text).truncate().grow(1.0).min_w(0.0);
    row()
        .key(format!("computerApps-{}", one.bundle_id))
        .w_full()
        .min_h(40.0)
        .gap(8.0)
        .items_center()
        .role("listitem")
        .child(app_icon(draw.page.app, "apps", Some(one), IconSize::Small))
        .child(name)
        // its words are the same on every line: what is read out says which app
        .child(forget.build(draw.theme()).label((words.remove_label)(&one.name)))
}

/// The permission a session starts with: a word each, a sentence when pointed at.
fn permissions(draw: &Drawer) -> El {
    let modes = &t().composer.tune.modes;
    let ids = ["auto", "acceptEdits", "manual", "plan"];
    let chosen = draw.page.now.permission_mode.as_ref().and_then(|mode| ids.iter().position(|id| *id == mode.as_str()));
    let choices = ids.map(|id| Choice::new(id, modes.get(id).unwrap_or(id)).help(mode_label(id.into(), false))).into_iter().collect();
    let control =
        segmented("permissions", draw.title, choices, chosen).on_choose(move |app: &mut Snowkite, at, tx| change(app, tx, |now| now.permission_mode = Some(ids[at].into())));
    draw.end(draw.row(t().settings.prefs.rows.permissions.hint).control(control.build(draw.theme())))
}

/// How many sessions may be alive at once, the places taken, and what waits for one.
fn live_sessions(draw: &Drawer) -> El {
    let said = &t().settings.prefs.rows.max_live;
    let app = draw.page.app;
    let c = &draw.theme().colors;
    let places = app.settings.places.as_ref();
    // OFFICE_MAX_LIVE wins: the field shows the number in effect
    let fixed = places.filter(|places| places.locked).map(|places| places.max);
    let value = fixed.or(draw.page.now.max_live);
    let mut row = draw.row(said.hint);
    if let Some(places) = places {
        let hint = |words: String| text(words).font(HINT).color(c.text_muted).wrap();
        if fixed.is_some() {
            row = row.extra(hint(said.locked.to_owned()));
        }
        let kept = places.max.saturating_sub(places.shared);
        let taken = (said.taken)(places.live as f64, places.max as f64);
        row = row.extra(hint(if kept > 0 { format!("{taken} {}", (said.kept)(kept as f64)) } else { taken }));
        let max = value.unwrap_or_else(|| DEFAULT_MAX_LIVE.into());
        if heavy_for(max as u32, places.memory as f64) {
            let needed = max as f64 * f64::from(SESSION_MEMORY_MB) * 1024.0 * 1024.0;
            let warning = (said.heavy)(&frame::gigabytes(needed, locale()), &frame::gigabytes(places.memory as f64, locale()));
            let icon = icons::sized(icons::alert(), sizes::ICON_MD).color(c.permission);
            let words = text(warning).font(sizes::SMALL).color(c.permission).wrap().shrink();
            row = row.extra(row_of(icon, words).key("maxLive-heavy").role("status"));
        }
        if !places.waiting.is_empty() {
            let names = places.waiting.iter().map(|each| each.title.as_str()).collect::<Vec<_>>().join(", ");
            row = row.extra(hint((said.waiting)(&names)).role("status"));
        }
    }
    let bounds = u64::from(MIN_MAX_LIVE)..=u64::from(MAX_MAX_LIVE);
    let field = NumberField::new("maxLive-field", draw.title, &app.settings.fields.live, value, bounds, DEFAULT_MAX_LIVE.into()).disabled(fixed.is_some());
    let field = field.on_change(|app: &mut Snowkite| &mut app.settings.fields.live, |app: &mut Snowkite, value, tx| change(app, tx, |now| now.max_live = value));
    let field = field.build(draw.theme());
    draw.end(row.control(field.w(80.0)))
}

fn row_of(icon: El, words: El) -> El {
    row().w_full().gap(8.0).items_start().child(icon).child(words)
}

fn roots(draw: &Drawer) -> El {
    let app = draw.page.app;
    let store = &app.state.store;
    let list = folders::Folders {
        roots: draw.page.now.roots.as_deref().unwrap_or_default(),
        suggestions: store.root_suggestions(),
        locked: store.roots_locked(),
        other: &app.settings.fields.other_folder,
        other_of: |app| &mut app.settings.fields.other_folder,
        change: |app, tx, edit| change(app, tx, |now| edit(now.roots.get_or_insert_default())),
    };
    let picked = |app: &mut Snowkite, path: &std::path::Path, tx: &mut Tx| {
        let folder = path.to_string_lossy().into_owned();
        change(app, tx, |now| {
            let roots = now.roots.get_or_insert_default();
            if !roots.contains(&folder) {
                roots.push(folder);
            }
        });
    };
    draw.end(draw.row(t().settings.prefs.rows.roots.hint).wide().control(list.build(picked, draw.theme())))
}

fn hooks_address(draw: &Drawer) -> El {
    let app = draw.page.app;
    let (theme, said) = (draw.theme(), &t().settings.prefs.rows.hooks_address);
    let c = &theme.colors;
    let set: Set = |now, typed| now.hooks_address = Some(typed.to_owned());
    let field = draw.field("https://hooks.example.com", |fields| &mut fields.hooks_address, &app.settings.fields.hooks_address, usize::MAX, set);
    let row = draw.row(said.hint).wide().control(field.build(theme));
    let note = |parts: &[(&str, bool)]| words(parts, HINT, theme).color(c.text_muted).w_full();
    let Some(port) = app.state.teams.automations().hooks_port else {
        return draw.end(row.control(note(&[(said.closed, false)])));
    };
    let copy = |key: &str, command: &str, copied: &Copied, kept: fn(&mut Snowkite) -> &mut Copied| copyable(command, false, copy_button(key, command, copied, kept), theme);
    let option = |name: &str, how: &str, code: Option<&str>, command: Option<El>| {
        let title = text(name.to_owned()).font(heavier(HINT, sizes::SEMIBOLD)).color(c.text);
        let mut parts = vec![(" · ", false), (how, false)];
        if let Some(code) = code {
            parts.extend([(" ", false), (code, true)]);
        }
        let how = row_of(title, words(&parts, HINT, theme).color(c.text_muted).grow(1.0).min_w(0.0)).gap(0.0);
        col().w_full().py(12.0).gap(8.0).role("listitem").child(how).children(command)
    };
    let fields = &app.settings.fields;
    let ngrok = format!("ngrok http --url={} {port}", said.ngrok_domain);
    let tunnel = format!("cloudflared tunnel --url http://localhost:{port}");
    let here = format!("http://localhost:{port}");
    let line = || el().w_full().h(1.0).fill(c.border);
    let list = col()
        .w_full()
        .role("list")
        .child(option("ngrok", said.ngrok, None, Some(copy("hooks-ngrok", &ngrok, &fields.copied_ngrok, |app| &mut app.settings.fields.copied_ngrok))))
        .child(line())
        .child(option("Cloudflare", said.cloudflare, Some(&here), None))
        .child(line())
        .child(option(said.quick_name, said.quick, None, Some(copy("hooks-tunnel", &tunnel, &fields.copied_tunnel, |app| &mut app.settings.fields.copied_tunnel))));
    draw.end(row.control(col().w_full().pt(8.0).child(note(&[(&(said.guide)(port as f64), false)]))).control(list))
}

fn links(draw: &Drawer) -> El {
    let theme = draw.theme();
    let said = &t().settings.prefs.rows.links;
    let news = Button::new("links-news", t().showcase.whats_new.reopen).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.open_whats_new(true));
    });
    let intro = Button::new("links-intro", said.intro).on_press(|app: &mut Snowkite, tx: &mut Tx| onboarding::replay(app, tx));
    let all = row().gap(8.0).flex_wrap().items_center().child(news.build(theme)).child(intro.build(theme));
    draw.end(draw.row("").control(all))
}
