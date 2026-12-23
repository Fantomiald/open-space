//! The pieces of the interface that can be shown alone, with `--part <name>`: one file each.

pub mod diff;
pub mod graph;
pub mod picture;
pub mod terminal;

use atrium_core::Part;
use rune::{Cx, El};

use crate::{Atrium, Place};

pub fn view(part: Part, app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    match part {
        Part::Graph => graph::Graph::view(app, cx),
        Part::Terminal => terminal::Terminal::view(app, cx),
        Part::Picture => picture::Picture::view(app, cx),
        Part::Diff => diff::Diff::view(app, cx),
    }
}
