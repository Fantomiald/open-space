//! Dictation in the message box.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Dictation;

impl Place for Dictation {}

impl Panel for Dictation {
    /// The button of the box with this id.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// What dictation has to say under the box with this id.
pub fn note(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
