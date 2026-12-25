//! What connects a mod to its service (`src/command/ModConnect.tsx`).

use rune::{Cx, El};

use crate::{Atrium, Place};

/// What is typed in the dialog. It is drawn by the `overlay`, for the mod `desk.open_mod_connect` named.
#[derive(Default)]
pub struct ModConnect {}

impl Place for ModConnect {}

/// The account a mod uses and the menu to change it, in the head of its window; none for a mod that uses none.
pub fn account(_: &Atrium, _mod: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}
