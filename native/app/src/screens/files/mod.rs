//! The files of a session and the code editor.

use rune::{Cx, El, el};

use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Files;

impl Place for Files {}

impl Panel for Files {
    /// The files of the folder of this session.
    fn of(_: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        el()
    }
}
