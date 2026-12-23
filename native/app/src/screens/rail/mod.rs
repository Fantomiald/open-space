//! The rail: the pages and the mods, and the editor of tags.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Rail;

impl Place for Rail {}

/// The tags of a session.
pub fn tag_editor(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The menu of a mod.
pub fn mod_menu(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
