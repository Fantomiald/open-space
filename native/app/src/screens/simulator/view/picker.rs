//! The devices to pick from: `DevicePicker` and `useDevices` of `src/command/SimulatorView.tsx`.

use rune::{Cursor, Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{AndroidSupport, DeviceFamily, SimulatorAction, SimulatorDevice, SimulatorSupport};
use snowkite_core::rules::simulator::MAX_SIMULATORS;
use snowkite_core::state::simulator::pick::{DeviceGroup, Phone, device_groups};
use snowkite_core::words::t;

use super::{Picking, act, current, devices_of, follow, name_of, notes};
use crate::kit::frames::{empty, view_bar};
use crate::kit::shown::skeleton_rows;
use crate::kit::{Button, Choice, Field, icon_button, segmented};
use crate::screens::decoration::ground::empty_in_halo;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The devices are asked for each time `shown` is about to be, and again once the server is back.
pub(super) fn asks(shown: El, session: &str, key: &'static str) -> El {
    let (on, off) = (session.to_owned(), session.to_owned());
    shown
        .on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(open) = app.simulator.panels.get_mut(&on) {
                (open.asking, open.asked) = (Some(key), false);
            }
            follow(app, tx);
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| {
            // what took its place asks for itself
            if let Some(open) = app.simulator.panels.get_mut(&off).filter(|open| open.asking == Some(key)) {
                open.asking = None;
            }
        })
}

const SEARCH: &str = "simulator-search";

fn show(app: &mut Snowkite, session: &str, picking: Picking, tx: &mut Tx) {
    if let Some(open) = app.simulator.panels.get_mut(session) {
        open.picking = Some(picking);
        open.query.clear();
        open.platform = None;
        tx.focus_when_shown(SEARCH, false);
    }
}

/// The devices to put in the place of the current one.
pub(super) fn open(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    show(app, session, Picking::Instead, tx);
}

/// The devices to put beside those running.
pub(super) fn add(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    show(app, session, Picking::Beside, tx);
}

pub(super) fn open_button(app: &Snowkite, session: &str, name: &str) -> El {
    let session = session.to_owned();
    Button::new("simulator-choose", name).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &session, tx)).build(&app.look.theme)
}

/// Starts this device, or an empty copy of it, in the place of the current one or beside it.
pub(super) fn pick(app: &mut Snowkite, session: &str, device: &SimulatorDevice, copy: bool, tx: &mut Tx) {
    let here = devices_of(app, session).into_iter().find(|id| app.state.simulators.all().get(id).is_some_and(|running| running.udid == device.udid));
    let id = current(app, session);
    let Some(open) = app.simulator.panels.get_mut(session) else { return };
    let beside = open.picking.take() == Some(Picking::Beside);
    if let Some(here) = here.filter(|_| !beside && !copy) {
        open.chosen = Some(here);
        return;
    }
    open.joining = beside;
    let udid = device.udid.clone();
    act(app, &id, if copy { SimulatorAction::Copy { udid, beside } } else { SimulatorAction::Start { udid, beside } }, false, tx);
}

pub(super) fn view(app: &Snowkite, session: &str, beside: bool, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let Some(open) = app.simulator.panels.get(session) else { return el() };
    let (left, typed) = (session.to_owned(), session.to_owned());
    let back = icon_button("simulator-back", words.back, icons::back()).on_press(move |app: &mut Snowkite, _: &mut Tx| {
        if let Some(open) = app.simulator.panels.get_mut(&left) {
            open.picking = None;
        }
    });
    let search = Field::new(SEARCH, words.search, &open.query)
        .placeholder(words.search)
        .icon(icons::search())
        .on_edit(move |app: &mut Snowkite| &mut app.simulator.panels.entry(typed.clone()).or_default().query);
    let mut all = col().key("simulator-picker").w_full().grow(1.0).min_h(0.0);
    all = all.child(view_bar([back.build(theme), row().grow(1.0).min_w(0.0).child(search.build(theme))], theme));
    let ios = app.state.simulators.support() == SimulatorSupport::Ready;
    let android = app.state.simulators.android.support() == AndroidSupport::Ready;
    if ios && android {
        let kinds = [None, Some(Phone::Ios), Some(Phone::Android)];
        let names = [("all", words.platforms.all), ("ios", words.platforms.ios), ("android", words.platforms.android)];
        let of = session.to_owned();
        let chosen = kinds.iter().position(|kind| *kind == open.platform);
        let switch = segmented("simulator-platform", words.platforms.label, names.map(|(key, name)| Choice::new(key, name)).into(), chosen);
        let switch = switch.on_choose(move |app: &mut Snowkite, at, _: &mut Tx| {
            if let Some(open) = app.simulator.panels.get_mut(&of) {
                open.platform = kinds[at];
            }
        });
        all = all.child(row().w_full().px(12.0).pt(10.0).child(switch.build(theme)));
    }
    if beside {
        let memory = text((words.several.memory)(MAX_SIMULATORS as f64)).font(sizes::SMALL).color(c.text_muted).wrap();
        all = all.child(row().w_full().px(16.0).pt(10.0).pb(14.0).child(memory));
    }
    let again = || notes::check(app, session, SimulatorAction::Devices);
    let query = open.query.text.trim();
    let body = match app.state.simulators.devices() {
        None => col().w_full().grow(1.0).min_h(0.0).padding(6.0).child(skeleton_rows("simulator-looking", words.looking, 5, None, theme)),
        Some([]) => {
            let both = format!("{} {}", words.no_devices_text, words.no_emulators_text);
            let said = if ios && android {
                both.as_str()
            } else if ios {
                words.no_devices_text
            } else {
                words.no_emulators_text
            };
            notes::note("simulator-no-devices", empty_in_halo(app, "simulator-no-devices", icons::phone(), words.no_devices, Some(said), false, cx), None, vec![again()])
        }
        Some(devices) => {
            let groups = device_groups(devices, query, open.platform);
            if groups.is_empty() {
                let nothing = (words.no_match_text)(&open.query.text);
                let said = if !query.is_empty() {
                    nothing.as_str()
                } else if open.platform == Some(Phone::Android) {
                    words.no_emulators_text
                } else {
                    words.no_devices_text
                };
                notes::note("simulator-no-match", empty(icons::search(), words.no_match, Some(said), theme), None, if query.is_empty() { vec![again()] } else { vec![] })
            } else {
                let list = col().w_full().px(6.0).pt(6.0).pb(16.0).children(groups.iter().map(|group| section(app, session, beside, group)));
                col().key("simulator-devices").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(list)
            }
        }
    };
    asks(all.child(body), session, "simulator-picker")
}

fn section(app: &Snowkite, session: &str, beside: bool, group: &DeviceGroup) -> El {
    let c = &app.look.theme.colors;
    let title = group.version.unwrap_or(t().session.simulator.on).to_owned();
    let head = text(title.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted).role("heading");
    let head = row().w_full().px(10.0).pt(12.0).pb(4.0).child(head);
    let rows = group.devices.iter().map(|device| device_row(app, session, beside, device, group.version.is_none()));
    col().key(format!("simulator-group-{title}")).w_full().role("group").label(title).child(head).children(rows)
}

fn device_row(app: &Snowkite, session: &str, beside: bool, device: &SimulatorDevice, on: bool) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let holder = device.session_id.as_deref();
    let taken = holder.is_some_and(|holder| beside || holder != session);
    let state = match holder {
        _ if device.broken.is_some() => words.broken.to_owned(),
        Some(holder) if holder == session => words.here.to_owned(),
        Some(holder) => (words.taken_by)(Some(name_of(app, holder)).filter(|name| !name.is_empty()).unwrap_or("…")),
        None if device.booted => words.outside.to_owned(),
        None if device.last => words.last.to_owned(),
        None => String::new(),
    };
    let off = taken || device.broken.is_some();
    let key = format!("simulator-device-{}", device.udid);
    let faint = if off { 0.5 } else { 1.0 };
    let icon = icons::sized(if device.family == DeviceFamily::Ipad { icons::tablet() } else { icons::phone() }, sizes::ICON_MD).color(c.text_muted).opacity(faint);
    let version = on.then(|| text(device.version.clone()).font(sizes::CAPTION).color(c.text_muted).nowrap());
    let name = text(device.name.clone()).key("words").font(sizes::SMALL).color(c.text).truncate().shrink();
    let name = row().grow(1.0).min_w(0.0).gap(6.0).items_center().opacity(faint).child(name).children(version);
    let dot = (device.booted || holder.is_some()).then(|| el().size(6.0, 6.0).shrink_by(0.0).radius(3.0).fill(c.text_muted));
    let said = text(state.clone()).font(sizes::CAPTION).color(c.text_muted).truncate().shrink();
    let said = row().max_w_frac(0.5).gap(6.0).items_center().children(dot).child(said).help_when_truncated(state.clone());
    let mut body = row().key(key.clone()).grow(1.0).min_w(0.0).min_h(36.0).px(10.0).gap(10.0).items_center().radius(sizes::RADIUS_SM);
    body = body.focus_ring(2.0, -2.0, c.focus).child(icon).child(name).child(said).help_when_descendant_truncated("words", device.name.clone(), None);
    if !off {
        body = body.hover_fill(c.tint_1).cursor(Cursor::Pointer);
    }
    let (of, picked) = (session.to_owned(), device.clone());
    let mut press = headless::Button::new(body).label(format!("{}, {}", device.name, device.version)).disabled(off);
    let about = match &device.broken {
        Some(broken) => format!("{state}. {} {broken}", words.broken_hint),
        None => state,
    };
    if !about.is_empty() {
        press = press.description(about);
    }
    let press = press.on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &of, &picked, false, tx)).build();
    // a device of another session is left to it: an empty copy of it starts here
    let copies = (taken && device.platform.is_none()).then(|| {
        let (of, copied) = (session.to_owned(), device.clone());
        let copy = Button::new(format!("{key}-copy"), words.copy).small().icon(icons::copy()).help(format!("{}: {}", words.copy, device.name));
        copy.on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &of, &copied, true, tx)).build(theme)
    });
    let lacking = device.broken.as_ref().map(|broken| {
        let hint = text(words.broken_hint).font(sizes::CAPTION).color(c.text_muted).wrap();
        let image = text(broken.clone()).font(sizes::CAPTION.mono()).color(c.text).wrap().selectable(true);
        col().w_full().pl(36.0).pr(10.0).pb(8.0).child(hint).child(image)
    });
    col().key(format!("{key}-row")).w_full().child(row().w_full().gap(4.0).items_center().child(press).children(copies)).children(lacking)
}
