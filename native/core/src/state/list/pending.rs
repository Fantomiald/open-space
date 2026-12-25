//! What the sessions leave pending, for the Status panel (src/state/pending.ts): what each agent said (set_pending),
//! then what git says of its folder (files not committed, commits not pushed).

use std::collections::HashSet;

use super::text_key;
use crate::protocol::SessionState::Closed;
use crate::protocol::{GitPending, PendingItem, Session};
use crate::state::store::machines::place_of;
use crate::words::t;

/// A session with something pending: what it said, oldest first, and `git`, what git says of its folder in a few words.
#[derive(Debug)]
pub struct PendingEntry<'a> {
    pub session: &'a Session,
    pub items: Vec<&'a PendingItem>,
    pub git: Option<String>,
}

pub fn git_summary(git: &GitPending) -> Option<String> {
    let words = &t().session.pending;
    let dirty = (git.dirty > 0).then(|| (words.dirty)(git.dirty as f64));
    let unpushed = (git.unpushed > 0).then(|| if git.no_upstream { words.never_pushed.to_owned() } else { (words.unpushed)(git.unpushed as f64) });
    let parts: Vec<String> = [dirty, unpushed].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn items(session: &Session) -> &[PendingItem] {
    session.pending.as_deref().unwrap_or_default()
}

/// Every open session with something pending: the one that has waited longest first, the sessions where only git has
/// something to say after them. What git says of a folder comes once, with the first of its sessions.
pub fn pending_entries<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Vec<PendingEntry<'a>> {
    let oldest = |session: &Session| items(session).first().map_or(f64::INFINITY, |item| item.since);
    let mut open: Vec<&Session> = sessions.into_iter().filter(|session| session.state != Closed && (!items(session).is_empty() || session.git.is_some())).collect();
    open.sort_by(|a, b| oldest(a).total_cmp(&oldest(b)).then_with(|| text_key(&a.name, false).cmp(&text_key(&b.name, false))));
    let mut told = HashSet::new();
    open.into_iter()
        .filter_map(|session| {
            let git = session.git.as_ref().filter(|_| told.insert(place_of(session.machine.as_deref(), &session.cwd))).and_then(git_summary);
            let mut items: Vec<&PendingItem> = items(session).iter().collect();
            items.sort_by(|a, b| a.since.total_cmp(&b.since));
            (!items.is_empty() || git.is_some()).then_some(PendingEntry { session, items, git })
        })
        .collect()
}
