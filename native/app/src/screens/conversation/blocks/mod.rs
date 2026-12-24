//! What a conversation and its message box show of the work around the words: a tool call and what it gave back, the
//! commands left running, a question asked aside, what is left to do.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use atrium_core::protocol::Session;
use atrium_core::state::thread::Row;
use atrium_core::state::{Change, desk, store};
use rune::{Cx, El, TextEdit, Tx, el};

use crate::{Atrium, Place};

mod action;
mod aside;
mod pending;
mod tasks;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Blocks {
    /// the calls whose whole output is shown: the session, and the number of the call in its conversation
    opened: HashSet<(String, u64)>,
    /// by session, the reply being typed to its question aside
    replies: HashMap<String, TextEdit>,
    /// by session, whether what is left to do is folded
    folded: RefCell<HashMap<String, bool>>,
    tasks: Option<tasks::Open>,
}

impl Place for Blocks {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        tasks::overlay(app, cx)
    }

    fn changed(app: &mut Atrium, change: &Change, _: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown) => {
                let held = app.state.desk.held();
                app.blocks.opened.retain(|(id, _)| held.contains(id));
                app.blocks.replies.retain(|id, _| held.contains(id));
                app.blocks.folded.get_mut().retain(|id, _| held.contains(id));
                tasks::follow(app);
            }
            Change::Store(store::Change::Server) => {
                // what was asked before the connection was lost may never be answered: the buttons are given back
                if let Some(open) = &mut app.blocks.tasks {
                    open.stopping.clear();
                }
                tasks::follow(app);
            }
            Change::Store(store::Change::Sessions | store::Change::Session(_)) => tasks::follow(app),
            _ => {}
        }
    }
}

fn session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// A tool call shown on its own (the "detailed actions" of the settings), with what it gave back: the row `index` of the
/// conversation of this session. Nothing for a row of another kind; a call that changed a file is shown by its diff.
pub fn action(app: &Atrium, id: &str, index: usize, _: &mut Cx<Atrium>) -> El {
    match app.state.rows(id).get(index) {
        Some(Row::Action(at)) => action_of(app, id, *at),
        _ => el(),
    }
}

/// The same from the place of the call among the items of the session: for the thread of one of its agents, and for a
/// list that makes its rows as they come into view (`virtual_rows` gives no `Cx`).
pub fn action_of(app: &Atrium, id: &str, at: usize) -> El {
    action::view(app, id, at).unwrap_or_else(el)
}

/// The commands a session left running, as a button of its head that lists them.
pub fn tasks(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    tasks::view(app, id).unwrap_or_else(el)
}

/// A question asked aside of a session, above its message box.
pub fn aside(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    aside::view(app, id, cx.window_size().1).unwrap_or_else(el)
}

/// What a session left for later, at the top of its message box.
pub fn pending(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    pending::view(app, id, cx.window_size().1).unwrap_or_else(el)
}
