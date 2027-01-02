//! The panel of the simulator (`src/command/SimulatorView.tsx`, `SimulatorDevices.tsx`): the devices to pick from
//! (`picker`), the screens of those running (`screen`), what stands in their place (`notes`), their buttons (`bar`).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use rune::{Cursor, Cx, El, Ime, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::net::files::Answer;
use snowkite_core::protocol::{AppPhase, BesideState, ClientMessage, DeviceFamily, SimulatorAction, SimulatorPhase};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::rules::simulator::{SIMULATOR_LANE, session_of_simulator, simulators_of};
use snowkite_core::state::Change;
use snowkite_core::state::layout::out::{OutTarget, parse_out};
use snowkite_core::state::simulator::pick::{Phone, chosen_app, missing_for};
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

pub(super) use self::notes::{check, note};
use self::screen::{Seat, Spot};
use crate::kit::{dot, icon_button};
use crate::screens::composer::r#box as message_box;
use crate::screens::shared::marks::can;
use crate::screens::simulator::{app as app_bar, eyes, settings};
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite, icons};

mod bar;
#[cfg(test)]
mod eyes_tests;
mod notes;
mod picker;
mod screen;
#[cfg(test)]
mod tests;
#[cfg(all(test, target_os = "macos"))]
mod video_tests;

/// What the panel of each session keeps, by the session's id, and the picture of each device, by its own.
#[derive(Default)]
pub struct Simulator {
    /// the panels on screen; one that leaves it forgets
    panels: BTreeMap<String, Open>,
    views: BTreeMap<Spot, screen::View>,
    /// the pictures being taken, by device, and the message box each goes to: leaving the panel does not stop one
    shots: BTreeMap<String, (String, Answer<Vec<u8>>)>,
    /// the sessions whose devices are touched one by one, until the window closes
    apart: BTreeSet<String>,
    /// as on a system that plays no video
    #[cfg(test)]
    pictures_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picking {
    Instead,
    Beside,
}

/// What a panel on screen has open.
#[derive(Default)]
struct Open {
    /// the device its bars are about: the one touched, typed in or named last; the session's own otherwise
    chosen: Option<String>,
    picking: Option<Picking>,
    query: TextEdit,
    platform: Option<Phone>,
    settings: bool,
    /// a device was asked for beside the others: the next to come is the one the bars are about
    joining: bool,
    known: Vec<String>,
    last: Option<(String, SimulatorPhase)>,
    /// what is on screen that shows the devices, and whether this connection was asked for them
    asking: Option<&'static str>,
    asked: bool,
}

/// The devices of the session running, its own first.
fn devices_of(app: &Snowkite, session: &str) -> Vec<String> {
    let ids: Vec<&str> = app.state.simulators.all().keys().map(String::as_str).collect();
    simulators_of(&ids, session).into_iter().map(str::to_owned).collect()
}

/// How many devices run in the session of `id`.
fn count(app: &Snowkite, id: &str) -> usize {
    devices_of(app, session_of_simulator(id)).len()
}

/// The name of a session as it is read; empty for one that is gone.
fn name_of<'a>(app: &'a Snowkite, session: &str) -> &'a str {
    let session = app.state.sessions().iter().find(|each| each.id == session);
    session.map_or("", |session| display_name(&session.name, session.title.as_deref()))
}

/// The device the bars of a session's panel are about.
fn current(app: &Snowkite, session: &str) -> String {
    let chosen = app.simulator.panels.get(session).and_then(|open| open.chosen.clone());
    chosen.filter(|chosen| app.state.simulators.all().contains_key(chosen)).unwrap_or_else(|| session.to_owned())
}

fn chooses(app: &mut Snowkite, id: &str) {
    if let Some(open) = app.simulator.panels.get_mut(session_of_simulator(id)) {
        open.chosen = Some(id.to_owned());
    }
}

/// A gesture on one of the session's devices is made on all of them.
fn together(app: &Snowkite, session: &str) -> bool {
    count(app, session) > 1 && !app.simulator.apart.contains(session)
}

fn act(app: &mut Snowkite, id: &str, action: SimulatorAction, all: bool, tx: &mut Tx) {
    let message = ClientMessage::Simulator { session_id: id.to_owned(), action, all };
    app.act(tx, |desk| desk.send(&message));
}

/// Presses a button every device has: on `id`, or on all those of its session when its gestures go to all.
pub fn press(app: &mut Snowkite, id: &str, action: SimulatorAction, tx: &mut Tx) {
    let all = together(app, session_of_simulator(id));
    act(app, id, action, all, tx);
}

/// Opens the settings of the device `id` in the place of the screens, or shows these again, the keyboard back on the
/// button of the settings.
pub fn show_settings(app: &mut Snowkite, id: &str, shown: bool, tx: &mut Tx) {
    if let Some(open) = app.simulator.panels.get_mut(session_of_simulator(id)) {
        open.settings = shown;
        if !shown {
            tx.focus_when_shown(bar::settings_key(id), false);
        }
    }
    // the apps installed give their place, to the settings as to the screens
    app_bar::show_installed(app, session_of_simulator(id), None, tx);
}

pub fn focus_screen(id: &str, tx: &mut Tx) {
    tx.focus_when_shown(Spot::new(Seat::Panel, id).key(), false);
}

/// How often a picture being taken is looked for.
const LOOK: Duration = Duration::from_millis(30);

/// Takes a picture of the device `id`, for the message box of `draft`.
fn shoot(app: &mut Snowkite, id: &str, draft: &str, tx: &mut Tx) {
    let Some(link) = app.link.as_ref().filter(|_| app.state.store.connection() == Connection::Live) else {
        app.warn(t().common.notices.not_connected, tx);
        return;
    };
    let answer = link.fetch(format!("/simulator/{id}/shot"));
    app.simulator.shots.insert(id.to_owned(), (draft.to_owned(), answer));
    tx.wake_after(LOOK);
}

/// Hands over the pictures that came; true when one did, or could not be taken.
fn take_shots(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let words = &t().session.simulator;
    let mut done = vec![];
    app.simulator.shots.retain(|_, (draft, answer)| {
        let png = match answer.try_recv() {
            Ok(None) => return true,
            Ok(Some(Ok(png))) => Some(png),
            _ => None,
        };
        done.push((std::mem::take(draft), png));
        false
    });
    let changed = !done.is_empty();
    for (draft, png) in done {
        match png {
            Some(png) => message_box::attach(app, &draft, (format!("{}.png", words.capture_name), png), tx),
            None => app.warn(words.capture_failed, tx),
        }
    }
    if !app.simulator.shots.is_empty() {
        tx.wake_after(LOOK);
    }
    changed
}

fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let live = app.state.store.connection() == Connection::Live;
    for session in app.simulator.panels.keys().cloned().collect::<Vec<_>>() {
        let ids = devices_of(app, &session);
        let Some(open) = app.simulator.panels.get_mut(&session) else { continue };
        let newer = ids.iter().find(|id| !open.known.contains(id)).cloned();
        open.known = ids;
        if newer.is_some() && std::mem::take(&mut open.joining) {
            open.chosen = newer;
        }
        let asks = open.asking.is_some() && live && !open.asked;
        open.asked = live && (open.asked || asks);
        let now = app.state.simulators.all().get(&current(app, &session)).map(|simulator| (simulator.udid.clone(), simulator.phase.clone()));
        let phase = now.as_ref().map(|(_, phase)| phase.clone());
        let Some(open) = app.simulator.panels.get_mut(&session) else { continue };
        if open.last != now {
            open.last = now;
            if phase != Some(SimulatorPhase::Failed) && open.picking == Some(Picking::Instead) {
                open.picking = None;
            }
        }
        open.settings &= phase == Some(SimulatorPhase::Live);
        if asks {
            act(app, &session, SimulatorAction::Devices, false, tx);
        }
        let id = current(app, &session);
        app_bar::follow(app, &session, &id, tx);
    }
    screen::follow(app, tx);
}

impl Place for Simulator {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if matches!(change, Change::Simulator(_) | Change::Store(_)) {
            follow(app, tx);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        take_shots(app, tx) | screen::poll(app, tx)
    }

    /// What a dead key or an input method composed (`App::on_ime`).
    fn ime(app: &mut Snowkite, ime: &Ime, tx: &mut Tx) -> bool {
        screen::typed(app, if let Ime::Commit(words) = ime { words } else { "" }, tx)
    }

    /// The clipboard, pasted while the screen has the keyboard (the window's root hears it).
    fn paste(app: &mut Snowkite, words: &str, tx: &mut Tx) -> bool {
        screen::typed(app, words, tx)
    }
}

/// The key of a session's panel.
fn key_of(session: &str) -> String {
    format!("simulator-{session}")
}

impl Panel for Simulator {
    /// In the window of its session, whose message box takes the pictures.
    fn of(app: &Snowkite, session: &str, cx: &mut Cx<Snowkite>) -> El {
        panel(app, session, Some(session), cx)
    }
}

/// The panel of a session's simulators. `draft`: the message box the pictures taken go to, and what the session is asked
/// about its app, which is not the session's in the room of a pipeline; none where nothing can be written: no picture is
/// taken and nothing is asked.
pub fn panel(app: &Snowkite, session: &str, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    let (on, off) = (session.to_owned(), session.to_owned());
    col()
        .key(key_of(session))
        .w_full()
        .h_full()
        .grow(1.0)
        .min_h(0.0)
        .role("region")
        .label(t().session.simulator.label)
        .on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
            let known = devices_of(app, &on);
            app.simulator.panels.insert(on.clone(), Open { known, ..Open::default() });
            follow(app, tx);
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| {
            app.simulator.panels.remove(&off);
            app_bar::leave(app, &off);
            eyes::leave(app, &off);
        })
        .children(inside(app, session, draft, cx))
}

fn inside(app: &Snowkite, session: &str, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> Vec<El> {
    // until it is mounted, nothing can be open: drawn by the next frame
    let Some(open) = app.simulator.panels.get(session) else { return vec![] };
    let simulators = &app.state.simulators;
    let id = current(app, session);
    let simulator = simulators.all().get(&id);
    let drives = can(&app.state.store, "simulator", None);
    let kind = chosen_app(simulators.apps.of(session)).map(|(kind, _)| kind);
    let lacking = missing_for(kind, simulators.support(), simulators.android.support()).filter(|_| simulator.is_none() && drives);
    if let Some(lacking) = lacking {
        return vec![notes::missing(app, &id, lacking, cx)];
    }
    if let Some(picking) = open.picking {
        return vec![picker::view(app, session, picking == Picking::Beside, cx)];
    }
    let bar = app_bar::bar(app, session, &id, cx);
    let Some(simulator) = simulator else {
        let untrusted = app.state.sessions().iter().any(|each| each.id == session && each.untrusted);
        return bar.into_iter().chain([notes::no_device(app, session, untrusted, cx)]).collect();
    };
    let live = simulator.phase == SimulatorPhase::Live;
    let to = draft.map(|id| eyes::Draft { id, attach: message_box::attach, fill: message_box::fill });
    let mut all = vec![];
    if count(app, session) > 1 {
        all.push(bar::several(app, session));
    }
    let settings = open.settings && live;
    all.push(bar::device(app, &id, simulator, settings, draft, cx));
    if let Some(installed) = app_bar::installed(app, session, &id).filter(|_| live) {
        all.push(installed);
    } else if settings {
        all.push(col().key("simulator-set").w_full().grow(1.0).min_h(0.0).child(settings::panel(app, &id, cx)));
    } else {
        all.extend(bar);
        all.push(side_by_side(app, session, &id, cx));
        if drives {
            all.extend(eyes::film(app, &id, to, cx));
        }
        if live {
            all.extend(settings::notification(app, &id, cx));
            all.extend(eyes::list(app, &id, to, cx));
        }
        all.extend(app_bar::trouble(app, session, draft, cx));
        all.extend(app_bar::log(app, session, draft, cx));
    }
    all
}

/// The devices in a row, each with its name: the one touched, typed in or named last is the one the bars are about. One
/// alone goes without its name, in the same row: nothing is drawn anew when another comes.
fn side_by_side(app: &Snowkite, session: &str, current: &str, cx: &mut Cx<Snowkite>) -> El {
    let ids = devices_of(app, session);
    let alone = ids.len() < 2;
    let mut devices = vec![];
    for id in &ids {
        devices.push(beside(app, session, id, id == current, alone, cx));
    }
    let ground = app.look.theme.colors.canvas;
    let row = row().key("simulator-row").w_full().grow(1.0).min_h(0.0).fill(ground).role("list").children(devices);
    if alone { row } else { row.px(4.0).gap(4.0).scroll_x() }
}

fn beside(app: &Snowkite, session: &str, id: &str, current: bool, alone: bool, cx: &mut Cx<Snowkite>) -> El {
    let Some(simulator) = app.state.simulators.all().get(id) else { return el() };
    let drives = can(&app.state.store, "simulator", None);
    let screen = match notes::elsewhere(app, id) {
        Some(at) => notes::away(app, id, at),
        None => screen::stage(app, &Spot::new(Seat::Panel, id), alone, cx),
    };
    // its film is over the screen, not in it: the keys pressed there are not for the device
    let key = format!("simulator-place-{id}");
    let filming = cx.layout_size(&key).and_then(|[width, _]| eyes::filming(app, id, width, cx));
    let screen = col().key(key).w_full().grow(1.0).min_h(0.0).child(screen).children(filming).children(eyes::player(app, id, cx));
    let takes = drives && simulator.phase == SimulatorPhase::Live && notes::elsewhere(app, id).is_none();
    let screen = if takes { app_bar::drop_target(app, id, screen) } else { screen };
    let share = if simulator.family == DeviceFamily::Ipad { 1.5 } else { 1.0 };
    let of = id.to_owned();
    let place = col().key(format!("simulator-beside-{id}")).grow(share).flex_basis(0.0).min_w(if alone { 0.0 } else { 144.0 }).h_full().role("listitem");
    let place = place.on_focus_within_change(move |app: &mut Snowkite, within, _: &mut Tx| {
        if within {
            chooses(app, &of);
        }
    });
    place.child(screen).children((!alone).then(|| name_tag(app, session, id, current, drives)))
}

/// Under a device among several: its name, how the app is on it, and taking it away.
fn name_tag(app: &Snowkite, session: &str, id: &str, current: bool, drives: bool) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.several);
    let c = &theme.colors;
    let Some(simulator) = app.state.simulators.all().get(id) else { return el() };
    let own = id == session;
    let here = app.state.simulators.apps.of(session).filter(|here| chosen_app(Some(here)).is_some());
    let there = here.and_then(|here| match (own, &here.phase) {
        (true, phase @ (AppPhase::Running | AppPhase::Crashed | AppPhase::Stopped)) => Some(phase.as_str()),
        (true, _) => None,
        _ => here.beside.get(&simulator.udid).map(BesideState::as_str),
    });
    let state = here.map(|_| there.and_then(|there| words.app.get(there)).unwrap_or(words.none));
    let wrong = matches!(there, Some("failed" | "crashed"));
    let ink = if current { c.text } else { c.text_muted };
    let dot = dot(if current { c.text } else { c.tint_4 });
    let name = text(simulator.name.clone()).font(sizes::LABEL).color(ink).truncate();
    let said = state.map(|state| text(state).font(sizes::CAPTION).color(if wrong { c.error } else { c.text_muted }).truncate());
    let whole = [simulator.name.as_str(), simulator.version.as_str(), state.unwrap_or_default()].into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join(" · ");
    let body = row().key(format!("simulator-name-{id}")).min_w(0.0).shrink().px(8.0).py(2.0).gap(6.0).items_center().radius(sizes::RADIUS_MD);
    let body =
        body.hover_fill(c.tint_1).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).help(whole.clone()).child(dot).child(col().min_w(0.0).shrink().child(name).children(said));
    let of = id.to_owned();
    let tag = headless::Button::new(body).label(whole).on_press(move |app: &mut Snowkite, _: &mut Tx| chooses(app, &of)).pressed(current).build();
    let remove = (drives && !own).then(|| {
        let (of, session) = (id.to_owned(), session.to_owned());
        icon_button(format!("simulator-remove-{id}"), (words.remove)(&simulator.name), icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            act(app, &of, SimulatorAction::Stop, false, tx);
            // what had the keyboard goes: it is given to the device that stays
            tx.focus_when_shown(if count(app, &session) > 2 { format!("simulator-name-{session}") } else { bar::settings_key(&session) }, false);
        })
    });
    row().w_full().min_h(40.0).shrink_by(0.0).px(4.0).pb(6.0).gap(2.0).items_center().justify_center().child(tag).children(remove.map(|remove| remove.build(theme)))
}

/// The screen of the device `id` alone, as the floating window and the one taken out show it: its picture, touched and
/// typed in, or why there is none.
pub fn stage(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let out = matches!(cx.window_key().and_then(parse_out), Some(OutTarget::Browser { lane, .. }) if u64::from(lane) == SIMULATOR_LANE);
    screen::stage(app, &Spot::new(if out { Seat::Out } else { Seat::Pip }, id), true, cx)
}
