//! Windows taken out of Atrium: each draws what its key says, from the same state as the main one.

use rune::{Cx, El, Tx, el};

use crate::screens::window::session::SessionWindow;
use crate::{Atrium, Panel, Place, window_spec};

/// The key of a session's own window: this, then its id.
const SESSION: &str = "session:";

#[derive(Default)]
pub struct Out;

impl Place for Out {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        match session_of(cx.window_key()).map(str::to_owned) {
            Some(id) => SessionWindow::of(app, &id, cx),
            None => el(),
        }
    }
}

/// The session a window is of, from its key.
pub fn session_of(window: Option<&str>) -> Option<&str> {
    window?.strip_prefix(SESSION)
}

/// Opens a window for a session that is shown, or brings its window to the front.
pub fn open(session: &str, tx: &mut Tx) {
    tx.open_shared_window(window_spec(format!("{SESSION}{session}"), "Atrium", (720.0, 800.0)));
}

/// What a window of its own has in its corner: put back, keep above the others.
pub fn controls(_: &Atrium, _: &mut Cx<Atrium>) -> El {
    el()
}
