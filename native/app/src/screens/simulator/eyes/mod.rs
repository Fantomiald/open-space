//! What is on a device's screen (`elements`), and its films (`film`): `src/command/SimulatorEyes.tsx`.

use std::collections::BTreeMap;

use atrium_core::protocol::{ClientMessage, SimulatorAction};
use atrium_core::rules::simulator::session_of_simulator;
use atrium_core::state::Change;
use atrium_core::state::simulator;
use rune::{Cx, El, Tx, row};

use crate::{Atrium, Place};

mod elements;
mod film;
#[cfg(test)]
mod film_tests;
#[cfg(test)]
pub(super) mod tests;

/// What is open under the screens of a session's devices, one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sheet {
    Elements,
    /// the notification being written (`settings`)
    Notification,
}

#[derive(Default)]
pub struct SimulatorEyes {
    /// by session
    pub(super) sheets: BTreeMap<String, Sheet>,
    /// by device: those whose list is on screen
    readings: BTreeMap<String, elements::Reading>,
    /// by device: those whose film is played in the place of the picture
    players: BTreeMap<String, film::Player>,
}

impl SimulatorEyes {
    #[cfg(test)]
    fn marked(&self, id: &str) -> Option<usize> {
        self.readings.get(id)?.marked
    }

    #[cfg(test)]
    fn film_here(&self, id: &str) -> bool {
        self.players.get(id).is_some_and(film::Player::here)
    }
}

fn act(app: &mut Atrium, id: &str, action: SimulatorAction, tx: &mut Tx) {
    let message = ClientMessage::Simulator { session_id: id.to_owned(), action, all: false };
    app.act(tx, |desk| desk.send(&message));
}

impl Place for SimulatorEyes {
    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        // read by the poll of the window that shows them, on its own clock
        if let Change::Simulator(simulator::Change::Elements(id)) = change
            && let Some(reading) = app.simulator_eyes.readings.get_mut(id)
        {
            reading.told = true;
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        elements::poll(app, tx) | film::poll(app, tx)
    }
}

/// The elements numbered over the picture of the device, which this fills; none while they are not shown. `size`: of the
/// picture, in points, and `round` its corners.
pub fn marks(app: &Atrium, id: &str, size: (f32, f32), round: f32) -> Option<El> {
    elements::marks(app, id, size, round)
}

/// The same in a list, under the picture; none while they are not shown.
pub fn list(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    (app.simulator_eyes.sheets.get(session_of_simulator(id)) == Some(&Sheet::Elements)).then(|| elements::list(app, id))
}

/// The button of the device's bar that shows its elements.
pub fn buttons(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    row().child(elements::button(app, id))
}

/// Over the picture of a device being filmed: for how long, and its end; none otherwise. `width`: of the place it is in.
pub fn filming(app: &Atrium, id: &str, width: f32, cx: &mut Cx<Atrium>) -> Option<El> {
    film::filming(app, id, width, cx)
}

/// The last film, under the picture: play it, save it, throw it away; none without any.
pub fn film(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    film::card(app, id)
}

/// The film being played, in the place of the picture; none while none is.
pub fn player(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    film::player(app, id)
}
