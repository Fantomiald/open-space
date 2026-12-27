//! The messages still being written, shown as they grow until they arrive whole (`src/state/partials.ts`).

use std::collections::BTreeMap;

use crate::protocol::{Event, SessionState};

/// By session id, then by who writes ("chef" or a sub-agent id): the text so far.
#[derive(Default)]
pub(super) struct Partials(BTreeMap<String, BTreeMap<String, String>>);

/// True when no message can still be on its way: the turn ended, stopped or waits for the user.
fn writing_stops(event: &Event) -> bool {
    match event {
        Event::End { .. } | Event::Error { .. } | Event::Start { .. } => true,
        Event::State { state, .. } => !matches!(state, SessionState::Work | SessionState::Starting),
        _ => false,
    }
}

impl Partials {
    pub fn get(&self, session: &str, who: &str) -> Option<&str> {
        self.0.get(session)?.get(who).map(String::as_str)
    }

    pub fn put(&mut self, session: &str, who: &str, text: &str) {
        self.0.entry(session.to_owned()).or_default().insert(who.to_owned(), text.to_owned());
    }

    /// What an event of the log leaves of them: the whole message replaces its draft, and a turn that stops leaves
    /// none. True when something changed.
    pub fn after(&mut self, session: &str, event: &Event) -> bool {
        let Some(drafts) = self.0.get_mut(session) else { return false };
        if let Event::Say { who, .. } = event
            && drafts.remove(who).is_some()
        {
            if drafts.is_empty() {
                self.0.remove(session);
            }
            return true;
        }
        writing_stops(event) && self.0.remove(session).is_some()
    }

    /// Drops those of the sessions not kept, and gives their ids.
    pub fn retain(&mut self, keeps: impl Fn(&str) -> bool) -> Vec<String> {
        let gone: Vec<String> = self.0.keys().filter(|id| !keeps(id)).cloned().collect();
        for id in &gone {
            self.0.remove(id);
        }
        gone
    }
}
