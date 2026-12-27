//! How a device is set, to test an app: its panel here, each of its lines in `rows`, the notification written under the
//! screen in `notification`. `src/command/SimulatorSettings.tsx`, less its menu, which is in `view/bar.rs`.

use std::collections::BTreeMap;

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::{Appearance, ClientMessage, Permission, PermissionAnswer, SimulatorSettingsAction, SimulatorState};
use snowkite_core::rules::simulator::session_of_simulator;
use snowkite_core::rules::simulator_settings::{ANDROID_PERMISSIONS, PERMISSIONS};
use snowkite_core::state::simulator::pick::chosen_app;
use snowkite_core::state::store::Connection;
use snowkite_core::state::{Change, simulator::Change as Told};
use snowkite_core::words::t;

use crate::kit::frames::view_bar;
use crate::kit::shown::skeleton_rows;
use crate::kit::{Button, Choice, icon_button, segmented, switch};
use crate::screens::simulator::view;
use crate::theme::sizes;
use crate::{Place, Snowkite, icons};

mod notification;
mod rows;
#[cfg(test)]
mod tests;

/// What is open and typed in the settings of a device, for as long as they show.
#[derive(Default)]
struct Open {
    window: Option<String>,
    /// what was asked over this connection: the app its permissions are for, if any
    read: Option<Option<String>>,
    /// the permissions of the app are in the place of the rest
    permissions: bool,
    erasing: bool,
    place: Option<rows::Written>,
    link: Option<rows::Written>,
    size: rows::Size,
}

#[derive(Default)]
pub struct SimulatorSettings {
    /// by device
    panels: BTreeMap<String, Open>,
    /// the notification being written, by session
    forms: BTreeMap<String, notification::Form>,
    /// the files on their way to each device: leaving its settings does not stop them
    adding: BTreeMap<String, Vec<rows::Added>>,
}

fn act(app: &mut Snowkite, id: &str, action: SimulatorSettingsAction, tx: &mut Tx) -> bool {
    let message = ClientMessage::SimulatorSettings { session_id: id.to_owned(), action };
    app.act(tx, |desk| desk.send(&message))
}

/// The app the permissions and the notifications are for: the one chosen in the bar, once built.
fn target<'a>(app: &'a Snowkite, id: &str) -> (&'a str, Option<&'a str>) {
    let here = app.state.simulators.apps.of(session_of_simulator(id));
    (chosen_app(here).map_or("", |(_, name)| name), here.and_then(|here| here.bundle_id.as_deref()))
}

impl Place for SimulatorSettings {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        if let Change::Simulator(Told::Settings(id)) = change
            && let Some(open) = app.simulator_settings.panels.get_mut(id)
        {
            open.size.answered();
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let window = tx.window_key().map(str::to_owned);
        let live = app.state.store.connection() == Connection::Live;
        let shown: Vec<String> = app.simulator_settings.panels.iter().filter(|(_, open)| open.window == window).map(|(id, _)| id.clone()).collect();
        let mut changed = false;
        for id in shown {
            let wanted = live.then(|| target(app, &id).1.map(str::to_owned));
            let Some(open) = app.simulator_settings.panels.get_mut(&id) else { continue };
            if open.read != wanted {
                open.read.clone_from(&wanted);
                if let Some(bundle_id) = wanted {
                    act(app, &id, SimulatorSettingsAction::Read { bundle_id }, tx);
                }
            }
            changed |= rows::rest(app, &id, tx);
        }
        rows::take_added(app, tx) | changed
    }
}

fn head(app: &Snowkite, key: &str, title: &str, back: &str, more: Option<El>, leave: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let theme = &app.look.theme;
    let back = icon_button(key, back, icons::back()).small().on_press(leave).build(theme);
    let title = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(theme.colors.text).truncate().grow(1.0).min_w(0.0).role("heading");
    view_bar([back, title].into_iter().chain(more), theme)
}

const BACK: &str = "simulator-settings-back";
const PERMISSIONS_BACK: &str = "simulator-permissions-back";

fn body(rows: Vec<El>) -> El {
    let rows = col().w_full().px(6.0).pb(16.0).children(rows);
    col().key("simulator-settings").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(rows)
}

/// A group of settings under its name.
fn group(app: &Snowkite, name: &str, rows: Vec<El>) -> El {
    let title = text(name.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(app.look.theme.colors.text_muted).role("heading");
    col().w_full().role("group").label(name.to_owned()).child(row().w_full().px(10.0).pt(14.0).pb(4.0).child(title)).children(rows)
}

/// The settings of the device `id`, applied at once, in the place of its picture: its display, what it is made to
/// believe, the app's permissions, its contents.
pub fn panel(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    let (on, off) = (id.to_owned(), id.to_owned());
    let place = col().key(format!("simulator-settings-of-{id}")).w_full().h_full().on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
        app.simulator_settings.panels.insert(on.clone(), Open { window: tx.window_key().map(str::to_owned), ..Open::default() });
        tx.focus_when_shown(BACK, tx.by_keys());
        tx.wake_at(tx.clock());
    });
    let place = place.on_unmount(move |app: &mut Snowkite, tx: &mut Tx| {
        // the size that did not rest yet is not lost
        rows::send_size(app, &off, tx);
        app.simulator_settings.panels.remove(&off);
    });
    let (Some(device), Some(open)) = (app.state.simulators.all().get(id), app.simulator_settings.panels.get(id)) else { return place };
    place.children(inside(app, id, device, open))
}

fn inside(app: &Snowkite, id: &str, device: &SimulatorState, open: &Open) -> [El; 2] {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let c = &theme.colors;
    let of = id.to_owned();
    let head = || head(app, BACK, &(words.title)(&device.name), words.back, None, move |app, tx| view::show_settings(app, &of, false, tx));
    let Some(settings) = app.state.simulators.settings.of(id) else {
        return [head(), col().w_full().padding(6.0).child(skeleton_rows("simulator-settings-reading", words.reading, 5, None, theme))];
    };
    let (name, bundle) = target(app, id);
    let permissions = settings.permissions.as_ref().filter(|_| bundle.is_some() && settings.bundle_id.as_deref() == bundle);
    if let (true, Some(bundle), Some(answers)) = (open.permissions, bundle, permissions) {
        return permissions_of(app, id, device, name, bundle, answers);
    }
    let none = || words.unavailable.to_owned();
    let of = id.to_owned();
    let looks = [Appearance::Light, Appearance::Dark];
    let look = segmented("simulator-appearance", words.appearance, vec![Choice::new("light", words.light), Choice::new("dark", words.dark)], {
        looks.iter().position(|look| Some(look) == settings.appearance.as_ref())
    });
    let look = look.disabled(settings.appearance.is_none()).on_choose(move |app: &mut Snowkite, at, tx: &mut Tx| {
        act(app, &of, SimulatorSettingsAction::Appearance { value: looks[at].clone() }, tx);
    });
    let of = id.to_owned();
    let contrast = switch("simulator-contrast", words.contrast, settings.contrast.unwrap_or(false)).disabled(settings.contrast.is_none());
    let contrast = contrast.on_change(move |app: &mut Snowkite, on, tx: &mut Tx| {
        act(app, &of, SimulatorSettingsAction::Contrast { on }, tx);
    });
    let display = vec![
        rows::setting(c, Some(icons::appearance()), words.appearance, settings.appearance.is_none().then(none), Some(look.build(theme)), None),
        rows::text_size(app, id, settings, open),
        rows::setting(c, Some(icons::contrast()), words.contrast, settings.contrast.is_none().then(none), Some(contrast.build(theme)), None),
    ];
    let ios = device.platform.is_none();
    let mut simulate = vec![rows::place(app, id, settings.place.as_deref(), ios, open)];
    if ios {
        let of = id.to_owned();
        let compose = Button::new("simulator-compose", words.compose).small().disabled(bundle.is_none());
        let compose = compose.on_press(move |app: &mut Snowkite, tx: &mut Tx| notification::write(app, &of, tx)).build(theme);
        let hint = if bundle.is_some() { (words.sent_to)(name) } else { words.no_app.to_owned() };
        simulate.push(rows::setting(c, Some(icons::bell(false)), words.notification, Some(hint), Some(compose), None));
    }
    simulate.push(rows::link(app, id, open));
    simulate.push(rows::media(app, id, ios));

    let none_asked = permissions.is_some_and(BTreeMap::is_empty);
    let count = |answer: PermissionAnswer| permissions.map_or(0, |all| all.values().filter(|each| **each == answer).count()) as f64;
    let hint = match (bundle, permissions) {
        (None, _) => words.no_app.to_owned(),
        (_, None) => none(),
        _ if none_asked => words.asks_none.to_owned(),
        _ => (words.permissions_summary)(count(PermissionAnswer::Granted), count(PermissionAnswer::Denied)),
    };
    let of = id.to_owned();
    let set = Button::new("simulator-permissions", words.set).small().disabled(permissions.is_none() || none_asked).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if let Some(open) = app.simulator_settings.panels.get_mut(&of) {
            open.permissions = true;
            tx.focus_when_shown(PERMISSIONS_BACK, tx.by_keys());
        }
    });
    let data =
        vec![rows::setting(c, Some(icons::permission()), &(words.permissions)(name), Some(hint), Some(set.build(theme)), None), rows::erase(app, id, device.owned, open.erasing)];
    [head(), body(vec![group(app, words.display, display), group(app, words.simulate, simulate), group(app, words.data, data)])]
}

const ANSWERS: [PermissionAnswer; 3] = [PermissionAnswer::Ask, PermissionAnswer::Granted, PermissionAnswer::Denied];

fn permissions_of(app: &Snowkite, id: &str, device: &SimulatorState, name: &str, bundle: &str, answers: &BTreeMap<String, PermissionAnswer>) -> [El; 2] {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let c = &theme.colors;
    let (of, app_id) = (id.to_owned(), bundle.to_owned());
    let again = Button::new("simulator-permissions-ask", words.ask_all).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        act(app, &of, SimulatorSettingsAction::AskAgain { bundle_id: app_id.clone() }, tx);
    });
    let of = id.to_owned();
    let head = head(app, PERMISSIONS_BACK, &(words.permissions)(name), words.back_to_settings, Some(again.build(theme)), move |app, tx| {
        if let Some(open) = app.simulator_settings.panels.get_mut(&of) {
            open.permissions = false;
            tx.focus_when_shown("simulator-permissions", tx.by_keys());
        }
    });
    let note = if device.platform.is_some() { words.permissions_note_android } else { words.permissions_note };
    let mut all = vec![row().w_full().px(10.0).pt(10.0).pb(14.0).child(text(note).font(sizes::SMALL).color(c.text_muted).wrap())];
    for permission in PERMISSIONS.into_iter().chain(ANDROID_PERMISSIONS) {
        let Some(answer) = answers.get(permission) else { continue };
        let name = words.names.get(permission).unwrap_or(permission);
        let choices = ANSWERS.iter().map(|answer| Choice::new(answer.as_str(), words.answers.get(answer.as_str()).unwrap_or_default())).collect();
        let (of, bundle_id) = (id.to_owned(), bundle.to_owned());
        let choice = segmented(&format!("simulator-permission-{permission}"), name, choices, ANSWERS.iter().position(|each| each == answer));
        let choice = choice.on_choose(move |app: &mut Snowkite, at, tx: &mut Tx| {
            let action = SimulatorSettingsAction::Permission { bundle_id: bundle_id.clone(), permission: Permission::from(permission), answer: ANSWERS[at].clone() };
            act(app, &of, action, tx);
        });
        all.push(rows::setting(c, None, name, None, Some(choice.build(theme)), None));
    }
    [head, body(all)]
}

/// The notification being written, under the picture; none while none is.
pub fn notification(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> Option<El> {
    notification::form(app, id)
}
