//! The panel of the simulator (`src/command/SimulatorView.tsx`, `SimulatorDevices.tsx`): the devices to pick from, the
//! screens of those running, their buttons.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

/// What the panel of each session keeps, by the session's id, and the picture of each device, by its own.
#[derive(Default)]
pub struct Simulator {}

impl Place for Simulator {}

impl Panel for Simulator {
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// The screen of the device `id` alone, as the floating window and the one taken out show it: its picture, touched and
/// typed in, or why there is none.
pub fn stage(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
