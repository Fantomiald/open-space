//! Accounts, usage, keys, logs and notices.

use super::Effects;
use crate::protocol::Message;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {}

#[derive(Default)]
pub struct Accounts;

impl Accounts {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}
