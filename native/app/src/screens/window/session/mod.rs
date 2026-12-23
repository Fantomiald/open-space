//! The window of one session: its conversation and its message box.

use rune::{Cx, El, col, el};

use crate::screens::composer::r#box::MessageBox;
use crate::screens::conversation::thread::Thread;
use crate::{Atrium, Panel, Place};

/// Its elements are keyed under "s-<id>": "s-<id>/message" tells them from those of the other sessions.
#[derive(Default)]
pub struct SessionWindow;

impl Place for SessionWindow {}

impl Panel for SessionWindow {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        col().key(format!("s-{id}")).w_full().h_full().child(col().w_full().grow(1.0).min_h(0.0).child(Thread::of(app, id, cx))).child(MessageBox::of(app, id, cx))
    }
}

/// The short facts of a session, in a line.
pub fn chips(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
