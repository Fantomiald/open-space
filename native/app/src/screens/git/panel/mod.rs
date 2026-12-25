//! The Git panel of a session (`src/command/GitPanel.tsx`, `GitSteps.tsx`, `GitParts.tsx`): its five steps, from the
//! changes to the merge.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

/// What the panel of each session keeps, by the session's id.
#[derive(Default)]
pub struct GitPanel {}

impl Place for GitPanel {}

impl Panel for GitPanel {
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}

/// How many files of this session's repositories are not committed, for its button and its tab; none until known.
pub fn count(_: &Atrium, _session: &str) -> Option<usize> {
    None
}
