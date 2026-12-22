//! The live browser picture: nothing yet.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Picture;

impl Place for Picture {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("picture", "Picture", cx)
    }
}
