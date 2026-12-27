//! The Mac apps a session uses: its view (`view`), the guide of what the computer still needs (`guide`), the card that
//! asks (`card`), the bar at the top of the window (`bar`) and the icons of the apps (`icon`).
//! `src/command/ComputerView.tsx`, `ComputerGuide.tsx`, `ComputerCard.tsx`, `ComputerBar.tsx`, `ComputerPhase.tsx` and
//! `AppIcon.tsx`; what each one shows is worked out in `snowkite_core::state::workspace::computer`.
//!
//! A click on a window behind the others presses what is under it. Only Stop, and turning the apps off, take that one:
//! nothing else is given to an agent by a click made to bring Snowkite forward ([`in_front`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rune::{Cursor, Cx, El, ImageCache, LiveRegion, PressActivation, Tx, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, ComputerCommand, ComputerPhase, ComputerState, Session};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::Change;
use snowkite_core::state::workspace::computer::{PhaseWord, bar_session, phase_word, sees_computer};
use snowkite_core::words::t;

use crate::kit::{Button, Tone, ring};
use crate::theme::{Theme, sizes};
use crate::{Panel, Place, Snowkite, icons};

mod bar;
mod card;
mod guide;
mod icon;
#[cfg(test)]
mod tests;
mod view;

pub use icon::{IconSize, app_icon};

/// One column under this width (40rem).
const NARROW: f32 = 640.0;
/// How often a picture on its way is looked for.
const LOOK: Duration = Duration::from_millis(30);

/// Where a session's view shows: the window, and the session.
type Spot = (Option<String>, String);

#[derive(Default)]
pub struct Computer {
    /// the pictures on screen; one that leaves it is let go of
    pictures: BTreeMap<Spot, view::Live>,
    /// the guides on screen, and when each last looked for a permission
    guides: BTreeMap<Spot, Instant>,
    /// the cards there are, by id: when their buttons answer
    cards: BTreeMap<String, card::Guard>,
    /// the icons of the apps, by address: as many as there are apps used
    icons: RefCell<BTreeMap<String, icon::Icon>>,
    images: Option<ImageCache>,
}

impl Place for Computer {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        if matches!(change, Change::Workspace(_) | Change::Store(_)) {
            view::follow(app);
            card::forget(app);
        }
        if matches!(change, Change::Store(snowkite_core::state::store::Change::Server)) {
            icon::forget_failures(app);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        guide::look(app, tx);
        // each has its turn
        view::poll(app) | card::poll(app) | icon::poll(app, tx)
    }
}

impl Panel for Computer {
    /// What the session sees and does.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        session_of(app, id).map_or_else(el, |session| view::view(app, session, cx))
    }
}

/// The session of the bar at the top: the one that has the mouse, is paused or asks, unless the window shows its Mac apps
/// already, with their own Stop.
fn bar_of(app: &Snowkite) -> Option<&str> {
    bar_session(app.state.workspace.computers.all()).filter(|id| !sees_computer(&app.state.desk, id))
}

/// Whether the bar at the top of the window has something to say.
pub fn shows_bar(app: &Snowkite) -> bool {
    bar_of(app).is_some()
}

/// The bar at the top of the window, with Stop; nothing while it has nothing to say. Its place gives it its margin.
pub fn bar(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    bar::bar(app, cx).unwrap_or_else(el)
}

/// The card that asks, in the window of its session: over its message box. The view of the Mac apps draws its own.
pub fn card(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    session_of(app, id).and_then(|session| card::card(app, session, true)).unwrap_or_else(el)
}

fn session_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn state_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a ComputerState> {
    app.state.workspace.computers.all().get(id)
}

fn name_of(session: &Session) -> &str {
    display_name(&session.name, session.title.as_deref())
}

/// This window is a linked device: it watches and stops, the rest is done at the computer.
fn on_device(app: &Snowkite) -> bool {
    app.state.store.device().is_some()
}

/// The press was made in the window, not to bring it forward.
fn in_front(tx: &Tx) -> bool {
    !matches!(tx.press_activation(), Some(PressActivation::Activating | PressActivation::Unknown))
}

/// Asks the server; false, and why said, when it could not leave.
fn send(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// A button that asks something of the Mac apps of a session, keyed `<key>-<what it asks>`.
fn command(key: &str, session: &str, action: ComputerCommand, name: &str) -> Button {
    let id = session.to_owned();
    Button::new(format!("{key}-{}", action.as_str()), name).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if in_front(tx) {
            send(app, &ClientMessage::Computer { session_id: id.clone(), action: action.clone() }, tx);
        }
    })
}

/// Stop. Where there is one column, a thumb must not miss it: it is as tall as one there.
fn stop(key: &str, session: &str, narrow: bool, theme: &Theme) -> El {
    let id = session.to_owned();
    let press = move |app: &mut Snowkite, tx: &mut Tx| {
        send(app, &ClientMessage::ComputerStop { session_id: id.clone() }, tx);
    };
    if !narrow {
        return Button::new(key, t().computer.stop).tone(Tone::Danger).small().icon(icons::square_stop()).on_press(press).build(theme).shrink_by(0.0);
    }
    let c = &theme.colors;
    let words = text(t().computer.stop).font(sizes::LABEL).color(c.error).a11y_hidden();
    let body = row().h(40.0).shrink_by(0.0).px(sizes::SPACE_3).gap(6.0).items_center().justify_center().radius(sizes::RADIUS_SM);
    let body = body.fill(c.error.alpha(0.12)).hover_fill(c.error.alpha(0.18)).press_offset(0.0, 1.0).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icons::square_stop(), sizes::ICON_SM).color(c.error)).child(words);
    headless::Button::new(ring(body, theme).key(key.to_owned())).label(t().computer.stop).on_press(press).build()
}

/// The word of its state.
fn phase_name(state: &ComputerState) -> &'static str {
    let words = &t().computer.phases;
    match phase_word(state) {
        PhaseWord::Asking => words.asking,
        PhaseWord::Phase(phase) => words.get(phase.as_str()).unwrap_or_default(),
    }
}

/// Where the agent stands, in a word, with a dot in the colour of the state. `src/command/ComputerPhase.tsx`.
fn phase(state: &ComputerState, theme: &Theme) -> El {
    let c = &theme.colors;
    let (dot, ink) = match phase_word(state) {
        PhaseWord::Asking | PhaseWord::Phase(ComputerPhase::Paused) => (c.permission, c.permission),
        PhaseWord::Phase(ComputerPhase::Acting) => (c.working, c.text_muted),
        PhaseWord::Phase(_) => (c.idle, c.text_muted),
    };
    let word = text(phase_name(state)).font(sizes::SMALL).color(ink).nowrap().role("status").live_region(LiveRegion::Polite);
    row().shrink_by(0.0).gap(6.0).items_center().child(el().size(6.0, 6.0).radius(3.0).fill(dot)).child(word)
}
