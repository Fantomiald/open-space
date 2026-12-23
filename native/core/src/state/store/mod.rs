//! What the server said of the sessions and the mods, and the log of each session shown.

use std::collections::HashMap;

use serde_json::json;

use super::Effects;
use crate::protocol::{Event, Logged, Message, Mod, Session, SessionState};

/// The agent whose messages make the conversation; a sub-agent's are not shown.
pub(super) const MAIN: &str = "chef";

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// the server is gone, or back
    Server,
    /// sessions added or removed, or all of them sent again
    Sessions,
    /// one session changed
    Session(String),
    /// the text being written in this session changed
    Writing(String),
    Mods,
}

/// The events of a session shown, as far as they have come.
#[derive(Debug, Default)]
pub struct Log {
    events: Vec<Logged>,
    writing: Option<String>,
    last_seq: u64,
    /// the log asked for has arrived: what comes live can follow it
    loaded: bool,
}

impl Log {
    pub fn events(&self) -> &[Logged] {
        &self.events
    }

    pub fn writing(&self) -> Option<&str> {
        self.writing.as_deref()
    }

    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// An event of the conversation, unless it is there already.
    fn add(&mut self, session: &str, logged: Logged, effects: &mut Effects) {
        if logged.seq <= self.last_seq {
            return;
        }
        self.last_seq = logged.seq;
        let stops = match &logged.ev {
            Event::Start { .. } | Event::End { .. } | Event::Error { .. } => true,
            Event::State { state, .. } => !matches!(state, SessionState::Work | SessionState::Starting),
            Event::Say { who, .. } => who == MAIN,
            _ => false,
        };
        self.events.push(logged);
        if stops {
            self.stop_writing(session, effects);
        }
    }

    fn stop_writing(&mut self, session: &str, effects: &mut Effects) {
        if self.writing.take().is_some() {
            effects.changed(Change::Writing(session.to_owned()));
        }
    }
}

/// Asks the server for what a log is missing.
fn ask(session: &str, after: u64, effects: &mut Effects) {
    effects.send.push(json!({ "t": "log", "sessionId": session, "after": after }));
}

#[derive(Default)]
pub struct Store {
    sessions: Vec<Session>,
    mods: Vec<Mod>,
    logs: HashMap<String, Log>,
    gone: bool,
}

impl Store {
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn mods(&self) -> &[Mod] {
        &self.mods
    }

    /// The log of a session shown.
    pub fn log(&self, session: &str) -> Option<&Log> {
        self.logs.get(session)
    }

    pub fn gone(&self) -> bool {
        self.gone
    }

    pub(super) fn logs(&self) -> impl Iterator<Item = (&String, &Log)> {
        self.logs.iter()
    }

    /// Holds the logs of the sessions shown and no other: a new one is asked from its start.
    pub(super) fn keep(&mut self, shown: &[String], effects: &mut Effects) {
        self.logs.retain(|id, _| shown.contains(id));
        for id in shown {
            if !self.logs.contains_key(id) {
                self.logs.insert(id.clone(), Log::default());
                ask(id, 0, effects);
            }
        }
    }

    pub(super) fn lost(&mut self, effects: &mut Effects) {
        if !std::mem::replace(&mut self.gone, true) {
            effects.changed(Change::Server);
        }
        for (id, log) in &mut self.logs {
            log.loaded = false;
            log.stop_writing(id, effects);
        }
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { sessions, mods, .. } => self.hello(sessions, mods, effects),
            Message::Session { session } => match self.sessions.iter_mut().find(|known| known.id == session.id) {
                Some(known) => {
                    *known = (**session).clone();
                    effects.changed(Change::Session(session.id.clone()));
                }
                None => {
                    self.sessions.push((**session).clone());
                    effects.changed(Change::Sessions);
                }
            },
            Message::Forgotten { session_id } => {
                self.sessions.retain(|session| &session.id != session_id);
                effects.changed(Change::Sessions);
            }
            Message::Ev { session_id, seq, at, ev } => {
                let Some(log) = self.logs.get_mut(session_id).filter(|log| log.loaded) else { return };
                if *seq > log.last_seq + 1 {
                    // some were missed: the log holds them, and this one
                    log.loaded = false;
                    ask(session_id, log.last_seq, effects);
                } else {
                    log.add(session_id, Logged { seq: *seq, at: *at, ev: ev.clone() }, effects);
                }
            }
            Message::Log { session_id, events, .. } => {
                let Some(log) = self.logs.get_mut(session_id) else { return };
                log.loaded = true;
                for event in events {
                    log.add(session_id, event.clone(), effects);
                }
            }
            Message::Partial { session_id, who, text } if who == MAIN => {
                let Some(log) = self.logs.get_mut(session_id) else { return };
                log.writing = Some(text.clone());
                effects.changed(Change::Writing(session_id.clone()));
            }
            Message::Mods { mods } => {
                self.mods.clone_from(mods);
                effects.changed(Change::Mods);
            }
            _ => {}
        }
    }

    /// The first message of a connection: everything is said again, each log is asked from where it stopped.
    fn hello(&mut self, sessions: &[Session], mods: &[Mod], effects: &mut Effects) {
        self.sessions = sessions.to_vec();
        self.mods = mods.to_vec();
        effects.changed(Change::Sessions);
        effects.changed(Change::Mods);
        if std::mem::take(&mut self.gone) {
            effects.changed(Change::Server);
        }
        for (id, log) in &mut self.logs {
            log.loaded = false;
            log.stop_writing(id, effects);
            // one removed while the server was gone is let go of by `keep`
            if self.sessions.iter().any(|session| &session.id == id) {
                ask(id, log.last_seq, effects);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::protocol::parse;
    use crate::state::{Change, Effects, Row, State, desk, store};
    use serde_json::{Value, json};

    fn said(state: &mut State, message: Value) -> Effects {
        state.hear(&parse(&message.to_string()).expect("a message"))
    }

    fn session(id: &str) -> Value {
        json!({ "id": id, "name": id.to_uppercase(), "title": "Work", "state": "wait", "cwd": "/w", "stateSince": 5 })
    }

    /// A window on two sessions, "a" open with its log received up to `events`.
    fn open(events: Vec<Value>) -> State {
        let mut state = State::default();
        said(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        state.show("a");
        let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "at": 0, "ev": ev })).collect();
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": false }));
        state
    }

    fn live(state: &mut State, seq: u64, ev: Value) -> Effects {
        said(state, json!({ "t": "ev", "sessionId": "a", "seq": seq, "at": 0, "ev": ev }))
    }

    fn say(text: &str) -> Value {
        json!({ "k": "say", "who": "chef", "text": text })
    }

    fn partial(state: &mut State, text: &str) -> Effects {
        said(state, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": text }))
    }

    fn ask(session: &str, after: u64) -> Value {
        json!({ "t": "log", "sessionId": session, "after": after })
    }

    fn writing(session: &str) -> Change {
        Change::Store(store::Change::Writing(session.into()))
    }

    fn shown() -> Change {
        Change::Desk(desk::Change::Shown)
    }

    #[test]
    fn a_turn_that_stops_leaves_no_partial_text() {
        let mut state = open(vec![]);
        partial(&mut state, "Half a");
        live(&mut state, 1, json!({ "k": "state", "state": "work" }));
        assert_eq!(state.writing("a"), Some("Half a"));
        live(&mut state, 2, json!({ "k": "state", "state": "wait" }));
        assert_eq!(state.writing("a"), None);
    }

    #[test]
    fn partial_text_of_another_session_is_ignored() {
        let mut state = open(vec![]);
        said(&mut state, json!({ "t": "partial", "sessionId": "b", "who": "chef", "text": "elsewhere" }));
        assert_eq!(state.writing("a"), None);
    }

    #[test]
    fn a_seq_seen_twice_adds_nothing() {
        let mut state = open(vec![say("one")]);
        assert_eq!(live(&mut state, 1, say("one")), Effects::default());
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": say("one") }], "truncated": false }));
        assert_eq!(state.rows("a").len(), 1);
    }

    #[test]
    fn a_jump_in_seq_asks_the_log_again() {
        let mut state = open(vec![say("one")]);
        assert_eq!(live(&mut state, 4, say("four")).send, [ask("a", 1)]);
        // until it answers, what comes live is in it
        assert_eq!(live(&mut state, 5, say("five")), Effects::default());
        assert_eq!(state.rows("a").len(), 1);
        let events = json!([{ "seq": 4, "at": 0, "ev": say("four") }, { "seq": 5, "at": 0, "ev": say("five") }]);
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": true }));
        assert_eq!(state.rows("a").len(), 3);
    }

    #[test]
    fn a_live_event_before_the_log_does_not_hide_it() {
        let mut state = State::default();
        assert_eq!(said(&mut state, json!({ "t": "hello", "sessions": [session("a")] })).send, [ask("a", 0)]);
        live(&mut state, 2, say("two"));
        let events = json!([{ "seq": 1, "at": 0, "ev": say("one") }, { "seq": 2, "at": 0, "ev": say("two") }]);
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": false }));
        assert_eq!(state.rows("a"), [Row::Say("one".into()), Row::Say("two".into())]);
    }

    #[test]
    fn coming_back_asks_what_came_after_the_last_seq() {
        let mut state = open(vec![say("one"), say("two")]);
        partial(&mut state, "lost");
        assert_eq!(state.lost().changes, vec![Change::Store(store::Change::Server), writing("a")]);
        assert!(state.gone());
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
        assert_eq!(effects.send, [ask("a", 2)]);
        assert!(!state.gone());
        assert_eq!(state.writing("a"), None);
        assert_eq!(state.rows("a").len(), 2);
    }

    #[test]
    fn a_session_removed_while_the_server_was_gone_is_no_longer_shown() {
        let mut state = open(vec![say("one")]);
        state.lost();
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("b")] }));
        assert!(effects.changes.contains(&shown()));
        assert_eq!(effects.send, Vec::<Value>::new());
        assert_eq!(state.opened(), None);
        assert!(state.rows("a").is_empty());
    }

    #[test]
    fn another_conversation_starts_from_nothing() {
        let mut state = open(vec![say("one")]);
        let effects = state.show("b");
        assert_eq!((effects.changes, effects.send), (vec![shown()], vec![ask("b", 0)]));
        assert!(state.rows("a").is_empty());
        // a late log of the one left behind
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": say("one") }] }));
        assert!(state.rows("a").is_empty());
        assert_eq!(state.show("b"), Effects::default());
    }

    #[test]
    fn a_session_is_added_updated_and_forgotten() {
        let mut state = open(vec![say("one")]);
        let mut renamed = session("b");
        renamed["name"] = "Renamed".into();
        assert_eq!(said(&mut state, json!({ "t": "session", "session": renamed })).changes, vec![Change::Store(store::Change::Session("b".into()))]);
        assert_eq!(state.sessions()[1].name, "Renamed");
        // and what the list sorts and filters by
        assert_eq!(state.sessions()[1].state_since, 5.0);
        assert_eq!(said(&mut state, json!({ "t": "session", "session": session("c") })).changes, vec![Change::Store(store::Change::Sessions)]);
        assert_eq!(state.sessions().len(), 3);
        assert_eq!(said(&mut state, json!({ "t": "forgotten", "sessionId": "a" })).changes, vec![Change::Store(store::Change::Sessions), shown()]);
        assert_eq!(state.opened(), None);
        assert!(state.rows("a").is_empty());
    }

    #[test]
    fn hello_and_mods_list_the_mods() {
        let mut state = State::default();
        let one = json!({ "id": "demo", "name": "Demo", "url": "http://demo.localhost:1/", "version": 3, "width": 300 });
        said(&mut state, json!({ "t": "hello", "sessions": [], "mods": [one] }));
        assert_eq!(*state.mods()[0].url, "http://demo.localhost:1/");
        assert_eq!(said(&mut state, json!({ "t": "mods", "mods": [] })).changes, vec![Change::Store(store::Change::Mods)]);
        assert!(state.mods().is_empty());
    }

    #[test]
    fn what_is_not_known_is_ignored() {
        let mut state = open(vec![]);
        assert!(parse("not json").is_none());
        assert_eq!(said(&mut state, json!({ "t": "quota", "quota": null })), Effects::default());
        assert_eq!(live(&mut state, 1, json!({ "k": "artifact", "title": "x" })), Effects::default());
        assert_eq!(state.store.log("a").unwrap().last_seq(), 1);
        assert!(state.rows("a").is_empty());
    }

    #[test]
    fn the_first_hello_opens_the_first_session_not_at_rest() {
        let mut state = State::default();
        let mut resting = session("r");
        resting["resting"] = true.into();
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [resting, session("a")] }));
        assert_eq!(effects.send, [ask("a", 0)]);
        assert_eq!(state.opened(), Some("a"));
        assert!(effects.changes.contains(&shown()));
    }
}
