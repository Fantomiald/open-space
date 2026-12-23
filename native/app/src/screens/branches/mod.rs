//! The branch of a session, and what to clean.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Branches;

impl Place for Branches {}

impl Panel for Branches {
    /// The card of the branch of this session.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// What happened to a branch, as a line of its conversation.
pub fn news(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The mark of a branch on a row of the list.
pub fn mark(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The name of the branch of a session.
pub fn name(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
