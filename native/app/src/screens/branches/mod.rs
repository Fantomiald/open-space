//! The branch of a session, and what to clean.

use std::collections::BTreeMap;

use rune::{Cx, El, TextEdit, TextStyle, Tx, el, row, text};
use snowkite_core::protocol::Session;
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::list::worktrees::shown_folder;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::reach_of;
use snowkite_core::state::{Change, desk, store};
use snowkite_core::words::t;

use crate::theme::{Theme, sizes};
use crate::{Panel, Place, Snowkite, icons};

mod card;
mod panel;
mod queue;
#[cfg(test)]
mod tests;

pub use card::{news, news_item};
pub use queue::menu_item;

#[derive(Default)]
pub struct Branches {
    /// by session, what was pressed on its card and is not over
    cards: BTreeMap<String, card::Pressed>,
    panel: Option<panel::Open>,
    asking: Option<queue::Asking>,
    /// what the field of the dialog writes in during the frame that closes it
    spare: TextEdit,
}

impl Place for Branches {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        queue::overlay(app, cx).or_else(|| panel::overlay(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => panel::asked(app, tx),
            Change::Desk(desk::Change::Out) => panel::left(app, tx),
            Change::Desk(desk::Change::Toasts) | Change::Store(store::Change::Server | store::Change::Machines | store::Change::Sessions | store::Change::Session(_)) => {
                card::follow(app);
                queue::follow(app, tx);
                panel::follow(app, tx);
            }
            _ => {}
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        panel::heard(app, message);
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let late = queue::poll(app, now, tx);
        panel::poll(app, now, tx) || late
    }
}

impl Panel for Branches {
    /// The card of the branch of this session, at the end of its conversation: nothing when it has nothing to ask.
    fn of(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
        card::view(app, id).unwrap_or_else(el)
    }
}

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The folder a session's branch comes from, by its last part.
fn home(session: &Session) -> &str {
    snowkite_core::help::format::folder_name(shown_folder(session))
}

/// Which connection to this computer is held, none while there is none: another one than before, and what was asked on
/// the old one may never be answered.
fn reach(app: &Snowkite, machine: Option<&str>) -> Option<u64> {
    let store = &app.state.store;
    (store.connection() == Connection::Live).then(|| reach_of(store, machine)).flatten()
}

/// The last error said: a newer one is what became of what was asked.
fn last_error(app: &Snowkite) -> u64 {
    app.state.desk.ui().toasts.iter().filter(|toast| toast.kind == ToastKind::Error).map(|toast| toast.id).max().unwrap_or(0)
}

/// The mark of a branch on a row of the list: its name on hover.
pub fn mark(app: &Snowkite, id: &str) -> El {
    let Some(worktree) = session(app, id).and_then(|session| session.worktree.as_ref()) else { return el() };
    let said = (t().branches.icon)(&worktree.branch);
    let icon = icons::sized(icons::branch(), sizes::ICON_XS).color(app.look.theme.colors.text_muted);
    row().key(format!("branch-{id}-mark")).w_fit().items_center().role("img").label(said.clone()).help(said).child(icon)
}

/// The name of the branch of a session.
pub fn name(app: &Snowkite, id: &str, _: &mut Cx<Snowkite>) -> El {
    session(app, id).and_then(|session| session.worktree.as_ref()).map_or_else(el, |worktree| written(&worktree.branch, sizes::TEXT_SM, &app.look.theme))
}

/// A branch's name as it is written everywhere, among words of this size: also for one no session has yet.
pub fn written(branch: &str, size: f32, theme: &Theme) -> El {
    let font = TextStyle::new(size * 0.95, sizes::MEDIUM).lh(size * sizes::LEADING).mono();
    text(branch.to_owned()).font(font).color(theme.colors.accent).wrap().wrap_anywhere().shrink().min_w(0.0)
}
