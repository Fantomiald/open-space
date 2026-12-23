//! What a session asks: a permission, a choice, a key, what to do at a limit.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Questions;

impl Place for Questions {}

impl Panel for Questions {
    /// What this session waits to be answered.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// What to do at a limit, as a notice.
pub fn limit_card(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The keys something asks by name: a mod, a linked service.
pub fn secret_rows(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The keys of an automation.
pub fn trigger_keys(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
