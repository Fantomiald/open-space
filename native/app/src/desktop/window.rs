//! The app's windows and their look: size, place, title bar.

use rune::{App, SharedWindowSpec};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct MainWindow;

impl Place for MainWindow {}

/// The main window, before it runs.
pub fn setup(app: App<Atrium>) -> App<Atrium> {
    app
}

/// A window taken out of the main one, before it opens.
pub fn dress(spec: SharedWindowSpec<Atrium>) -> SharedWindowSpec<Atrium> {
    spec
}
