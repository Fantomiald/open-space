//! What is beside a conversation: files, terminals, browsers, Mac apps and mods.

pub mod modview;
pub mod picture;
pub mod terminal;

use super::Effects;
use crate::protocol::Message;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {}

#[derive(Default)]
pub struct Workspace;

impl Workspace {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}
