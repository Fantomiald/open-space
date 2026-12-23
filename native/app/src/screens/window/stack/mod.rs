//! The sessions side by side, a column each.

use rune::tok;
use rune::{Cx, El, col, el, row};

use crate::screens::window::session::SessionWindow;
use crate::{Atrium, Panel, Place};

#[derive(Default)]
pub struct Stack;

impl Place for Stack {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        let t = tok::theme(!app.look.theme.light);
        let shown = app.state.desk.shown();
        let mut stack = row().grow(1.0).min_w(0.0).h_full();
        // with no session shown, an empty one keeps its place
        let none = [String::new()];
        for (at, id) in if shown.is_empty() { &none[..] } else { shown }.iter().enumerate() {
            if at > 0 {
                stack = stack.child(el().key(format!("edge-{id}")).w(1.0).h_full().fill(t.separator));
            }
            stack = stack.child(col().key(format!("slot-{id}")).grow(1.0).min_w(0.0).h_full().child(SessionWindow::of(app, id, cx)));
        }
        stack
    }
}

/// The handles around a window left free, keyed `key`.
pub fn free_handles(_key: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
