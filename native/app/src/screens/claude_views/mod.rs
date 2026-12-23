//! Claude's own panels: tools, context, usage.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct ClaudeViews;

impl Place for ClaudeViews {}

impl Panel for ClaudeViews {
    /// The panel asked of this session.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// How full the context of a session is, in its message box.
pub fn meter(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
