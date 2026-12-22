//! The message box: an empty place.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Composer;

impl Place for Composer {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("composer", "Message box", cx)
    }
}
