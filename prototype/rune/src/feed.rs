//! The conversation: an empty place.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Feed;

impl Place for Feed {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("conversation", "Conversation", cx).grow(1.0)
    }
}
