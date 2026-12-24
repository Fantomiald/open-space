//! The Mac apps a session uses: its view (`view`), the guide of what the computer still needs (`guide`), the card that
//! asks (`card`), and the bar at the top of the window (`bar`). `src/command/ComputerView.tsx`, `ComputerGuide.tsx`,
//! `ComputerCard.tsx` and `ComputerBar.tsx`; what each one shows is worked out in `atrium_core::state::workspace::computer`.
//!
//! A click on a window behind the others presses what is under it. Only Stop, and turning the apps off, take that one:
//! nothing else is given to an agent by a click made to bring Atrium forward ([`in_front`]).

use std::collections::BTreeMap;
use std::time::Instant;

use atrium_core::protocol::{ClientMessage, ComputerCommand, ComputerState, Session};
use atrium_core::rules::session_names::display_name;
use atrium_core::state::Change;
use atrium_core::state::workspace::computer::{PhaseWord, phase_word};
use atrium_core::words::t;
use rune::{Cursor, Cx, El, PressActivation, TextStyle, Tx, el, row, text};
use rune_kit::headless;

use crate::kit::{Button, ring};
use crate::theme::{Theme, sizes};
use crate::{Atrium, Panel, Place, icons};

mod bar;
mod card;
mod guide;
#[cfg(test)]
mod tests;
mod view;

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
}

impl Place for Computer {
    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        if matches!(change, Change::Workspace(_) | Change::Store(_)) {
            view::follow(app);
            card::forget(app);
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        guide::look(app, tx);
        // both have their turn
        view::poll(app) | card::poll(app)
    }
}

impl Panel for Computer {
    /// What the session sees and does.
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        session_of(app, id).map_or_else(el, |session| view::view(app, session, cx))
    }
}

/// The bar at the top of the window, with Stop; nothing while no session has the mouse, is paused or asks.
pub fn bar(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    bar::bar(app, cx).unwrap_or_else(el)
}

/// The card that asks, in the window of its session: over its message box. The view of the Mac apps draws its own.
pub fn card(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    session_of(app, id).and_then(|session| card::card(app, session, true)).unwrap_or_else(el)
}

fn session_of<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn state_of<'a>(app: &'a Atrium, id: &str) -> Option<&'a ComputerState> {
    app.state.workspace.computers.all().get(id)
}

fn name_of(session: &Session) -> &str {
    display_name(&session.name, session.title.as_deref())
}

/// This window is a linked device: it watches and stops, the rest is done at the computer.
fn on_device(app: &Atrium) -> bool {
    app.state.store.device().is_some()
}

/// The press was made in the window, not to bring it forward.
fn in_front(tx: &Tx) -> bool {
    !matches!(tx.press_activation(), Some(PressActivation::Activating | PressActivation::Unknown))
}

/// Asks the server; false, and why said, when it could not leave.
fn send(app: &mut Atrium, message: &ClientMessage, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(message))
}

/// A button that asks something of the Mac apps of a session, keyed `<key>-<what it asks>`.
fn command(key: &str, session: &str, action: ComputerCommand, name: &str) -> Button {
    let id = session.to_owned();
    Button::new(format!("{key}-{}", action.as_str()), name).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        if action == ComputerCommand::Off || in_front(tx) {
            send(app, &ClientMessage::Computer { session_id: id.clone(), action: action.clone() }, tx);
        }
    })
}

fn stop(session: &str) -> impl Fn(&mut Atrium, &mut Tx) + 'static {
    let id = session.to_owned();
    move |app, tx| {
        send(app, &ClientMessage::ComputerStop { session_id: id.clone() }, tx);
    }
}

/// Stop, this tall and as wide as its place allows: the shared buttons have no such size.
fn large_stop(key: &str, session: &str, height: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = text(t().computer.stop).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.error).a11y_hidden();
    let body = row().h(height).px(sizes::SPACE_3).gap(6.0).items_center().justify_center().radius(sizes::RADIUS_MD);
    let body = body.fill(c.error.alpha(0.12)).hover_fill(c.error.alpha(0.18)).press_offset(0.0, 1.0).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icons::square_stop(), sizes::ICON_MD).color(c.error)).child(words);
    headless::Button::new(ring(body, theme).key(key.to_owned())).label(t().computer.stop).on_press(stop(session)).build()
}

/// The word of its state.
fn phase_name(state: &ComputerState) -> &'static str {
    let words = &t().computer.phases;
    match phase_word(state) {
        PhaseWord::Asking => words.asking,
        PhaseWord::Phase(phase) => words.get(phase.as_str()).unwrap_or_default(),
    }
}
