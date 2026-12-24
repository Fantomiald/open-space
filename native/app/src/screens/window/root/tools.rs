//! The header's tools, at the foot of the rail (`src/command/Header.tsx`): the search, the mods, the usage, the account,
//! the phone that cannot reach this computer, the settings.

use atrium_core::protocol::{AppUpdate, WorkerSignIn};
use atrium_core::rules::shortcuts::{KeyNames, ShortcutAction, combo_keys, resolve_shortcuts};
use atrium_core::state::desk::SettingsSection;
use atrium_core::state::store::scope::is_device;
use atrium_core::words::{language, t};
use rune::time::LocalTime;
use rune::{Color, Cursor, Cx, El, Shadow, Tx, col, el, row};
use rune_kit::headless;

use super::presence::now_of;
use crate::desktop::update as updater;
use crate::kit::over::{helped_beside, over};
use crate::kit::ring;
use crate::screens::accounts::claude;
use crate::screens::shared::marks::{agent_choices, is_limited, quota_meter};
use crate::theme::sizes;
use crate::{Atrium, icons};

/// How often the usage is worked out again, in milliseconds.
const EVERY: f64 = 60_000.0;

/// A linked phone opens the mods the computer made: without any, neither their button nor the dashboards.
pub(super) fn no_mods(app: &Atrium) -> bool {
    is_limited(&app.state.store) && app.state.mods().is_empty()
}

/// A button of the header: an icon, its name, more in its tooltip, and a dot when something waits.
struct Tool {
    key: &'static str,
    name: String,
    help: String,
    icon: El,
    /// none for one that is not a switch
    pressed: Option<bool>,
    news: Option<Color>,
}

impl Tool {
    fn build(self, app: &Atrium, press: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let pressed = self.pressed == Some(true);
        let size = sizes::HEIGHT_LARGE;
        let mut body = row().size(size, size).center().radius(sizes::RADIUS_MD).fill(if pressed { c.panel_selected } else { Color::TRANSPARENT });
        body = body.hover_group().hover_fill(c.panel_selected).cursor(Cursor::Pointer);
        body = body.child(icons::sized(self.icon, sizes::ICON_MD).color(if pressed { c.text } else { c.text_muted }).group_color(c.text));
        if let Some(color) = self.news {
            let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: c.nav, inset: false };
            let dot = el().key(format!("{}-news", self.key)).size(8.0, 8.0).radius(4.0).fill(color).box_shadow(halo);
            body = body.child(dot.pin(None, Some(5.0), Some(5.0), None).a11y_hidden());
        }
        let news = self.news.filter(|_| self.help != self.name).map(|_| self.help.clone());
        let mut button = headless::Button::new(helped_beside(ring(body.key(self.key), theme).help(self.help))).label(self.name);
        if let Some(news) = news {
            button = button.description(news);
        }
        if let Some(pressed) = self.pressed {
            button = button.pressed(pressed);
        }
        button.on_press(press).build()
    }
}

/// The keys of a shortcut as the user set it, for a tooltip.
fn keys(app: &Atrium, action: ShortcutAction) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let name = |here: &str, there: &str| if mac { here } else { there }.to_owned();
    let names = KeyNames { r#mod: name("⌘", "Ctrl"), alt: name("⌥", "Alt"), shift: "⇧".into(), mac };
    resolve_shortcuts(&own).get(action.as_str()).map(|combo| combo_keys(combo, &names).join(if mac { "" } else { "+" })).unwrap_or_default()
}

/// Whether new sessions have more than one account or agent to start on: their switcher then carries the usage.
fn several_accounts(app: &Atrium) -> bool {
    let store = &app.state.store;
    let ready = |cli: &String| store.home(None).worker_status.get(cli) == Some(&WorkerSignIn::Ready);
    let agents = if is_limited(store) { 0 } else { agent_choices(store, None, None).iter().filter(|cli| ready(cli)).count() };
    let accounts = app.state.accounts.accounts().len();
    accounts > 0 && accounts + agents > 1
}

/// The usage, and what is open over the window when it is pointed at.
fn usage(app: &Atrium, cx: &Cx<Atrium>, layer: &mut Vec<El>) -> Option<El> {
    if several_accounts(app) {
        return None;
    }
    let store = &app.state.store;
    let reset = |at: f64, now: f64| {
        // in seconds or in milliseconds
        let at = if at < 1e12 { at * 1000.0 } else { at };
        reset_label(&LocalTime::at(at as i64), &LocalTime::at(now as i64))
    };
    quota_meter("quota", store.home(None).quota.as_ref(), store, now_of(app), app.root.quota, &app.look.theme, cx, layer, reset, |app: &mut Atrium, open, _| app.root.quota = open)
}

/// The details of the usage, over the window.
pub(super) fn usage_open(app: &Atrium, cx: &Cx<Atrium>) -> Option<El> {
    if !app.root.quota || app.part.is_some() {
        return None;
    }
    let mut layer = vec![];
    usage(app, cx, &mut layer)?;
    (!layer.is_empty()).then(|| over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
}

/// True when the usage shown is a minute old: a window empties by itself.
pub(super) fn follow_usage(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
    if app.state.store.home(None).quota.is_none() {
        return false;
    }
    let late = now - app.root.quota_at >= EVERY;
    if late {
        app.root.quota_at = now;
    }
    tx.wake_after(std::time::Duration::from_secs_f64((EVERY - (now - app.root.quota_at)).max(0.0) / 1000.0));
    late
}

pub(super) fn tools(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let c = &app.look.theme.colors;
    let words = &t().common.header;
    let ui = app.state.desk.ui();
    let tool = |key, name: &str, icon| Tool { key, name: name.to_owned(), help: name.to_owned(), icon, pressed: None, news: None };

    let search = Tool { help: (words.search_title)(&keys(app, ShortcutAction::Search)), ..tool("header-search", words.search, icons::search()) };
    let mut all = col().w_full().items_center().gap(2.0).child(search.build(app, |app, tx| app.act(tx, |desk| desk.open_palette(Some("")))));

    if !no_mods(app) {
        let news = app.state.mods().iter().any(|each| each.unread && !ui.open_mods.contains(&each.id));
        let help = if news { t().mods.news } else { t().mods.title };
        let mods = Tool { help: help.to_owned(), news: news.then_some(c.permission), ..tool("header-mods", t().mods.title, icons::mods()) };
        all = all.child(mods.build(app, |app, tx| app.act(tx, |desk| desk.open_mods_panel(true))).expanded(ui.mods_open));
    }

    all = all.children(usage(app, cx, &mut vec![]));
    if several_accounts(app) {
        all = all.child(claude::switcher(app, cx));
    }

    if let Some(said) = phone(app) {
        let phone = Tool { news: Some(c.permission), ..tool("header-phone", &said, icons::phone()) };
        all = all.child(phone.build(app, |app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Devices), None))));
    }

    // the app's own updater, else what the server says of another one
    let ready = match updater::told(app) {
        Some(told) => told["state"] == "ready",
        None => matches!(app.state.store.app_update(), Some(AppUpdate::Ready { .. })),
    };
    let outdated = app.state.store.outdated().next().is_some();
    let (name, help) = match (ready, outdated) {
        (true, _) => (words.settings_app_update, words.settings_app_update.to_owned()),
        (_, true) => (words.settings_update, words.settings_update.to_owned()),
        _ => (words.settings, (words.settings_title)(&keys(app, ShortcutAction::Settings))),
    };
    let settings = Tool { help, pressed: Some(ui.settings_open), news: (ready || outdated).then_some(c.error), ..tool("header-settings", name, icons::settings()) };
    all.child(settings.build(app, |app, tx| {
        let open = !app.state.desk.ui().settings_open;
        app.act(tx, |desk| desk.open_settings(open, None, None));
    }))
}

/// Only while the phone's access is on and does not work: nothing while it starts, nor on a linked phone.
fn phone(app: &Atrium) -> Option<String> {
    let store = &app.state.store;
    let on = store.preferences().and_then(|preferences| preferences.phone_access).unwrap_or(false);
    let reason = app.root.phone.as_deref().filter(|reason| on && *reason != "starting" && !is_device(store.scope()))?;
    Some((t().common.header.phone_down)(t().settings.devices.reasons.get(reason).unwrap_or(reason)))
}

/// When a usage window frees up: "today at 19:40", "tomorrow at 08:00", "Monday at 14:00".
// ponytail: `help::format::reset_label` on the system's zone, which is asked of jiff, no library of this crate
pub(super) fn reset_label(at: &LocalTime, now: &LocalTime) -> String {
    let words = &t().common.reset;
    let day = days(at);
    let said = match day - days(now) {
        ..=0 => words.today.to_owned(),
        1 => words.tomorrow.to_owned(),
        2..7 => {
            // 1 January 1970 was a Thursday
            let names = if language() == "fr" {
                ["jeudi", "vendredi", "samedi", "dimanche", "lundi", "mardi", "mercredi"]
            } else {
                ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"]
            };
            names[day.rem_euclid(7) as usize].to_owned()
        }
        _ => (words.on_date)(f64::from(at.day), &format!("{:02}", at.month)),
    };
    (words.at)(&said, &format!("{:02}:{:02}", at.hour, at.minute))
}

/// The days since 1 January 1970.
fn days(time: &LocalTime) -> i64 {
    // years that begin in March, for the longer February to be at their end
    let (year, month) = (i64::from(time.year) - i64::from(time.month < 3), i64::from((time.month + 9) % 12));
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * month + 2) / 5 + i64::from(time.day) - 1 - 719_468
}
