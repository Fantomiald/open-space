//! Running in the background: the tray, the menus of the system, one instance, quitting.

use rune::App;

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Background;

impl Place for Background {}

/// What closing and quitting do, before the app runs.
pub fn setup(app: App<Atrium>) -> App<Atrium> {
    app
}

/// Another Atrium runs already and was brought to the front: this one stops.
pub fn already_running() -> bool {
    false
}
