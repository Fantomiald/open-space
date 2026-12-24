//! The rail: the pages, the mods and the shortcuts the user put there, and the editor of tags.

use std::cell::Cell;

use atrium_core::protocol::{ClientMessage, Preferences};
use rune::{Cx, El, Tx, el};

use crate::kit::over::over;
use crate::{Atrium, Place};

mod mods;
mod order;
mod pages;
mod pick;
mod shortcuts;
mod tags;
#[cfg(test)]
mod tests;

pub use mods::{mod_items, mod_menu, pin_item};
pub use pages::rail;
pub use tags::{session_tags, tag_editor};

#[derive(Default)]
pub struct Rail {
    /// the mod or the shortcut being carried to another place
    carried: Option<order::Carried>,
    /// the choice of a shortcut to add
    pick: Option<pick::Pick>,
    tags: tags::Editing,
    /// how wide the main window is: a mod that opens floating is put at its right
    width: Cell<f64>,
}

impl Place for Rail {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        if cx.window_key().is_none() {
            app.rail.width.set(f64::from(cx.window_width()));
        }
        pick::overlay(app, cx).or_else(|| tags::pile_overlay(app, cx))
    }

    fn poll(app: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        order::poll(app) | tags::poll(app)
    }
}

/// Over the whole window, whatever it is drawn in.
fn whole(layer: Vec<El>) -> El {
    over(el(), layer).absolute(0.0, 0.0).w_full().h_full()
}

/// Asks the server to keep changed settings; false, said to the user, when it is not there.
fn keep(app: &mut Atrium, preferences: Preferences, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences: Box::new(preferences) }))
}
