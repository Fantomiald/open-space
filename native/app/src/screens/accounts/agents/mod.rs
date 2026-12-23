//! The other agents and their catalogue.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Agents;

impl Place for Agents {}

/// The agents found and their accounts, as a section of the settings.
pub fn signed_in(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The catalogue an agent is added from.
pub fn catalog(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The agents of a folder, as the pipelines pick from them.
pub fn library(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
