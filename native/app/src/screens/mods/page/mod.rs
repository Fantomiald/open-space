//! The page of the mods (`src/command/ModsTab.tsx`, `MakingMod.tsx`, `DescribeField.tsx`): describe one, yours, those
//! ready to install.

use atrium_core::state::teams::writer::TeamWriter;
use rune::{Cx, El, TextEdit, Tx, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct ModsPage {}

impl Place for ModsPage {
    /// The whole page, in the place of the sessions (`AddonsPage::Mods`).
    fn view(_: &Atrium, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// The words of a field that describes what an agent is to make.
#[derive(Debug, Clone, Copy)]
pub struct DescribeWords {
    /// in the empty field
    pub title: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub follow: &'static str,
    pub asking: &'static str,
    pub see: &'static str,
}

/// The field where a mod, or a pipeline, is described, with the state of the agent that writes it (`writer`). What is
/// typed is the caller's: `edit` gives it, `send` is called with it.
pub fn describe(
    _: &Atrium,
    _key: &str,
    _: DescribeWords,
    _: Option<&TeamWriter>,
    _edit: fn(&mut Atrium) -> &mut TextEdit,
    _send: fn(&mut Atrium, &mut Tx),
    _: &mut Cx<Atrium>,
) -> El {
    el()
}
