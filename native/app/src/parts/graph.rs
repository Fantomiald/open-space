//! The pipeline graph: nothing yet.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Graph;

impl Place for Graph {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("graph", "Graph", cx)
    }
}
