//! The pages a session published.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Pages;

impl Place for Pages {}

impl Panel for Pages {
    /// The pages of this session.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}
