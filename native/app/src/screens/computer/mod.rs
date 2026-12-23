//! The Mac apps a session uses.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Computer;

impl Place for Computer {}

impl Panel for Computer {
    /// What the session sees and does.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// The bar at the top of the window, with Stop.
pub fn bar(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The card that asks, in the window of its session.
pub fn card(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
