//! How a device is set, to test an app (`src/command/SimulatorSettings.tsx`).

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// What is typed in the settings of each device, by its id.
#[derive(Default)]
pub struct SimulatorSettings {}

impl Place for SimulatorSettings {}

/// The settings of the device `id`, beside its picture.
pub fn panel(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The notification being written, under the picture; none while none is.
pub fn notification(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
