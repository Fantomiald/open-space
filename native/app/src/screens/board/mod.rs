//! The notes of a folder (`BoardDialog.tsx`) and the recap of an absence (`RecapPage.tsx`).

use rune::{Cx, El, KeyEvent, Tx};
use snowkite_core::protocol::{self, Message};
use snowkite_core::state::{Change, desk, store};

use crate::{MAIN, Place, Snowkite};

mod notes;
mod recap;
mod sheet;
#[cfg(test)]
mod tests;

pub use recap::reason as run_reason;

#[derive(Default)]
pub struct Board {
    notes: notes::Notes,
    recap: recap::Recap,
}

fn main_window(key: Option<&str>) -> bool {
    key.is_none_or(|key| key == MAIN)
}

/// Whether a dialog is open: the recap does not open over it, nor takes its keys.
fn dialog(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.palette.is_some()
        || ui.usage_open
        || ui.whats_new_open
        || ui.settings_open
        || ui.secrets.is_some()
        || ui.board_open
        || ui.mod_settings.is_some()
        || ui.team_ask.is_some()
        || ui.naming_section.is_some()
        || ui.trust.is_some()
        || ui.branches_for.is_some()
}

impl Place for Board {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        recap::page(app, cx)
    }

    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        (app.board.notes.open && main_window(cx.window_key())).then(|| sheet::dialog(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) | Change::Store(store::Change::Device) => notes::turned(app, tx),
            Change::Desk(desk::Change::Pages) => recap::turned(app),
            Change::Desk(desk::Change::Absence) => recap::back(app, tx),
            Change::Store(store::Change::Server) => notes::connection(app, tx),
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, message: &str, tx: &mut Tx) {
        if !message.contains(r#""t":"note"#) {
            return;
        }
        match protocol::parse(message) {
            Some(Message::Notes { .. }) => notes::listed(app, tx),
            Some(Message::Note { note, outcome }) => notes::answered(app, note, &outcome, tx),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        main_window(tx.window_key()) && notes::poll(app, now, tx) | recap::poll(app, tx)
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        main_window(tx.window_key()) && if app.board.notes.open { sheet::key(app, event, tx) } else { recap::key(app, event, tx) }
    }
}
