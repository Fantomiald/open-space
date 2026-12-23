//! The editor of an automation.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Editor;

impl Place for Editor {}

/// The fields of a script, of a trigger or of a step keyed `id`.
pub fn script_fields(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// What a script of a run's step printed.
pub fn script_result(_: &Atrium, _: &str, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// A session an automation or a pipeline started.
pub fn spawned_row(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The runs of an automation.
pub fn runs(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The deleted automations, to bring one back.
pub fn deleted(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}
