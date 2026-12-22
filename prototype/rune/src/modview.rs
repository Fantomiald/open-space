//! The panel of the first mod: an empty place.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct ModView;

impl Place for ModView {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("mod", "Mod", cx)
    }
}
