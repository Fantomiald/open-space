//! The list of sessions: an empty place.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct List;

impl Place for List {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("list", "Sessions", cx)
    }
}
