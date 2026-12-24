//! Whether the user is here (`usePresence.ts`, `src/lib/touch.ts`): the server sends no notification while a window is in
//! front, nor to the phones while the user is at this computer; what happens in the open session while they are away is
//! seen once they are back.

use std::cell::Cell;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use atrium_core::protocol::ClientMessage;
use atrium_core::state::store::Connection;
use atrium_core::state::store::scope::is_device;
use rune::{Cx, Tx};

use crate::{Atrium, MAIN};

/// What the user does is told at most every so often.
pub(super) const INPUT_EVERY: f64 = 30_000.0;
/// They are away once they did nothing for this long (`AWAY_MS`, shared/absence.ts).
pub(super) const AWAY: f64 = 15.0 * 60_000.0;

#[derive(Default)]
pub(super) struct Presence {
    /// the main window has the keyboard of the system, as it was last drawn
    drawn_in_front: Cell<bool>,
    in_front: bool,
    /// what the server was told on this connection
    told: Option<bool>,
    /// when it was last told that the user is doing something
    input_at: f64,
    /// when they last did, none before the first frame
    touched: Option<f64>,
    /// what the state was told: the window is on screen, the user is here
    state: Option<(bool, bool)>,
    /// added to the clock by the tests
    #[cfg(test)]
    pub skipped: f64,
}

impl Presence {
    pub fn now(&self) -> f64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
        #[cfg(test)]
        let now = now + self.skipped;
        now
    }

    /// A connection opens, or is lost: it is told everything again.
    pub fn connection(&mut self, _live: bool) {
        self.told = None;
    }
}

/// While the main window is drawn: the keyboard of the system left it or came to it.
pub(super) fn look(app: &Atrium, cx: &Cx<Atrium>) {
    let front = cx.window_focused();
    if app.root.presence.drawn_in_front.replace(front) != front
        && let Some(wake) = &app.waker
    {
        // `follow` ran before this frame
        wake();
    }
}

/// Once a frame of any window; what time it is.
pub(super) fn follow(app: &mut Atrium, tx: &mut Tx) -> f64 {
    let main = tx.window_key().is_none_or(|key| key == MAIN);
    let visible = tx.window_visible();
    let device = is_device(app.state.store.scope());
    let live = app.state.store.connection() == Connection::Live;
    let me = &mut app.root.presence;
    let now = me.now();
    if main {
        me.in_front = me.drawn_in_front.get() && visible;
    }
    let touched = tx.input_waiting();
    if touched || me.touched.is_none() {
        me.touched = Some(now);
    }
    let front = me.in_front || app.out.front.is_some();
    let turned = me.told != Some(front);
    if live && (turned || touched && front && !device && now - me.input_at >= INPUT_EVERY) {
        let input = front && !device;
        if input {
            me.input_at = now;
        }
        me.told = Some(front);
        app.act(tx, |desk| desk.send(&ClientMessage::Presence { active: front, input }));
    }
    let me = &mut app.root.presence;
    let left = AWAY - (now - me.touched.unwrap_or(now));
    let here = left > 0.0;
    if here {
        // nobody draws a window at rest: it is woken to see that they left
        tx.wake_after(Duration::from_secs_f64(left / 1000.0));
    }
    let state = (if main { visible } else { me.state.is_none_or(|(visible, _)| visible) }, here);
    if me.state.replace(state) != Some(state) {
        let effects = app.state.presence(state.0, state.1);
        app.apply(effects, tx);
    }
    now
}

/// What time it is, in milliseconds.
pub(super) fn now_of(app: &Atrium) -> f64 {
    app.root.presence.now()
}
