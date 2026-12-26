//! The copy of each session's event log held here, kept in step with the server's sequence numbers (`src/state/log.ts`).

use std::collections::BTreeMap;

use crate::protocol::Logged;

/// Events kept per session (older ones stay on the server).
pub const CLIENT_LOG_LIMIT: usize = 3000;
/// The logs of sessions no longer shown that are still held, the last ones closed.
pub const KEPT_CLOSED_LOGS: usize = 3;

/// The events of a session, as far as they have come.
#[derive(Debug, Default)]
pub struct Log {
    events: Vec<Logged>,
    /// the log asked for has arrived once: until then it is empty because unknown
    loaded: bool,
    /// a part is missing and was asked for: the answer holds what comes live meanwhile
    asked: bool,
}

/// What a live event was to a log.
pub(super) enum Live {
    Added,
    Seen,
    /// some were missed: the log is to be asked from after this one
    Missed(u64),
}

impl Log {
    /// A log just asked for, from its start.
    pub(super) fn asked() -> Self {
        Self { asked: true, ..Self::default() }
    }

    pub fn events(&self) -> &[Logged] {
        &self.events
    }

    pub fn last_seq(&self) -> u64 {
        self.events.last().map_or(0, |logged| logged.seq)
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// An answer is on its way, or no longer is (the connection went with it).
    pub(super) fn wait(&mut self, asked: bool) {
        self.asked = asked;
    }

    /// The answer of the server: the events the log does not have yet, in order.
    pub(super) fn merge(&mut self, incoming: &[Logged]) {
        let last = self.last_seq();
        let mut fresh: Vec<Logged> = incoming.iter().filter(|logged| logged.seq > last).cloned().collect();
        fresh.sort_by_key(|logged| logged.seq);
        self.events.append(&mut fresh);
        self.bound();
        (self.loaded, self.asked) = (true, false);
    }

    /// A live event: added if it is the next one. A gap is told once, until the answer comes.
    pub(super) fn live(&mut self, logged: Logged) -> Live {
        let last = self.last_seq();
        if logged.seq <= last {
            return Live::Seen;
        }
        if logged.seq != last + 1 {
            if !self.loaded || self.asked {
                return Live::Seen;
            }
            self.asked = true;
            return Live::Missed(last);
        }
        self.events.push(logged);
        self.bound();
        Live::Added
    }

    fn bound(&mut self) {
        let over = self.events.len().saturating_sub(CLIENT_LOG_LIMIT);
        self.events.drain(..over);
    }
}

/// The logs held: of the sessions shown, and of the last ones closed.
#[derive(Default)]
pub(super) struct Logs {
    logs: BTreeMap<String, Log>,
    /// those not shown, the last closed last
    closed: Vec<String>,
}

impl Logs {
    pub fn get(&self, session: &str) -> Option<&Log> {
        self.logs.get(session)
    }

    pub fn get_mut(&mut self, session: &str) -> Option<&mut Log> {
        self.logs.get_mut(session)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Log)> {
        self.logs.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut Log)> {
        self.logs.iter_mut()
    }

    /// Holds the logs of the sessions shown and of the last ones closed; gives those shown that are new, to be asked.
    pub fn keep<'a>(&mut self, shown: &'a [String]) -> Vec<&'a str> {
        self.closed.retain(|id| !shown.contains(id));
        for id in self.logs.keys() {
            if !shown.contains(id) && !self.closed.contains(id) {
                self.closed.push(id.clone());
            }
        }
        let over = self.closed.len().saturating_sub(KEPT_CLOSED_LOGS);
        for old in self.closed.drain(..over) {
            self.logs.remove(&old);
        }
        let new: Vec<&str> = shown.iter().map(String::as_str).filter(|id| !self.logs.contains_key(*id)).collect();
        for id in &new {
            self.logs.insert((*id).to_owned(), Log::asked());
        }
        new
    }

    /// Lets go of the logs of the sessions that are gone.
    pub fn retain(&mut self, keeps: impl Fn(&str) -> bool) {
        self.logs.retain(|id, _| keeps(id));
        self.closed.retain(|id| keeps(id));
    }
}
