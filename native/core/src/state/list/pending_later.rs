//! The sessions whose leftovers the user put off for later (src/state/pending-later.ts): such a session waits with the
//! ready ones until its lines, or what git says of its folder, change. Remembered between two starts, under
//! `pendingLater`, in the words the page writes: what was put off before an update stays put off.

use std::collections::BTreeMap;

use super::{Change, List};
use crate::protocol::Session;
use crate::state::Effects;

/// What a session leaves behind (its pending lines, what git says of its folder), as one key.
fn lines_key(session: &Session) -> String {
    let ids: Vec<&str> = session.pending.iter().flatten().map(|item| item.id.as_str()).collect();
    serde_json::to_string(&(ids, &session.git)).unwrap_or_default()
}

impl List {
    pub fn put_off(&mut self, session: &Session, effects: &mut Effects) {
        let key = lines_key(session);
        if self.later.insert(session.id.clone(), key.clone()) != Some(key) {
            effects.changed(Change::PutOff);
        }
    }

    /// Whether the user put off what this session leaves behind, and it has not changed since.
    pub fn is_put_off(&self, session: &Session) -> bool {
        self.later.get(&session.id) == Some(&lines_key(session))
    }

    /// What was put off, by session: to be remembered.
    pub fn later(&self) -> &BTreeMap<String, String> {
        &self.later
    }

    /// What was remembered at the last start.
    pub fn restore(&mut self, later: BTreeMap<String, String>) {
        self.later = later;
    }
}
