//! Where the sessions and mods sit: columns, slots, what is docked and what is taken out.

use super::Effects;
use crate::protocol::Message;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {}

#[derive(Default)]
pub struct Layout;

impl Layout {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}
