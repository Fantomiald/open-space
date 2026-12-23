//! What the window shows of the sessions on a branch of their own (src/state/worktrees.ts).

use crate::protocol::Session;

/// Where a session's folder is for the user: the main checkout's folder for one in a worktree (made by Atrium or not),
/// not the worktree.
pub fn shown_folder(session: &Session) -> &str {
    session.worktree.as_ref().map(|worktree| worktree.home.as_str()).or(session.checkout.as_deref()).unwrap_or(&session.cwd)
}
