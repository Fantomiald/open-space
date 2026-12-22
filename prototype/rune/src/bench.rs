//! `--bench`: the window driven by the bench of prototype/gpui. Nothing yet.

use std::process::ExitCode;

use rune::{App, Tx};

use crate::Atrium;

#[derive(Default)]
pub struct Bench;

/// Once a frame: true when a command of the bench changed what is shown.
pub fn poll(_: &mut Atrium, _: f64, _: &mut Tx) -> bool {
    false
}

/// Drives the app as the bench asks, instead of opening it.
pub fn run(_: App<Atrium>) -> ExitCode {
    eprintln!("the bench of this window is not written yet");
    ExitCode::FAILURE
}
