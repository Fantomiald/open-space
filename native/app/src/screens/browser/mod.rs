//! The browsers of a session: in its window (`pane`), floating over the windows or in a window of their own (`pip`), and
//! the page itself with the user's hands on it (`screen`). `src/command/BrowserView.tsx` and `BrowserPip.tsx`.

use std::collections::{BTreeMap, BTreeSet};

use rune::{Cx, El, Ime, Tx, col};
use snowkite_core::rules::simulator::SIMULATOR_LANE;
use snowkite_core::state::layout::out::{OutTarget, parse_out};
use snowkite_core::state::{Change, workspace};

use crate::{Panel, Place, Snowkite};

mod pane;
mod pip;
mod pointing;
mod screen;
#[cfg(test)]
mod tests;

pub(super) use pointing::{Aim, aimed, show as show_element};
pub(crate) use screen::zoom_page;
pub(super) use screen::{RING, agent_cursor, kept_by_app, named};

/// What is on screen of the browsers. A place that leaves it keeps nothing.
#[derive(Default)]
pub struct Browser {
    views: BTreeMap<screen::Spot, screen::View>,
    addresses: BTreeMap<(String, u64), pane::Address>,
    /// the sessions whose view of the user's Chrome shows, and the last screenshot of each
    chrome: BTreeSet<String>,
    shots: BTreeMap<String, pane::Shot>,
    pip: pip::Pip,
    /// the windows that lost the keyboard and did not get it back: what has it in them hears no shortcut
    away: BTreeSet<Option<String>>,
    /// an element of a page is being shown to the agent
    pointing: Option<pointing::Pointing>,
}

/// This window got the keyboard of the system, or lost it.
pub(crate) fn window_focus(app: &mut Snowkite, focused: bool, tx: &mut Tx) {
    let window = tx.window_key().map(str::to_owned);
    if focused {
        app.browser.away.remove(&window);
    } else {
        app.browser.away.insert(window);
    }
}

/// A session's browser in a window of its own, whose key is the one of `OutTarget::Browser`.
pub fn alone(app: &Snowkite, session: &str, lane: u64, cx: &mut Cx<Snowkite>) -> El {
    pip::alone(app, session, lane, cx)
}

impl Place for Browser {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        pip::overlay(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if !matches!(change, Change::Store(_) | Change::Desk(_) | Change::Workspace(_)) {
            return;
        }
        if matches!(change, Change::Workspace(workspace::Change::Pointed)) {
            pointing::answered(app, tx);
            return;
        }
        pip::follow(app, tx);
        screen::follow(app);
        pane::follow_address(app);
        pane::fetch_shots(app);
    }

    fn poll(app: &mut Snowkite, _: f64, _: &mut Tx) -> bool {
        let seen = app.browser.views.values_mut().fold(false, |changed, view| view.poll() | changed);
        app.browser.addresses.values_mut().fold(seen, |changed, address| address.poll() | changed)
    }

    /// What a dead key or an input method composed (`App::on_ime`).
    fn ime(app: &mut Snowkite, ime: &Ime, tx: &mut Tx) -> bool {
        screen::typed(app, if let Ime::Commit(words) = ime { words } else { "" }, tx)
    }

    /// The clipboard, pasted while the page has the keyboard (the window's root hears it).
    fn paste(app: &mut Snowkite, words: &str, tx: &mut Tx) -> bool {
        screen::typed(app, words, tx)
    }
}

impl Panel for Browser {
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        panel(app, id, Some(id), cx)
    }
}

/// The browsers of a session; `draft`: the message an element of a page can join, none where none is written.
pub fn panel(app: &Snowkite, id: &str, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    // the window of its own a simulator is in, which a browser's lane names
    if matches!(cx.window_key().and_then(parse_out), Some(OutTarget::Browser { lane, .. }) if u64::from(lane) == SIMULATOR_LANE) {
        return pip::alone(app, id, SIMULATOR_LANE, cx);
    }
    let view = screen::session_of(app, id).map(|session| pane::view(app, session, draft, cx));
    col().key("picture").w_full().h_full().grow(1.0).min_h(0.0).children(view)
}
