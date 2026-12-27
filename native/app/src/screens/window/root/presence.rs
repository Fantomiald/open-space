//! Whether the user is here (`usePresence.ts`, `src/lib/touch.ts`): the server sends no notification while a window is in
//! front, nor to the phones while the user is at this computer; what happens in the open session while they are away is
//! seen once they are back.

use std::cell::Cell;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, Tx};
use snowkite_core::protocol::ClientMessage;
use snowkite_core::state::store::Connection;
use snowkite_core::state::store::scope::is_device;

use crate::{MAIN, Snowkite};

/// What the user does is told at most every so often.
pub(super) const INPUT_EVERY: f64 = 30_000.0;
/// They are away once they did nothing for this long (`AWAY_MS`, shared/absence.ts).
pub(super) const AWAY: f64 = 15.0 * 60_000.0;

/// Away for this long (`ABSENCE_MS`), they are told what happened: before anything is seen, the server has this long to say
/// it (`RECAP_WAIT_MS`, src/App.tsx).
const ABSENCE: f64 = 2.0 * 3_600_000.0;
const RECAP_WAIT: f64 = 1_500.0;

#[derive(Default)]
pub(super) struct Presence {
    /// the main window has the keyboard of the system, as it was last drawn
    drawn_in_front: Cell<bool>,
    in_front: bool,
    /// what the server knows on this connection: that nobody is in front, until told
    told: bool,
    /// when it was last told that the user is doing something
    input_at: f64,
    /// when they last did, none before the first frame
    touched: Option<f64>,
    /// when they came back from a long absence
    back: Option<f64>,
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

    /// A connection opens, or is lost: the server knows nothing of what the last one was told.
    pub fn forget_told(&mut self) {
        self.told = false;
    }
}

/// While the main window is drawn: the keyboard of the system left it or came to it.
pub(super) fn look(app: &Snowkite, cx: &Cx<Snowkite>) {
    let front = cx.window_focused();
    if app.root.presence.drawn_in_front.replace(front) != front
        && let Some(wake) = &app.waker
    {
        // `follow` ran before this frame
        wake();
    }
}

/// Once a frame of any window; what time it is.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) -> f64 {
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
    let front = me.in_front || app.out.front.is_some();
    let turned = me.told != front;
    // coming back to a window is doing something
    if touched || turned && front || me.touched.is_none() {
        if me.touched.is_some_and(|before| now - before >= ABSENCE) {
            me.back = Some(now);
        }
        me.touched = Some(now);
    }
    if live && (turned || touched && front && !device && now - me.input_at >= INPUT_EVERY) {
        let input = front && !device;
        if input {
            me.input_at = now;
        }
        me.told = front;
        app.act(tx, |desk| desk.send(&ClientMessage::Presence { active: front, input }));
    }
    let me = &mut app.root.presence;
    let left = AWAY - (now - me.touched.unwrap_or(now));
    let waits = me.back.map(|back| RECAP_WAIT - (now - back)).filter(|waits| *waits > 0.0);
    if let Some(waits) = waits {
        tx.wake_after(Duration::from_secs_f64(waits / 1000.0));
    }
    let here = left > 0.0 && waits.is_none();
    // (a window that never had the keyboard has nobody to see leave)
    if here && live && (me.in_front || me.input_at > 0.0) {
        // nobody draws a window at rest: it is woken to see that they left, before the next news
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
pub(super) fn now_of(app: &Snowkite) -> f64 {
    app.root.presence.now()
}
