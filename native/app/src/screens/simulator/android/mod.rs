//! What Android alone has in the panel of the simulator: what is missing to run one, and its own buttons.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Android {}

impl Place for Android {}

/// Under the devices to pick from: no SDK, no emulator, no image, and which one to install. None when there is an
/// emulator to start.
pub fn missing(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The buttons an Android device has and an iOS one does not.
pub fn buttons(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
