//! What stands in the place of a device's screen: nothing yet, what is missing, its start, its failure, where else it
//! shows. `Note`, `Missing`, `NoSimulator`, `Starting`, `Failed` and `Elsewhere` of `src/command/SimulatorView.tsx`.

use atrium_core::protocol::{ClientMessage, SimulatorAction, SimulatorAppAction, SimulatorDevice, SimulatorFailure, SimulatorState, SimulatorStep, SimulatorSupport};
use atrium_core::rules::simulator::{SIMULATOR_LANE, place_of_simulator, session_of_simulator};
use atrium_core::state::desk::PanelView;
use atrium_core::state::layout::out::OutTarget;
use atrium_core::state::simulator::pick::{Lacking, chosen_app, proposed_device};
use atrium_core::words::t;
use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};

use super::screen::Spot;
use super::{act, count, picker};
use crate::kit::frames::empty;
use crate::kit::{Button, Tone, digits};
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::shared::marks::can;
use crate::screens::simulator::android;
use crate::theme::sizes;
use crate::{Atrium, desktop, icons};

const XCODE: &str = "https://apps.apple.com/app/xcode/id497799835";

/// Words in the middle of the place, `under` them what details them, then the buttons.
pub(super) fn note(key: &str, words: El, under: Option<El>, buttons: Vec<El>) -> El {
    let buttons = (!buttons.is_empty()).then(|| row().flex_wrap().justify_center().gap(8.0).pt(6.0).children(buttons));
    let body = col().w_full().items_center().padding(16.0).gap(6.0).child(words).children(under).children(buttons);
    // in the middle while it fits, from its top once it does not
    let body = col().w_full().min_h_frac(1.0).justify_center().child(body);
    col().key(key.to_owned()).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body)
}

fn button(key: &str, name: &str) -> Button {
    Button::new(key, name)
}

pub(super) fn check(app: &Atrium, id: &str, action: SimulatorAction) -> El {
    let id = id.to_owned();
    button("simulator-check", t().session.simulator.check)
        .icon(icons::refresh())
        .on_press(move |app: &mut Atrium, tx: &mut Tx| act(app, &id, action.clone(), false, tx))
        .build(&app.look.theme)
}

/// What to install before a device shows here; none where Android's part draws nothing and Apple's is ready.
pub(super) fn missing(app: &Atrium, session: &str, lacking: Lacking, cx: &mut Cx<Atrium>) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let support = match lacking {
        Lacking::Android(_) => match android::missing(app, session, cx) {
            Some(missing) => return Some(missing),
            None => app.state.simulators.support(),
        },
        Lacking::Ios(support) => support,
    };
    let key = "simulator-missing";
    Some(match support {
        SimulatorSupport::Ready => return None,
        SimulatorSupport::NoXcode => {
            let store = button("simulator-store", words.app_store).tone(Tone::Primary).on_press(|_: &mut Atrium, tx: &mut Tx| {
                desktop::files::open_link(XCODE, tx);
            });
            let said = empty_in_halo(app, key, icons::download(), words.no_xcode_title, Some(words.no_xcode_text), false, cx);
            note(key, said, None, vec![store.build(theme), check(app, session, SimulatorAction::Check)])
        }
        support => {
            let (title, text) = if support == SimulatorSupport::Intel { (words.intel_title, words.intel_text) } else { (words.not_mac_title, words.not_mac_text) };
            let of = session_of_simulator(session).to_owned();
            let browser = button("simulator-browser", words.open_browser).icon(icons::globe());
            let browser = browser.on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.set_panel(&of, PanelView::Browser)));
            note(key, empty(icons::desk(), title, Some(text), theme), None, vec![browser.build(theme)])
        }
    })
}

/// No device yet: the one offered, or the app of the folder to launch on it.
pub(super) fn no_device(app: &Atrium, session: &str, untrusted: bool, cx: &mut Cx<Atrium>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let app_here = can(&app.state.store, "simulatorApp", None).then(|| chosen_app(app.state.simulators.apps.of(session))).flatten();
    let devices = app.state.simulators.devices().unwrap_or_default();
    let proposed = proposed_device(devices, app_here.map(|(kind, _)| kind));
    let choose = picker::open_button(app, session, words.choose);
    let key = "simulator-none";
    let shown = match (app_here, proposed) {
        (Some((_, name)), Some(device)) => {
            let of = session.to_owned();
            let launch = button("simulator-launch", words.app.launch).icon(icons::play()).tone(Tone::Primary).on_press(move |app: &mut Atrium, tx: &mut Tx| {
                let launch = ClientMessage::SimulatorApp { session_id: of.clone(), action: SimulatorAppAction::Launch };
                app.act(tx, |desk| desk.send(&launch));
            });
            let said = empty_in_halo(app, key, icons::phone(), &(words.app.ready)(name), Some(&(words.app.ready_text)(&device.name)), false, cx);
            note(key, said, None, vec![launch.build(theme), choose])
        }
        _ => {
            let text = if untrusted { words.app.untrusted } else { words.none_text };
            let said = empty_in_halo(app, key, icons::phone(), words.none_title, Some(text), false, cx);
            let start = proposed.map(|device| {
                let (of, device): (String, SimulatorDevice) = (session.to_owned(), device.clone());
                let start = button("simulator-start", &(words.start)(&device.name)).tone(Tone::Primary);
                start.on_press(move |app: &mut Atrium, tx: &mut Tx| picker::pick(app, &of, &device, false, tx)).build(theme)
            });
            note(key, said, None, start.into_iter().chain([choose]).collect())
        }
    };
    picker::asks(shown, session, key)
}

/// In the floating window or one of its own, once the device is gone.
pub(super) fn none_here(app: &Atrium, spot: &Spot, cx: &mut Cx<Atrium>) -> El {
    let words = &t().session.simulator;
    let key = format!("{}-none", spot.key());
    note(&key, empty_in_halo(app, &key, icons::phone(), words.none_title, Some(words.none_here), false, cx), None, vec![])
}

/// It starts: the step under way and since how long.
pub(super) fn starting(app: &Atrium, spot: &Spot, simulator: &SimulatorState, cx: &mut Cx<Atrium>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let key = format!("{}-starts", spot.key());
    if simulator.step == SimulatorStep::Erase {
        return note(&key, empty(icons::starting(), &(words.settings.erasing)(&simulator.name), Some(words.settings.erasing_text), theme), None, vec![]);
    }
    let elapsed = (cx.unix_ms() as f64 - simulator.since).max(0.0);
    // until the next second is told
    cx.wake_at_unix((simulator.since + ((elapsed / 1000.0).floor() + 1.0) * 1000.0) as i64);
    let android = simulator.platform.is_some();
    let booting = simulator.step == SimulatorStep::Boot;
    let step = |key: &str, name: &'static str, now: bool, done: bool| {
        let ink = if now { c.text } else { c.text_muted };
        let mark = if now {
            icons::sized(icons::starting(), sizes::ICON_SM).color(c.working)
        } else if done {
            icons::sized(icons::check(), sizes::ICON_SM).color(c.reply)
        } else {
            el().size(6.0, 6.0).radius(3.0).fill(c.tint_4)
        };
        let time = now.then(|| digits(text((words.seconds)((elapsed / 1000.0).floor())).font(sizes::SMALL)).color(c.text_muted));
        let said = text(name).font(sizes::SMALL).color(ink).grow(1.0).min_w(0.0);
        row().key(key.to_owned()).w_full().gap(10.0).items_center().role("listitem").label(name).child(el().size(16.0, 16.0).center().child(mark)).child(said).children(time)
    };
    let steps = col().w(240.0).pt(6.0).gap(8.0).role("list").child(step("boot", if android { words.android.boot } else { words.steps.boot }, booting, !booting)).child(step(
        "picture",
        words.steps.picture,
        !booting,
        false,
    ));
    let text = if android { words.android.starts_text } else { words.starts_text };
    let said = empty_in_halo(app, &key, icons::phone(), &(words.starts_title)(&simulator.name), Some(text), false, cx);
    let cancel = can(&app.state.store, "simulator", None).then(|| {
        let count = count(app, &spot.id);
        // the session's own device takes with it those put beside it
        let name = if count > 1 && place_of_simulator(&spot.id) == 0 { (words.several.off)(count as f64) } else { words.cancel.to_owned() };
        let id = spot.id.clone();
        button(&format!("{key}-cancel"), &name).on_press(move |app: &mut Atrium, tx: &mut Tx| act(app, &id, SimulatorAction::Stop, false, tx)).build(theme)
    });
    note(&key, said, Some(steps), cancel.into_iter().collect())
}

fn failure(app: &Atrium, simulator: &SimulatorState, reason: &SimulatorFailure) -> El {
    let words = &t().session.simulator;
    let title = match reason {
        SimulatorFailure::Timeout => words.failed_title.timeout,
        SimulatorFailure::Boot => words.failed_title.boot,
        SimulatorFailure::Off => words.failed_title.off,
        _ => words.failed_title.picture,
    };
    let word = reason.as_str();
    let text = if simulator.platform.is_some() {
        words.android.failed_text.get(word).or(Some(words.android.failed_text.picture))
    } else {
        words.failed_text.get(word).or(Some(words.failed_text.picture))
    };
    empty(icons::failed(), &title(&simulator.name), text, &app.look.theme)
}

/// It did not start, or stopped: why, and what can be done.
pub(super) fn failed(app: &Atrium, spot: &Spot, simulator: &SimulatorState) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let key = format!("{}-failed", spot.key());
    let problem = simulator.failure.clone().unwrap_or_default();
    let detail = (!problem.detail.is_empty()).then(|| {
        let detail = text(problem.detail).font(sizes::CODE).color(c.text_secondary).wrap().selectable(true);
        let detail =
            col().w_full().max_w(416.0).max_h(144.0).px(12.0).py(10.0).radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_2).scroll(ScrollSpec::default()).child(detail);
        detail.key(format!("{key}-detail"))
    });
    let mut buttons = vec![];
    if can(&app.state.store, "simulator", None) {
        let (id, udid) = (spot.id.clone(), simulator.udid.clone());
        let retry = button(&format!("{key}-retry"), words.retry).icon(icons::refresh()).tone(Tone::Primary);
        let again = move |app: &mut Atrium, tx: &mut Tx| act(app, &id, SimulatorAction::Start { udid: udid.clone(), beside: false }, false, tx);
        buttons.push(retry.on_press(again).build(theme));
        if spot.seat == super::screen::Seat::Panel {
            let id = spot.id.clone();
            let other = button(&format!("{key}-other"), words.choose_other);
            buttons.push(
                other
                    .on_press(move |app: &mut Atrium, tx: &mut Tx| {
                        super::chooses(app, &id);
                        picker::open(app, session_of_simulator(&id), tx);
                    })
                    .build(theme),
            );
        }
    }
    note(&key, failure(app, simulator, &problem.reason), detail, buttons)
}

/// Its picture ended, and did not come back by itself: the device may well be on.
pub(super) fn cut(app: &Atrium, simulator: &SimulatorState, again: impl Fn(&mut Atrium, &mut Tx) + 'static) -> El {
    let retry = button("simulator-again", t().session.simulator.retry).icon(icons::refresh()).tone(Tone::Primary).on_press(again).build(&app.look.theme);
    note("simulator-cut", failure(app, simulator, &SimulatorFailure::Picture).role("status"), None, vec![retry])
}

/// Where the screen of a device shows out of the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Where {
    Floating,
    Out,
}

fn window_of(id: &str) -> OutTarget {
    OutTarget::Browser { session_id: id.to_owned(), lane: SIMULATOR_LANE as u8 }
}

pub(super) fn elsewhere(app: &Atrium, id: &str) -> Option<Where> {
    let ui = app.state.desk.ui();
    let key = atrium_core::state::layout::out::out_key(&window_of(id));
    let floats = || ui.pip.as_ref().is_some_and(|pip| pip.session_id == id && pip.lane == SIMULATOR_LANE);
    if ui.out.contains(&key) { Some(Where::Out) } else { floats().then_some(Where::Floating) }
}

/// Its screen is out of the panel: not shown twice.
pub(super) fn away(app: &Atrium, id: &str, at: Where) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let key = format!("simulator-away-{id}");
    let (icon, title, text, name) = match at {
        Where::Out => (icons::pop_out(), words.elsewhere_title.out, words.elsewhere_text.out, words.show_window),
        Where::Floating => (icons::pip(), words.elsewhere_title.floating, words.elsewhere_text.floating, words.put_back),
    };
    let target = window_of(id);
    let back = button(&format!("{key}-back"), name).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        app.act(tx, |desk| if at == Where::Out { desk.pop_out(&target) } else { desk.close_pip() });
    });
    note(&key, empty(icon, title, Some(text), theme), None, vec![back.build(theme)])
}
