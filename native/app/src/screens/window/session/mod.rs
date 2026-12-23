//! The window of one session: its conversation and its message box.

use rune::{Cx, El, PointerButton, PointerEvent, Tx, col, el};

use crate::screens::composer::r#box::MessageBox;
use crate::screens::conversation::thread::Thread;
use crate::screens::window::out;
use crate::{Atrium, Panel, Place};

/// Its elements are keyed under "s-<id>": that tells them from those of the other sessions. What is pressed, typed
/// or focused in it gives the session the keyboard.
#[derive(Default)]
pub struct SessionWindow;

impl Place for SessionWindow {}

impl Panel for SessionWindow {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        let (pressed, focused) = (id.to_owned(), id.to_owned());
        // a field's focus is in its `TextEdit`, one for all windows: it moves in a window behind too
        let in_front = cx.window_focused();
        col()
            .key(format!("s-{id}"))
            .w_full()
            .h_full()
            // a press anywhere in the window is told to every column: only the one it fell in answers
            .on_any_press(move |app: &mut Atrium, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
                if at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h {
                    take_keyboard(app, &pressed, tx);
                }
            })
            .on_focus_within_change(move |app: &mut Atrium, within, tx: &mut Tx| {
                if within && in_front {
                    take_keyboard(app, &focused, tx);
                }
            })
            .child(col().w_full().grow(1.0).min_h(0.0).child(Thread::of(app, id, cx)))
            .child(MessageBox::of(app, id, cx))
    }
}

fn take_keyboard(app: &mut Atrium, id: &str, tx: &mut Tx) {
    // a window of its own leaves the main one as it was
    if out::session_of(tx.window_key()).is_none() && app.state.desk.shown().iter().any(|shown| shown == id) {
        app.show(id, tx);
    }
}

/// The short facts of a session, in a line.
pub fn chips(_: &Atrium, _session: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
