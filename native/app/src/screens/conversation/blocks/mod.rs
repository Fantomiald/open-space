//! What a conversation and its message box show of the work around the words.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Blocks;

impl Place for Blocks {}

/// A run of tool calls of a session: the row of its thread at this place.
pub fn action(_: &Atrium, _: &str, _: usize, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The tasks a session has at work in the background.
pub fn tasks(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// A question asked aside of a session.
pub fn aside(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// What a session left for later, above its message box.
pub fn pending(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
