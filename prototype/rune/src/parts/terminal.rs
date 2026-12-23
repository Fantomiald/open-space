//! The terminal: nothing yet.

use rune::{Cx, El};

use crate::{Atrium, Place, nothing};

#[derive(Default)]
pub struct Terminal;

impl Place for Terminal {
    fn view(_: &Atrium, cx: &mut Cx<Atrium>) -> El {
        nothing("terminal", "Terminal", cx)
    }
}
