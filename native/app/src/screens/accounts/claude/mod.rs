//! The Claude accounts and their usage.

use rune::{Cx, El, Tx, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Claude;

impl Place for Claude {}

/// The accounts, as a section of the settings.
pub fn panel(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The account in use, in the header, and its menu.
pub fn switcher(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}

/// A menu of accounts with `picked` shown; `pick` is told the one chosen.
pub fn picker(_: &Atrium, _: &str, _: fn(&mut Atrium, &str, &mut Tx), _: &mut Cx<Atrium>) -> El {
    el()
}

/// The mark of an account.
pub fn badge(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
