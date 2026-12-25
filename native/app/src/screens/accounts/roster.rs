//! Accounts and agents in one list (`src/command/Roster.tsx`): rank, usage, who takes over. Part "Main: accounts in one
//! list, who takes over" fills it.

use rune::{Cx, El, el};

use crate::Atrium;

/// The list, one row for each account and agent, in the order they take over.
pub fn list(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}
