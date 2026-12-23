//! The diff: nothing yet.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Diff;

impl Place for Diff {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("diff", "Diff", cx)
    }
}
