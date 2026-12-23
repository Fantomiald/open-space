//! The conversation of each session shown, as rows made from its events.

pub mod cache;
pub mod commands;
pub mod composer;
pub mod dictation;
pub mod diff;
pub mod hints;
pub mod questions;
pub mod search;

use std::collections::HashMap;

use super::Effects;
use super::store::{Log, MAIN, Store};
use crate::protocol::{Event, Message};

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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the rows of this session from this one on were added or changed
    Rows(String, usize),
}

#[derive(Default)]
struct Thread {
    rows: Vec<Row>,
    /// up to which event of the log the rows were made
    read: u64,
}

#[derive(Default)]
pub struct Threads {
    threads: HashMap<String, Thread>,
}

impl Threads {
    pub fn rows(&self, session: &str) -> &[Row] {
        self.threads.get(session).map_or(&[], |thread| &thread.rows)
    }

    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}

    /// Reads what came into the logs, and drops the rows of the logs let go of.
    pub(super) fn follow(&mut self, store: &Store, effects: &mut Effects) {
        self.threads.retain(|id, _| store.log(id).is_some());
        for (id, log) in store.logs() {
            let thread = self.threads.entry(id.clone()).or_default();
            // many events change many rows: told as one, from the first of them
            if let Some(from) = thread.read(log) {
                effects.changed(Change::Rows(id.clone(), from));
            }
        }
    }
}

impl Thread {
    /// The first row the new events of `log` added or changed.
    fn read(&mut self, log: &Log) -> Option<usize> {
        let new = &log.events()[log.events().partition_point(|logged| logged.seq <= self.read)..];
        self.read = log.last_seq();
        new.iter().filter_map(|logged| self.add(&logged.ev)).min()
    }

    /// The row an event added or changed.
    fn add(&mut self, event: &Event) -> Option<usize> {
        match event {
            Event::Start { text, handoff: false, quiet: false, .. } => self.push(Row::User(text.clone())),
            Event::Say { who, text, .. } if who == MAIN => self.push(Row::Say(text.clone())),
            Event::Error { message } => self.push(Row::Error(message.clone())),
            Event::Act { who, id, tool, detail } if who == MAIN => {
                if let Some(Row::Actions { count, tool: last, detail: said, ids, .. }) = self.rows.last_mut() {
                    *count += 1;
                    last.clone_from(tool);
                    said.clone_from(detail);
                    ids.push(id.clone());
                    Some(self.rows.len() - 1)
                } else {
                    self.push(Row::Actions { count: 1, failed: 0, tool: tool.clone(), detail: detail.clone(), ids: vec![id.clone()] })
                }
            }
            Event::ActDone { id, ok: false, .. } => {
                let index = self.rows.iter().rposition(|row| matches!(row, Row::Actions { ids, .. } if ids.contains(id)))?;
                if let Row::Actions { failed, .. } = &mut self.rows[index] {
                    *failed += 1;
                }
                Some(index)
            }
            _ => None,
        }
    }

    fn push(&mut self, row: Row) -> Option<usize> {
        self.rows.push(row);
        Some(self.rows.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use crate::protocol::parse;
    use crate::state::{Change, Effects, Row, State, store, thread};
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

    fn rows(session: &str, from: usize) -> Change {
        Change::Thread(thread::Change::Rows(session.into(), from))
    }

    fn writing(session: &str) -> Change {
        Change::Store(store::Change::Writing(session.into()))
    }

    #[test]
    fn a_long_log_gives_its_rows_in_order() {
        let state = open(real_log(130));
        assert_eq!(state.rows("a").len(), 130 * 7);
        assert_eq!(state.rows("a")[0], Row::User("Please look at part 0".into()));
        assert_eq!(state.rows("a")[1], Row::Actions { count: 2, failed: 0, tool: "Bash".into(), detail: "npm test".into(), ids: vec!["t0_0_0".into(), "t0_0_1".into()] });
        assert_eq!(state.rows("a")[2], Row::Say("## Part 0.0".into()));
        assert_eq!(state.rows("a")[909], Row::Say("## Part 129.2".into()));
        assert_eq!(state.store.log("a").unwrap().last_seq(), 130 * 17);
    }

    #[test]
    fn a_failed_action_is_counted_on_its_row() {
        let mut state = open(vec![json!({ "k": "act", "who": "chef", "id": "1", "tool": "Read", "detail": "a.ts" }), say("between")]);
        let effects = live(&mut state, 3, json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false }));
        assert!(matches!(&state.rows("a")[0], Row::Actions { failed: 1, .. }));
        assert_eq!(effects.changes, vec![rows("a", 0)]);
    }

    #[test]
    fn a_sub_agent_adds_no_row() {
        let state = open(vec![json!({ "k": "say", "who": "task-1", "text": "inside" }), json!({ "k": "act", "who": "task-1", "id": "1", "tool": "Read", "detail": "a.ts" })]);
        assert!(state.rows("a").is_empty());
    }

    #[test]
    fn an_error_is_a_row() {
        let state = open(vec![json!({ "k": "error", "message": "it broke" })]);
        assert_eq!(state.rows("a"), [Row::Error("it broke".into())]);
    }

    #[test]
    fn partial_text_then_its_message_gives_one_row() {
        let mut state = open(vec![json!({ "k": "start", "text": "go" })]);
        assert_eq!(partial(&mut state, "Hel").changes, vec![writing("a")]);
        partial(&mut state, "Hello");
        assert_eq!(state.writing("a"), Some("Hello"));
        assert_eq!(live(&mut state, 2, say("Hello.")).changes, vec![writing("a"), rows("a", 1)]);
        assert_eq!(state.writing("a"), None);
        assert_eq!(state.rows("a"), [Row::User("go".into()), Row::Say("Hello.".into())]);
    }

    #[test]
    fn a_handoff_or_a_hidden_report_is_not_shown_as_the_users() {
        let mut state = open(vec![json!({ "k": "start", "text": "the thread so far", "handoff": true }), json!({ "k": "start", "text": "a report", "quiet": true })]);
        assert!(state.rows("a").is_empty());
        // the turn it starts still ends what was being written
        partial(&mut state, "Half a");
        live(&mut state, 3, json!({ "k": "start", "text": "again", "quiet": true }));
        assert_eq!(state.writing("a"), None);
    }
}
