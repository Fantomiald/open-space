//! `--bench`: the window hidden, driven by a script over stdin and stdout.

use gpui_kit::*;

use crate::window::Atrium;

pub fn start(_: Entity<Atrium>, _: &mut Window, cx: &mut App) {
    eprintln!("--bench does nothing yet");
    cx.quit();
}
