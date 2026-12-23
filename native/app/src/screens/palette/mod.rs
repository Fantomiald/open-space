//! The search palette and the help of the shortcuts.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Palette;

impl Place for Palette {}

/// The keys the user can change, as a section of the settings.
pub fn shortcuts(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}
