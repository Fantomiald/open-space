//! The dots of the background and the light of the day.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Ground;

impl Place for Ground {}

/// A field of dots, behind what is drawn over it.
pub fn dots(_: &mut Cx<Atrium>) -> El {
    el()
}
