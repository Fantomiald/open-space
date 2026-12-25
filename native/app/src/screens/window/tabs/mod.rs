//! The sessions open as tabs (`src/command/OpenTabs.tsx`): the bar of a window, and those closed lately.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// What the bars keep: the menu open, the tab dragged, the room each has.
#[derive(Default)]
pub struct TabBar {}

impl Place for TabBar {}

/// The bar of the window that shows `session`, in the place of its title. `adding`: a new session is being asked for in
/// that window, and has a tab of its own. Drawn only while the sessions are in tabs.
pub fn bar(_: &Atrium, _session: &str, _adding: bool, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The tabs closed lately, under the new session when none is open; none while the sessions are in windows.
pub fn closed(_: &Atrium, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
