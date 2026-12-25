//! The branch of a session, and what to clean.

use std::collections::BTreeMap;

use atrium_core::protocol::Session;
use atrium_core::state::desk::ToastKind;
use atrium_core::state::list::worktrees::shown_folder;
use atrium_core::state::store::Connection;
use atrium_core::state::workspace::reach_of;
use atrium_core::state::{Change, desk, store};
use atrium_core::words::t;
use rune::{Cx, El, TextStyle, Tx, el, row, text};

use crate::theme::{Theme, sizes};
use crate::{Atrium, Panel, Place, icons};

mod card;
mod panel;
#[cfg(test)]
mod tests;

pub use card::{news, news_item};

#[derive(Default)]
pub struct Branches {
    /// by session, what was pressed on its card and is not over
    cards: BTreeMap<String, card::Pressed>,
    panel: Option<panel::Open>,
}

impl Place for Branches {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        panel::overlay(app, cx)
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => panel::asked(app, tx),
            Change::Desk(desk::Change::Out) => panel::left(app, tx),
            Change::Desk(desk::Change::Toasts) | Change::Store(store::Change::Server | store::Change::Machines | store::Change::Sessions | store::Change::Session(_)) => {
                card::follow(app);
                panel::follow(app, tx);
            }
            _ => {}
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        panel::heard(app, message);
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        panel::poll(app, now, tx)
    }
}

impl Panel for Branches {
    /// The card of the branch of this session, at the end of its conversation: nothing when it has nothing to ask.
    fn of(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
        card::view(app, id).unwrap_or_else(el)
    }
}

fn session<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The folder a session's branch comes from, by its last part.
fn home(session: &Session) -> &str {
    atrium_core::help::format::folder_name(shown_folder(session))
}

/// Which connection to this computer is held, none while there is none: another one than before, and what was asked on
/// the old one may never be answered.
fn reach(app: &Atrium, machine: Option<&str>) -> Option<u64> {
    let store = &app.state.store;
    (store.connection() == Connection::Live).then(|| reach_of(store, machine)).flatten()
}

/// The last error said: a newer one is what became of what was asked.
fn last_error(app: &Atrium) -> u64 {
    app.state.desk.ui().toasts.iter().filter(|toast| toast.kind == ToastKind::Error).map(|toast| toast.id).max().unwrap_or(0)
}

/// The mark of a branch on a row of the list: its name on hover.
pub fn mark(app: &Atrium, id: &str) -> El {
    let Some(worktree) = session(app, id).and_then(|session| session.worktree.as_ref()) else { return el() };
    let said = (t().branches.icon)(&worktree.branch);
    let icon = icons::sized(icons::branch(), sizes::ICON_XS).color(app.look.theme.colors.text_muted);
    row().key(format!("branch-{id}-mark")).w_fit().items_center().role("img").label(said.clone()).help(said).child(icon)
}

/// The name of the branch of a session.
pub fn name(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    session(app, id).and_then(|session| session.worktree.as_ref()).map_or_else(el, |worktree| written(&worktree.branch, sizes::TEXT_SM, &app.look.theme))
}

/// A branch's name as it is written everywhere, among words of this size: also for one no session has yet.
pub fn written(branch: &str, size: f32, theme: &Theme) -> El {
    let font = TextStyle::new(size * 0.95, sizes::MEDIUM).lh(size * sizes::LEADING).mono();
    text(branch.to_owned()).font(font).color(theme.colors.accent).wrap().wrap_anywhere().shrink().min_w(0.0)
}
