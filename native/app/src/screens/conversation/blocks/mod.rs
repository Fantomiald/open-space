//! What a conversation and its message box show of the work around the words: a tool call and what it gave back, the
//! commands left running, a question asked aside, what is left to do.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use rune::{Cx, El, TextEdit, Tx, el};
use snowkite_core::protocol::Session;
use snowkite_core::state::{Change, desk, store, workspace};

use crate::{Place, Snowkite};

mod action;
mod aside;
mod pending;
mod servers;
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
    servers: Option<servers::Open>,
}

impl Place for Blocks {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        tasks::overlay(app, cx).or_else(|| servers::overlay(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown) => {
                let held = app.state.desk.held();
                app.blocks.opened.retain(|(id, _)| held.contains(id));
                app.blocks.replies.retain(|id, _| held.contains(id));
                app.blocks.folded.get_mut().retain(|id, _| held.contains(id));
                tasks::follow(app);
                servers::follow(app);
            }
            Change::Workspace(workspace::Change::Terminals) => servers::follow(app),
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

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// A tool call shown on its own (the "detailed actions" of the settings), with what it gave back, or its short diff when
/// it changed a file: the item `at` of this session, its own or of one of its agents.
pub fn action(app: &Snowkite, id: &str, at: usize) -> El {
    action::view(app, id, at).unwrap_or_else(el)
}

/// The commands a session left running, as a button of its head that lists them.
pub fn tasks(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    tasks::view(app, id).unwrap_or_else(el)
}

/// Whether a session has commands left running, those its servers already show aside.
pub fn has_tasks(app: &Snowkite, id: &str) -> bool {
    tasks::running(app, id).is_some()
}

/// The servers a session's own programs listen with, as a button of its head that lists them.
pub fn servers(app: &Snowkite, id: &str) -> El {
    servers::view(app, id).unwrap_or_else(el)
}

/// A question asked aside of a session, above its message box.
pub fn aside(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    aside::view(app, id, cx.window_size().1).unwrap_or_else(el)
}

/// What a session left for later, at the top of its message box.
pub fn pending(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    pending::view(app, id, cx.window_size().1).unwrap_or_else(el)
}
