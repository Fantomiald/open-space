//! What is on the screen of a device, as a screen reader finds it: numbered over its picture and in a list, those
//! without a name told. `useElements`, `ElementMarks` and `ElementList` of `src/command/SimulatorEyes.tsx`.

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ScreenElement, SimulatorAction, SimulatorOrientation};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::rules::simulator::session_of_simulator;
use snowkite_core::state::simulator::pick::chosen_app;
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

use super::{Draft, Sheet, act};
use crate::kit::frames::{empty, line};
use crate::kit::shown::skeleton_rows;
use crate::kit::{Button, digits, icon_button};
use crate::screens::simulator::view;
use crate::theme::{sizes, tags};
use crate::{Snowkite, icons};

/// How long after an answer the screen is read again: a read asks iOS about each point of it. In seconds.
const READ_AGAIN: f64 = 1.5;
/// iOS tells nothing the first times it is asked: said to be so only after that long.
const WAKING: f64 = 6.0;

/// What is on the screen of a device, read again and again for as long as its list is shown. The times are on the clock
/// of the window that shows it.
#[derive(Default)]
pub(super) struct Reading {
    window: Option<String>,
    /// the device as it was when this began, none while the server is not there: another, or the same one turned, starts
    /// from nothing
    of: Option<(String, SimulatorOrientation)>,
    asked: f64,
    again: Option<f64>,
    /// the server answered since the last look
    pub told: bool,
    /// none before the first answer; none inside when iOS does not tell
    elements: Option<Option<Vec<ScreenElement>>>,
    pub marked: Option<usize>,
}

pub(super) fn button_key(id: &str) -> String {
    format!("simulator-elements-{id}")
}

/// Shows the elements of the device `id` in the place of what is under its picture, or hides them.
fn show(app: &mut Snowkite, id: &str, shown: bool, tx: &mut Tx) {
    let session = session_of_simulator(id).to_owned();
    if shown {
        // the screens again, when the settings were in their place
        view::show_settings(app, id, false, tx);
        app.simulator_eyes.sheets.insert(session, Sheet::Elements);
    } else {
        app.simulator_eyes.sheets.remove(&session);
    }
    tx.focus_when_shown(button_key(id), false);
}

pub(super) fn button(app: &Snowkite, id: &str) -> El {
    // its list is what reads them
    let shown = app.simulator_eyes.readings.contains_key(id);
    let of = id.to_owned();
    let button = icon_button(button_key(id), t().session.simulator.elements.title, icons::elements()).small().pressed(shown);
    button.on_press(move |app: &mut Snowkite, tx: &mut Tx| show(app, &of, !shown, tx)).build(&app.look.theme)
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let (window, now) = (tx.window_key().map(str::to_owned), tx.clock());
    let live = app.state.store.connection() == Connection::Live;
    let mut changed = false;
    let mut asks = vec![];
    for (id, reading) in app.simulator_eyes.readings.iter_mut().filter(|(_, reading)| reading.window == window) {
        let of = app.state.simulators.all().get(id).filter(|_| live).map(|device| (device.udid.clone(), device.orientation.clone()));
        if reading.of != of {
            *reading = Reading { window: window.clone(), of, asked: now, ..Reading::default() };
            changed = true;
            if reading.of.is_some() {
                asks.push(id.clone());
            }
        }
        let Some((udid, _)) = &reading.of else { continue };
        if std::mem::take(&mut reading.told)
            && let Some(found) = app.state.simulators.elements.of(id)
        {
            if (found.udid.is_empty() || found.udid == *udid) && (found.elements.is_some() || now - reading.asked > WAKING) {
                reading.elements = Some(found.elements.clone());
                changed = true;
            }
            reading.again = Some(now + READ_AGAIN);
        }
        // nobody looks at a window that is hidden: read again once it shows
        if let Some(at) = reading.again.filter(|_| tx.window_visible()) {
            if now >= at {
                reading.again = None;
                asks.push(id.clone());
            } else {
                tx.wake_at(at);
            }
        }
    }
    for id in asks {
        act(app, &id, SimulatorAction::Elements, tx);
    }
    changed
}

fn known<'a>(app: &'a Snowkite, id: &str) -> Option<&'a [ScreenElement]> {
    app.simulator_eyes.readings.get(id)?.elements.as_ref()?.as_deref()
}

/// The outlines over the picture, numbered as in the list. `size`: of the picture, in points.
pub(super) fn marks(app: &Snowkite, id: &str, size: (f32, f32), round: f32) -> Option<El> {
    let elements = known(app, id)?;
    let marked = app.simulator_eyes.readings.get(id)?.marked;
    let session = session_of_simulator(id);
    let name = app.state.sessions().iter().find(|each| each.id == session).map_or("", |each| display_name(&each.name, each.title.as_deref()));
    let ink = Color::srgb(tags::dark_enough_for_white(tags::color(name)).packed());
    let font = (size.0.min(size.1) * 0.045).clamp(6.0, sizes::TEXT_2XS);
    let marks = elements.iter().enumerate().map(|(at, element)| {
        let [x, y, w, h] = [element.x as f32 * size.0, element.y as f32 * size.1, element.width as f32 * size.0, element.height as f32 * size.1];
        let number = digits(text((at + 1).to_string()).font(TextStyle::new(font, sizes::MEDIUM).lh(font * 1.25))).color(Color::WHITE);
        let number = row().absolute(-0.5 * font, -0.875 * font).min_w(1.5 * font).px(0.25 * font).justify_center().radius(sizes::RADIUS_SM).fill(ink).child(number);
        let mark = el().key(format!("simulator-mark-{at}")).absolute(x, y).size(w, h).radius(sizes::RADIUS_SM).border(1.5, ink);
        let mark = if element.named { mark } else { mark.border_dash(4.0, 3.0) };
        (if marked == Some(at) { mark.fill(ink.alpha(0.28)) } else { mark }).child(number)
    });
    Some(el().key("simulator-marks").absolute(0.0, 0.0).size(size.0, size.1).radius(round).clip_rounded(round).a11y_hidden().children(marks))
}

fn role_of(element: &ScreenElement) -> &str {
    t().session.simulator.elements.roles.get(&element.r#type).unwrap_or(&element.role)
}

fn mark(app: &mut Snowkite, id: &str, at: usize) {
    if let Some(reading) = app.simulator_eyes.readings.get_mut(id) {
        reading.marked = Some(at);
    }
}

/// The elements by name; those a screen reader has no name for are told, and the session asked to name them.
pub(super) fn list(app: &Snowkite, id: &str, draft: Option<Draft>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.elements);
    let c = &theme.colors;
    let (on, off, left) = (id.to_owned(), id.to_owned(), id.to_owned());
    let reading = app.simulator_eyes.readings.get(id);
    let title = text(words.title).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let close = icon_button("simulator-elements-close", words.hide, icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| show(app, &left, false, tx));
    let head = row().w_full().min_h(40.0).shrink_by(0.0).pl(12.0).pr(8.0).items_center().child(title).child(close.build(theme));
    let body = match reading.and_then(|reading| reading.elements.as_ref()) {
        None => col().w_full().px(6.0).child(skeleton_rows("simulator-elements-reading", words.reading, 3, None, theme)),
        Some(None) => nothing(app),
        Some(Some(elements)) if elements.is_empty() => nothing(app),
        Some(Some(elements)) => col().w_full().px(6.0).pb(6.0).role("list").children(elements.iter().enumerate().map(|(at, element)| {
            let marked = reading.is_some_and(|reading| reading.marked == Some(at));
            line_of(app, id, at, element, marked)
        })),
    };
    let unnamed: Vec<&ScreenElement> = known(app, id).unwrap_or_default().iter().filter(|element| !element.named).collect();
    let foot = (!unnamed.is_empty()).then(|| {
        let reader = if app.state.simulators.all().get(id).is_some_and(|device| device.platform.is_some()) { "TalkBack" } else { "VoiceOver" };
        let said = text((words.warning)(unnamed.len() as f64, reader)).font(TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap();
        let said = col().grow(1.0).min_w(0.0).child(said);
        let ask = draft.map(|draft| {
            // as Math.round
            let percent = |part: f64| (part * 100.0 + 0.5).floor();
            let all = unnamed.iter().map(|element| (words.place)(role_of(element), percent(element.x), percent(element.y))).collect::<Vec<_>>().join("\n");
            let name = chosen_app(app.state.simulators.apps.of(session_of_simulator(id))).map_or("", |(_, name)| name);
            let (asked, to, fill) = ((words.ask)(name, &all, reader), draft.id.to_owned(), draft.fill);
            let button = Button::new("simulator-elements-ask", words.ask_session).icon(icons::send_up());
            button.on_press(move |app: &mut Snowkite, tx: &mut Tx| fill(app, &to, &asked, tx)).build(theme)
        });
        let foot =
            row().w_full().px(12.0).pt(8.0).pb(10.0).gap(8.0).items_center().child(icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission)).child(said).children(ask);
        col().w_full().shrink_by(0.0).child(line(theme)).child(foot)
    });
    col()
        .key(format!("simulator-elements-list-{id}"))
        .w_full()
        .h_frac(0.38)
        .min_h(144.0)
        .shrink()
        .role("region")
        .label(words.title)
        .on_mount(move |app: &mut Snowkite, tx: &mut Tx| {
            app.simulator_eyes.readings.insert(on.clone(), Reading { window: tx.window_key().map(str::to_owned), ..Reading::default() });
            tx.wake_at(tx.clock());
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| drop(app.simulator_eyes.readings.remove(&off)))
        .child(line(theme))
        .child(head)
        .child(col().key("simulator-elements-lines").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        .children(foot)
}

fn nothing(app: &Snowkite) -> El {
    let words = &t().session.simulator.elements;
    col().w_full().items_center().px(16.0).py(8.0).child(empty(icons::elements(), words.none, Some(words.none_text), &app.look.theme))
}

fn line_of(app: &Snowkite, id: &str, at: usize, element: &ScreenElement, marked: bool) -> El {
    let c = &app.look.theme.colors;
    let (said, ink) = if element.named {
        let words = [element.label.as_str(), element.value.as_str()].into_iter().filter(|words| !words.is_empty()).collect::<Vec<_>>().join(", ");
        (words, c.text)
    } else {
        (t().session.simulator.elements.unnamed.to_owned(), c.permission)
    };
    let role = role_of(element).to_owned();
    let key = format!("simulator-element-{at}");
    let number = digits(text((at + 1).to_string()).font(sizes::SMALL)).color(c.text_muted);
    let name = text(said.clone()).key("words").font(sizes::SMALL).color(ink).truncate().grow(1.0).min_w(0.0);
    let kind = text(role.clone()).font(sizes::SMALL).color(c.text_muted).nowrap();
    let (over, on, pressed) = (id.to_owned(), id.to_owned(), id.to_owned());
    let body = row().key(key).w_full().min_h(28.0).px(6.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus);
    let body = if marked { body.fill(c.tint_2) } else { body.hover_fill(c.tint_1) };
    let body = body
        .child(row().w(20.0).shrink_by(0.0).child(number))
        .child(name)
        .child(kind)
        .help_when_descendant_truncated("words", said.clone(), None)
        .on_hover_change(move |app: &mut Snowkite, on, _: &mut Tx| {
            if on {
                mark(app, &over, at);
            }
        })
        .on_focus_change(move |app: &mut Snowkite, focused, _: &mut Tx| {
            if focused {
                mark(app, &on, at);
            }
        });
    let button = headless::Button::new(body).label(format!("{} {said} {role}", at + 1)).on_press(move |app: &mut Snowkite, _: &mut Tx| mark(app, &pressed, at)).build();
    row().w_full().role("listitem").child(button)
}
