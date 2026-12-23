//! Pipelines and automations: what their messages mean for the screens, and what an edit sends.

pub mod graph;

use super::Effects;
use crate::protocol::Message;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {}

#[derive(Default)]
pub struct Teams;

impl Teams {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}
