//! Where the user left off in what does not show, by session, or by pipeline under its draft's key: for as long as the
//! app runs, and no longer than the session does (`src/state/left-off.ts`).

use std::collections::BTreeMap;

use crate::protocol::Message;
use crate::state::store::Store;

/// The key of what a pipeline's window keeps: that of its draft (`runDraft`, src/state/drafts.ts).
const RUN: &str = "run:";

/// What was picked so far in a session's questions: going to look at another one and back does not lose it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Begun {
    pub request: String,
    pub chosen: BTreeMap<String, Vec<String>>,
    pub other: BTreeMap<String, String>,
    pub step: usize,
}

/// Where a conversation was left (`src/state/thread-place.ts`), by its top message and not in pixels: what came
/// meanwhile does not move what the user was reading.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    /// the message at the top, `offset` its distance to the top of the thread
    pub entry: Option<String>,
    pub offset: f64,
    /// the pixels, without any message
    pub top: f64,
    /// at the end, where it follows what comes
    pub stuck: bool,
    pub sent_seen: Option<u64>,
    pub away_from: Option<u64>,
}

#[derive(Default)]
pub struct LeftOff {
    tools: BTreeMap<String, Vec<String>>,
    answers: BTreeMap<String, Begun>,
    places: BTreeMap<String, Place>,
}

impl LeftOff {
    /// The tools open in the panel of a session, the last one shown last.
    pub fn tools(&self, key: &str) -> &[String] {
        self.tools.get(key).map_or(&[], Vec::as_slice)
    }

    pub fn set_tools(&mut self, key: &str, tools: Vec<String>) {
        self.tools.insert(key.to_owned(), tools);
    }

    /// The tool is open in the panel of a session, in a tab of its own: the last one shown.
    pub fn open_tool(&mut self, key: &str, tool: &str) {
        let tools = self.tools.entry(key.to_owned()).or_default();
        tools.retain(|each| each != tool);
        tools.push(tool.to_owned());
    }

    /// Its tab is closed.
    pub fn close_tool(&mut self, key: &str, tool: &str) {
        if let Some(tools) = self.tools.get_mut(key) {
            tools.retain(|each| each != tool);
        }
    }

    pub fn answers(&self, session: &str) -> Option<&Begun> {
        self.answers.get(session)
    }

    pub fn begin_answers(&mut self, session: &str, begun: Begun) {
        self.answers.insert(session.to_owned(), begun);
    }

    /// The answers to a request were sent, or it was declined.
    pub fn forget_answers(&mut self, session: &str, request: &str) {
        if self.answers.get(session).is_some_and(|begun| begun.request == request) {
            self.answers.remove(session);
        }
    }

    pub fn place(&self, key: &str) -> Option<&Place> {
        self.places.get(key)
    }

    pub fn leave_place(&mut self, key: &str, place: Place) {
        self.places.insert(key.to_owned(), place);
    }

    /// Forgets the sessions and the runs that are gone. The store has heard `message`.
    pub(super) fn hear(&mut self, message: &Message, store: &Store) {
        match message {
            Message::Teams { state } => self.keep_only(|key| key.strip_prefix(RUN).is_none_or(|run| state.runs.iter().any(|each| each.id == run))),
            Message::Hello { .. } | Message::Forgotten { .. } | Message::Machine { .. } | Message::Machines { .. } => {
                self.keep_only(|key| key.starts_with(RUN) || store.holds(key))
            }
            _ => {}
        }
    }

    fn keep_only(&mut self, stays: impl Fn(&str) -> bool) {
        self.tools.retain(|key, _| stays(key));
        self.answers.retain(|key, _| stays(key));
        self.places.retain(|key, _| stays(key));
    }
}

#[cfg(test)]
mod tests;
