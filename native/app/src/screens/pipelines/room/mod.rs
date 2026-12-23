//! The conversation of a pipeline run.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Room;

impl Place for Room {}

impl Panel for Room {
    /// The room of this run.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// Who does what in the run a session belongs to, above its conversation.
pub fn bar(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The button that holds this run or lets it go on.
pub fn halt(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
