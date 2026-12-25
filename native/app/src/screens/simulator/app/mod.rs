//! The app of a session's folder on its device (`src/command/SimulatorApp.tsx`).

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// What is open of each session's app: its log and what it searches, its errors, the apps installed.
#[derive(Default)]
pub struct SimulatorApp {}

impl Place for SimulatorApp {}

/// Over the picture: launch, the step under way and the time left, reload, stop. Drawn without a device too, for the
/// launch that starts one; none when the folder has no app.
pub fn bar(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The errors of the last launch, under the bar; none without any, or closed.
pub fn trouble(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// Its log, under the picture; none while it is closed.
pub fn log(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The apps installed, in the place of the picture; none while they are not shown.
pub fn installed(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

/// The screen of the device `id`, where an app may be dropped.
pub fn drop_target(_: &Atrium, _id: &str, screen: El, _: &mut Cx<Atrium>) -> El {
    screen
}

/// The menu to install an app picked in a dialog of the system, and the rest: beside the buttons of the device.
pub fn menu(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
