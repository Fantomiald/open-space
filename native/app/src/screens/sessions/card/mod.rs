//! The card beside a row of the list (`src/command/RowCard.tsx`, `AskCard.tsx`): what the session asks, answered there,
//! else its last answer and a one line reply. Part "Main: the card of a session in the list" fills it.

use rune::{Cx, El, el};

use crate::Atrium;

/// The card of the session with this id, drawn beside its row; nothing while none is pointed at.
pub fn card(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, id, cx);
    el()
}
