//! What the server said: the sessions, one conversation as rows, and the mods. No user interface here.

use serde::Deserialize;
use serde_json::{Map, Value};

/// A session, with what every part reads; the rest of what the server says of it is in `rest`.
#[derive(Debug, Clone, Deserialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub title: Option<String>,
    pub state: String,
    #[serde(default)]
    pub resting: bool,
    #[allow(dead_code)] // what the list sorts and filters by is in it
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)] // the panel only names the mod so far
pub struct Mod {
    pub id: String,
    pub name: String,
    /// where its page is served, the key that lets a page without a cookie in included: never printed
    pub url: String,
    /// changes with its files: load the page again
    pub version: u64,
}

/// One row of the conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    User(String),
    /// Markdown
    Say(String),
    /// a run of consecutive tool calls; `tool` and `detail` are the last one's
    Actions {
        count: usize,
        failed: usize,
        tool: String,
        detail: String,
        ids: Vec<String>,
    },
    Error(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case")]
pub enum Event {
    Start {
        text: String,
        /// the thread handed to another provider, not the user's words
        #[serde(default)]
        handoff: bool,
        /// an external agent's report, shown otherwise
        #[serde(default)]
        quiet: bool,
    },
    Say {
        who: String,
        text: String,
    },
    Act {
        who: String,
        id: String,
        tool: String,
        detail: String,
    },
    ActDone {
        id: String,
        ok: bool,
    },
    Error {
        message: String,
    },
    End {},
    State {
        state: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct Logged {
    pub seq: u64,
    pub ev: Event,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Message {
    Hello {
        sessions: Vec<Session>,
        #[serde(default)]
        mods: Vec<Mod>,
    },
    Session {
        session: Session,
    },
    Forgotten {
        session_id: String,
    },
    Ev {
        session_id: String,
        seq: u64,
        ev: Event,
    },
    Log {
        session_id: String,
        events: Vec<Logged>,
    },
    Partial {
        session_id: String,
        who: String,
        text: String,
    },
    Mods {
        mods: Vec<Mod>,
    },
    #[serde(other)]
    Unknown,
}

/// A message of the server; None when it is not one, or one of a shape not read here.
pub fn parse(text: &str) -> Option<Message> {
    serde_json::from_str(text).ok()
}

/// What a message changed, for the views to redraw no more than that.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// the server is gone, or back
    Server,
    /// sessions added or removed, or all of them sent again
    Sessions,
    /// one session changed
    Session(String),
    /// another conversation is shown: every row is new
    Opened,
    /// the rows from this one on were added or changed
    Rows(usize),
    /// the text being written changed
    Writing,
    Mods,
}

#[derive(Debug, Default, PartialEq)]
pub struct Effects {
    pub changes: Vec<Change>,
    /// the log to ask the server for: the session, after which seq
    pub ask: Option<(String, u64)>,
}

/// The agent whose messages make the conversation; a sub-agent's are not shown.
const MAIN: &str = "chef";

#[derive(Default)]
pub struct State {
    sessions: Vec<Session>,
    mods: Vec<Mod>,
    opened: Option<String>,
    rows: Vec<Row>,
    writing: Option<String>,
    last_seq: u64,
    /// the log asked for has arrived: what comes live can follow it
    loaded: bool,
    gone: bool,
}

impl State {
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    pub fn mods(&self) -> &[Mod] {
        &self.mods
    }

    /// The session whose conversation is shown.
    pub fn opened(&self) -> Option<&str> {
        self.opened.as_deref()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The text of the message being written, until its `say` replaces it.
    pub fn writing(&self) -> Option<&str> {
        self.writing.as_deref()
    }

    pub fn gone(&self) -> bool {
        self.gone
    }

    /// Shows the conversation of a session.
    pub fn open(&mut self, id: &str) -> Effects {
        if self.opened() == Some(id) {
            return Effects::default();
        }
        self.clear();
        self.opened = Some(id.to_owned());
        Effects { changes: vec![Change::Opened], ask: Some((id.to_owned(), 0)) }
    }

    /// The connection is lost.
    pub fn lost(&mut self) -> Effects {
        self.loaded = false;
        let mut changes = vec![];
        if !std::mem::replace(&mut self.gone, true) {
            changes.push(Change::Server);
        }
        if self.writing.take().is_some() {
            changes.push(Change::Writing);
        }
        Effects { changes, ask: None }
    }

    pub fn apply(&mut self, message: Message) -> Effects {
        let mut effects = Effects::default();
        match message {
            Message::Hello { sessions, mods } => self.hello(sessions, mods, &mut effects),
            Message::Session { session } => match self.sessions.iter_mut().find(|known| known.id == session.id) {
                Some(known) => {
                    effects.changes.push(Change::Session(session.id.clone()));
                    *known = session;
                }
                None => {
                    self.sessions.push(session);
                    effects.changes.push(Change::Sessions);
                }
            },
            Message::Forgotten { session_id } => {
                self.sessions.retain(|session| session.id != session_id);
                effects.changes.push(Change::Sessions);
                if self.opened() == Some(&session_id) {
                    self.close(&mut effects);
                }
            }
            Message::Ev { session_id, seq, ev } if self.loaded && self.opened() == Some(&session_id) => {
                if seq > self.last_seq + 1 {
                    // some were missed: the log holds them, and this one
                    self.loaded = false;
                    effects.ask = Some((session_id, self.last_seq));
                } else {
                    self.add(Logged { seq, ev }, &mut effects.changes);
                }
            }
            Message::Log { session_id, events } if self.opened() == Some(&session_id) => {
                self.loaded = true;
                for event in events {
                    self.add(event, &mut effects.changes);
                }
                merge_rows(&mut effects.changes);
            }
            Message::Partial { session_id, who, text } if who == MAIN && self.opened() == Some(&session_id) => {
                self.writing = Some(text);
                effects.changes.push(Change::Writing);
            }
            Message::Mods { mods } => {
                self.mods = mods;
                effects.changes.push(Change::Mods);
            }
            Message::Ev { .. } | Message::Log { .. } | Message::Partial { .. } | Message::Unknown => {}
        }
        effects
    }

    /// The first message of a connection: everything is said again, the conversation is asked from where it stopped.
    fn hello(&mut self, sessions: Vec<Session>, mods: Vec<Mod>, effects: &mut Effects) {
        self.sessions = sessions;
        self.mods = mods;
        self.loaded = false;
        effects.changes.extend([Change::Sessions, Change::Mods]);
        if std::mem::take(&mut self.gone) {
            effects.changes.push(Change::Server);
        }
        if self.writing.take().is_some() {
            effects.changes.push(Change::Writing);
        }
        if let Some(id) = &self.opened {
            if self.sessions.iter().any(|session| &session.id == id) {
                effects.ask = Some((id.clone(), self.last_seq));
            } else {
                // removed while the server was gone
                self.close(effects);
            }
        } else if let Some(first) = self.sessions.iter().find(|session| !session.resting).map(|session| session.id.clone()) {
            let opened = self.open(&first);
            effects.changes.extend(opened.changes);
            effects.ask = opened.ask;
        }
    }

    /// Shows no conversation: the one shown is of a session that is gone.
    fn close(&mut self, effects: &mut Effects) {
        self.clear();
        self.opened = None;
        effects.changes.push(Change::Opened);
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.writing = None;
        self.last_seq = 0;
        self.loaded = false;
    }

    /// An event of the conversation, unless it is there already.
    fn add(&mut self, Logged { seq, ev }: Logged, changes: &mut Vec<Change>) {
        if seq <= self.last_seq {
            return;
        }
        self.last_seq = seq;
        let stops = match &ev {
            Event::Start { .. } | Event::End {} | Event::Error { .. } => true,
            Event::State { state } => state != "work" && state != "starting",
            Event::Say { who, .. } => who == MAIN,
            _ => false,
        };
        match ev {
            Event::Start { text, handoff: false, quiet: false } => self.push(Row::User(text), changes),
            Event::Say { who, text } if who == MAIN => self.push(Row::Say(text), changes),
            Event::Error { message } => self.push(Row::Error(message), changes),
            Event::Act { who, id, tool, detail } if who == MAIN => {
                if let Some(Row::Actions { count, tool: last, detail: said, ids, .. }) = self.rows.last_mut() {
                    *count += 1;
                    *last = tool;
                    *said = detail;
                    ids.push(id);
                    changes.push(Change::Rows(self.rows.len() - 1));
                } else {
                    self.push(Row::Actions { count: 1, failed: 0, tool, detail, ids: vec![id] }, changes);
                }
            }
            Event::ActDone { id, ok: false } => {
                let row = self.rows.iter().rposition(|row| matches!(row, Row::Actions { ids, .. } if ids.contains(&id)));
                if let Some(index) = row
                    && let Row::Actions { failed, .. } = &mut self.rows[index]
                {
                    *failed += 1;
                    changes.push(Change::Rows(index));
                }
            }
            _ => {}
        }
        if stops && self.writing.take().is_some() {
            changes.push(Change::Writing);
        }
    }

    fn push(&mut self, row: Row, changes: &mut Vec<Change>) {
        changes.push(Change::Rows(self.rows.len()));
        self.rows.push(row);
    }
}

/// A log changes many rows: told as one, from the first of them.
fn merge_rows(changes: &mut Vec<Change>) {
    let first = changes
        .iter()
        .filter_map(|change| match change {
            Change::Rows(from) => Some(*from),
            _ => None,
        })
        .min();
    if let Some(first) = first {
        changes.retain(|change| !matches!(change, Change::Rows(_)));
        changes.insert(0, Change::Rows(first));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn said(state: &mut State, message: Value) -> Effects {
        state.apply(parse(&message.to_string()).expect("a message"))
    }

    fn session(id: &str) -> Value {
        json!({ "id": id, "name": id.to_uppercase(), "title": "Work", "state": "wait", "cwd": "/w", "stateSince": 5 })
    }

    /// A window on two sessions, "a" open with its log received up to `events`.
    fn open(events: Vec<Value>) -> State {
        let mut state = State::default();
        said(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        state.open("a");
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

    /// The shape of the made up data of scripts/bench: turns of three parts, each two tool calls then a message.
    fn real_log(turns: usize) -> Vec<Value> {
        let mut log = vec![];
        for turn in 0..turns {
            log.push(json!({ "k": "start", "text": format!("Please look at part {turn}") }));
            for part in 0..3 {
                for call in 0..2 {
                    let id = format!("t{turn}_{part}_{call}");
                    log.push(json!({ "k": "act", "who": "chef", "id": id, "tool": "Bash", "detail": "npm test" }));
                    log.push(json!({ "k": "act_done", "who": "chef", "id": id, "ok": true, "output": { "text": "ok", "total": 1 } }));
                }
                log.push(say(&format!("## Part {turn}.{part}")));
            }
            log.push(json!({ "k": "end", "ok": true, "text": "Done.", "ms": 4000 }));
        }
        log
    }

    #[test]
    fn a_long_log_gives_its_rows_in_order() {
        let state = open(real_log(130));
        assert_eq!(state.rows().len(), 130 * 7);
        assert_eq!(state.rows()[0], Row::User("Please look at part 0".into()));
        assert_eq!(state.rows()[1], Row::Actions { count: 2, failed: 0, tool: "Bash".into(), detail: "npm test".into(), ids: vec!["t0_0_0".into(), "t0_0_1".into()] });
        assert_eq!(state.rows()[2], Row::Say("## Part 0.0".into()));
        assert_eq!(state.rows()[909], Row::Say("## Part 129.2".into()));
        assert_eq!(state.last_seq, 130 * 17);
    }

    #[test]
    fn a_failed_action_is_counted_on_its_row() {
        let mut state = open(vec![json!({ "k": "act", "who": "chef", "id": "1", "tool": "Read", "detail": "a.ts" }), say("between")]);
        let effects = live(&mut state, 3, json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false }));
        assert!(matches!(&state.rows()[0], Row::Actions { failed: 1, .. }));
        assert_eq!(effects.changes, vec![Change::Rows(0)]);
    }

    #[test]
    fn a_sub_agent_adds_no_row() {
        let state = open(vec![json!({ "k": "say", "who": "task-1", "text": "inside" }), json!({ "k": "act", "who": "task-1", "id": "1", "tool": "Read", "detail": "a.ts" })]);
        assert!(state.rows().is_empty());
    }

    #[test]
    fn an_error_is_a_row() {
        let state = open(vec![json!({ "k": "error", "message": "it broke" })]);
        assert_eq!(state.rows(), [Row::Error("it broke".into())]);
    }

    #[test]
    fn partial_text_then_its_message_gives_one_row() {
        let mut state = open(vec![json!({ "k": "start", "text": "go" })]);
        assert_eq!(partial(&mut state, "Hel").changes, vec![Change::Writing]);
        partial(&mut state, "Hello");
        assert_eq!(state.writing(), Some("Hello"));
        assert_eq!(live(&mut state, 2, say("Hello.")).changes, vec![Change::Rows(1), Change::Writing]);
        assert_eq!(state.writing(), None);
        assert_eq!(state.rows(), [Row::User("go".into()), Row::Say("Hello.".into())]);
    }

    #[test]
    fn a_turn_that_stops_leaves_no_partial_text() {
        let mut state = open(vec![]);
        partial(&mut state, "Half a");
        live(&mut state, 1, json!({ "k": "state", "state": "work" }));
        assert_eq!(state.writing(), Some("Half a"));
        live(&mut state, 2, json!({ "k": "state", "state": "wait" }));
        assert_eq!(state.writing(), None);
    }

    #[test]
    fn partial_text_of_another_session_is_ignored() {
        let mut state = open(vec![]);
        said(&mut state, json!({ "t": "partial", "sessionId": "b", "who": "chef", "text": "elsewhere" }));
        assert_eq!(state.writing(), None);
    }

    #[test]
    fn a_seq_seen_twice_adds_nothing() {
        let mut state = open(vec![say("one")]);
        assert_eq!(live(&mut state, 1, say("one")), Effects::default());
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": say("one") }], "truncated": false }));
        assert_eq!(state.rows().len(), 1);
    }

    #[test]
    fn a_jump_in_seq_asks_the_log_again() {
        let mut state = open(vec![say("one")]);
        assert_eq!(live(&mut state, 4, say("four")).ask, Some(("a".into(), 1)));
        // until it answers, what comes live is in it
        assert_eq!(live(&mut state, 5, say("five")), Effects::default());
        assert_eq!(state.rows().len(), 1);
        let events = json!([{ "seq": 4, "at": 0, "ev": say("four") }, { "seq": 5, "at": 0, "ev": say("five") }]);
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": true }));
        assert_eq!(state.rows().len(), 3);
    }

    #[test]
    fn a_live_event_before_the_log_does_not_hide_it() {
        let mut state = State::default();
        assert_eq!(said(&mut state, json!({ "t": "hello", "sessions": [session("a")] })).ask, Some(("a".into(), 0)));
        live(&mut state, 2, say("two"));
        let events = json!([{ "seq": 1, "at": 0, "ev": say("one") }, { "seq": 2, "at": 0, "ev": say("two") }]);
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": events, "truncated": false }));
        assert_eq!(state.rows(), [Row::Say("one".into()), Row::Say("two".into())]);
    }

    #[test]
    fn coming_back_asks_what_came_after_the_last_seq() {
        let mut state = open(vec![say("one"), say("two")]);
        partial(&mut state, "lost");
        assert_eq!(state.lost().changes, vec![Change::Server, Change::Writing]);
        assert!(state.gone());
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("a")] }));
        assert_eq!(effects.ask, Some(("a".into(), 2)));
        assert!(!state.gone());
        assert_eq!(state.writing(), None);
        assert_eq!(state.rows().len(), 2);
    }

    #[test]
    fn a_session_removed_while_the_server_was_gone_is_no_longer_shown() {
        let mut state = open(vec![say("one")]);
        state.lost();
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [session("b")] }));
        assert!(effects.changes.contains(&Change::Opened));
        assert_eq!(effects.ask, None);
        assert_eq!(state.opened(), None);
        assert!(state.rows().is_empty());
    }

    #[test]
    fn a_handoff_or_a_hidden_report_is_not_shown_as_the_users() {
        let mut state = open(vec![json!({ "k": "start", "text": "the thread so far", "handoff": true }), json!({ "k": "start", "text": "a report", "quiet": true })]);
        assert!(state.rows().is_empty());
        // the turn it starts still ends what was being written
        partial(&mut state, "Half a");
        live(&mut state, 3, json!({ "k": "start", "text": "again", "quiet": true }));
        assert_eq!(state.writing(), None);
    }

    #[test]
    fn another_conversation_starts_from_nothing() {
        let mut state = open(vec![say("one")]);
        let effects = state.open("b");
        assert_eq!((effects.changes, effects.ask), (vec![Change::Opened], Some(("b".into(), 0))));
        assert!(state.rows().is_empty());
        // a late log of the one left behind
        said(&mut state, json!({ "t": "log", "sessionId": "a", "events": [{ "seq": 1, "at": 0, "ev": say("one") }] }));
        assert!(state.rows().is_empty());
        assert_eq!(state.open("b"), Effects::default());
    }

    #[test]
    fn a_session_is_added_updated_and_forgotten() {
        let mut state = open(vec![say("one")]);
        let mut renamed = session("b");
        renamed["name"] = "Renamed".into();
        assert_eq!(said(&mut state, json!({ "t": "session", "session": renamed })).changes, vec![Change::Session("b".into())]);
        assert_eq!(state.sessions()[1].name, "Renamed");
        // what the list sorts and filters by stays readable
        assert_eq!(state.sessions()[1].rest["stateSince"], 5);
        assert_eq!(said(&mut state, json!({ "t": "session", "session": session("c") })).changes, vec![Change::Sessions]);
        assert_eq!(state.sessions().len(), 3);
        assert_eq!(said(&mut state, json!({ "t": "forgotten", "sessionId": "a" })).changes, vec![Change::Sessions, Change::Opened]);
        assert_eq!(state.opened(), None);
        assert!(state.rows().is_empty());
    }

    #[test]
    fn hello_and_mods_list_the_mods() {
        let mut state = State::default();
        let one = json!({ "id": "demo", "name": "Demo", "url": "http://demo.localhost:1/", "version": 3, "width": 300 });
        said(&mut state, json!({ "t": "hello", "sessions": [], "mods": [one] }));
        assert_eq!(state.mods()[0].url, "http://demo.localhost:1/");
        assert_eq!(said(&mut state, json!({ "t": "mods", "mods": [] })).changes, vec![Change::Mods]);
        assert!(state.mods().is_empty());
    }

    #[test]
    fn what_is_not_known_is_ignored() {
        let mut state = open(vec![]);
        assert!(parse("not json").is_none());
        assert_eq!(said(&mut state, json!({ "t": "quota", "quota": null })), Effects::default());
        assert_eq!(live(&mut state, 1, json!({ "k": "artifact", "title": "x" })), Effects::default());
        assert_eq!(state.last_seq, 1);
        assert!(state.rows().is_empty());
    }

    #[test]
    fn the_first_hello_opens_the_first_session_not_at_rest() {
        let mut state = State::default();
        let mut resting = session("r");
        resting["resting"] = true.into();
        let effects = said(&mut state, json!({ "t": "hello", "sessions": [resting, session("a")] }));
        assert_eq!(effects.ask, Some(("a".into(), 0)));
        assert_eq!(state.opened(), Some("a"));
        assert!(effects.changes.contains(&Change::Opened));
    }
}
