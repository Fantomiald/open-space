//! The code of a changed file, in the place of the conversation (`src/command/GitCode.tsx`).

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

/// What the file open in each session keeps, by the session's id.
#[derive(Default)]
pub struct GitCode {}

impl Place for GitCode {}

impl Panel for GitCode {
    /// The file open in this session.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// The comments written on lines and not sent yet, with the button that sends them together: at the foot of the panel.
/// None without any.
pub fn pending_comments(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
