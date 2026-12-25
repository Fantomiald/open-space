//! What a session said last (src/state/last-said.ts), for the card of its row. Part "Main: the card of a session in the
//! list" fills it.

use crate::protocol::{Event, Logged};

/// Of the last turn: the last words of the session, and its last result card.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LastSaid<'a> {
    pub text: Option<&'a str>,
    /// an [`Event::Files`] with a result
    pub card: Option<&'a Event>,
}

pub fn last_said(log: &[Logged]) -> LastSaid<'_> {
    let _ = log;
    LastSaid::default()
}
