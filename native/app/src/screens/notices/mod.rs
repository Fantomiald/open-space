//! Toasts, the trust question and the other notices.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Notices;

impl Place for Notices {}

/// A notice with what it asks in it, for the screen that owns the answer.
pub fn card(_: &Atrium, _: El, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The new version and its button, for the settings.
pub fn update_action(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}
