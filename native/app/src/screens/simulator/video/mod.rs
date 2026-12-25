//! The live screen of a device as a video (`src/lib/live-video.ts`), where the system can decode it.

use rune::{Cx, El};

use crate::{Atrium, Place};

/// The stream of each device shown, by its id.
#[derive(Default)]
pub struct SimulatorVideo {}

impl Place for SimulatorVideo {}

/// The newest frame of the device `id`, filling the room it is given; none where it cannot be decoded or did not start:
/// its pictures one after the other are drawn then.
pub fn live(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
