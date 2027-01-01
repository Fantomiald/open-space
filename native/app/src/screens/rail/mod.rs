//! The rail: the pages, the mods and the shortcuts the user put there, and the editor of tags.

use std::cell::Cell;

use rune::{Cx, El, Tx, el};
use snowkite_core::protocol::{ClientMessage, Preferences};
use snowkite_core::state::{Change, store};

use crate::kit::over::over;
use crate::theme::sizes;
use crate::{Place, Snowkite};

mod mods;
mod order;
mod pages;
mod pick;
mod rules;
mod shortcuts;
mod tags;
pub(crate) use tags::saved as saved_tags;
#[cfg(test)]
mod tests;

pub use mods::{mark as mod_mark, mod_items, pin_item};
pub use pages::{Page, page_icon, rail, rail_pages, toggle_rail_page};
pub use rules::{dashboards_closed, dashboards_shown};
pub use tags::{session_tags, tag_editor};

/// How wide the rail is, and the cards at its right.
pub const WIDTH: f32 = 52.0;
const CARD: f32 = WIDTH - sizes::GAP;

#[derive(Default)]
pub struct Rail {
    /// the mod or the shortcut being carried to another place
    carried: Option<order::Carried>,
    /// the order the server was asked for
    asked: Option<order::Asked>,
    /// where the last mod moved by the keyboard or its menu is now, read out
    placed: String,
    /// the choice of a shortcut to add
    pick: Option<pick::Pick>,
    tags: tags::Editing,
    /// how wide the main window is: a mod that opens floating is put at its right
    width: Cell<f64>,
}

impl Place for Rail {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        if cx.window_key().is_none() {
            app.rail.width.set(f64::from(cx.window_width()));
        }
        pick::overlay(app, cx).or_else(|| tags::pile_overlay(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        // what was asked before the connection went may be lost: the server's own order shows
        if matches!(change, Change::Store(store::Change::Server)) {
            app.rail.asked = None;
        }
    }

    fn poll(app: &mut Snowkite, _: f64, _: &mut Tx) -> bool {
        order::poll(app) | tags::poll(app)
    }
}

/// Over the whole window, whatever it is drawn in.
fn whole(layer: Vec<El>) -> El {
    over(el(), layer).absolute(0.0, 0.0).w_full().h_full()
}

/// Asks the server to keep changed settings; false, said to the user, when it is not there.
fn keep(app: &mut Snowkite, preferences: Preferences, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }))
}
