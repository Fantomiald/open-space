//! What is on a device's screen, and its films (`src/command/SimulatorEyes.tsx`).

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// Which devices have their elements shown, and the one marked, by the device's id.
#[derive(Default)]
pub struct SimulatorEyes {}

impl Place for SimulatorEyes {}

/// The elements numbered over the picture of the device, which this fills; none while they are not shown.
pub fn marks(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The same in a list, under the picture; none while they are not shown.
pub fn list(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The buttons of the device's bar: show its elements, film it.
pub fn buttons(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The film being made with its time, or the last one: play it, attach it, save it, throw it away; none without any.
pub fn film(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The film being played, in the place of the picture; none while none is.
pub fn player(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
