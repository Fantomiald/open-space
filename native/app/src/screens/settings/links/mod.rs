//! Settings: devices, machines, bots and keys.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Links;

impl Place for Links {}

/// The rows of one section: "devices", "machines", "bots" or "keys".
pub fn section(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
