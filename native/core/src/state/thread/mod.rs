//! The conversation of each session shown: the items of its thread (`feed`) and the entries of the conversation, kept
//! up to date as events come; and the paths "@" was offered.

pub mod cache;
pub mod commands;
pub mod composer;
pub mod dictation;
pub mod diff;
pub mod elements;
pub mod feed;
pub mod hints;
pub mod path_mentions;
pub mod points;
pub mod questions;
pub mod quotes;
pub mod recall;
pub mod results;
pub mod search;

use std::collections::HashMap;

pub use feed::{Item, Kind, Row};

use super::Effects;
use super::store::log::CLIENT_LOG_LIMIT;
use super::store::{Log, Store};
use crate::protocol::{Event, Logged, Message, PlanItem};
use crate::rules::cuts::visible_events;
use feed::Feed;
use path_mentions::Paths;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the items of this session changed: its conversation's entries from this one on, those of its agents' tabs
    Rows(String, usize),
    /// the plan of this session
    Plan(String),
    /// the paths "@" offers
    Paths,
    /// what is quoted in this field
    Quotes(String),
}

/// How far behind the log a thread may fall before it lets go of what the log dropped: not at every event, since
/// every entry moves when it does.
const BEHIND: u64 = CLIENT_LOG_LIMIT as u64 / 4;

#[derive(Default)]
struct Thread {
    feed: Feed,
    rows: Vec<Row>,
    /// up to which event of the log the items were made
    read: u64,
    /// the first event they were made from
    oldest: u64,
}

#[derive(Default)]
pub struct Threads {
    threads: HashMap<String, Thread>,
    /// each tool call on its own (`Preferences.detailedActions`)
    detailed: bool,
    pub(super) paths: Paths,
    pub quotes: quotes::Quotes,
}

impl Threads {
    /// The entries of a session's conversation; each one's items are places in [`Self::items`].
    pub fn rows(&self, session: &str) -> &[Row] {
        self.threads.get(session).map_or(&[], |thread| &thread.rows)
    }

    pub fn items(&self, session: &str) -> &[Item] {
        self.threads.get(session).map_or(&[], |thread| thread.feed.items())
    }

    pub fn plan(&self, session: &str) -> &[PlanItem] {
        self.threads.get(session).map_or(&[], |thread| thread.feed.plan())
    }

    /// The answer to what "@" asked.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::Paths { id, query, paths, machine } = message
            && self.paths.heard(*id, query, paths, machine.as_deref())
        {
            effects.changed(Change::Paths);
        }
        self.quotes.hear(message, effects);
    }

    /// Reads what came into the logs, and drops the threads of the logs let go of.
    pub(super) fn follow(&mut self, store: &Store, effects: &mut Effects) {
        let detailed = store.preferences().and_then(|preferences| preferences.detailed_actions).unwrap_or(false);
        if detailed != self.detailed {
            self.detailed = detailed;
            for (id, thread) in &mut self.threads {
                thread.rows = feed::thread_of(thread.feed.items(), None, detailed);
                effects.changed(Change::Rows(id.clone(), 0));
            }
        }
        self.threads.retain(|id, _| store.log(id).is_some());
        for (id, log) in store.logs() {
            let thread = self.threads.entry(id.clone()).or_default();
            // many events change many entries: told as one, from the first of them
            let (from, planned) = thread.read(log, detailed);
            if let Some(from) = from {
                effects.changed(Change::Rows(id.clone(), from));
            }
            if planned {
                effects.changed(Change::Plan(id.clone()));
            }
        }
    }
}

impl Thread {
    fn read(&mut self, log: &Log, detailed: bool) -> (Option<usize>, bool) {
        self.take(log.events(), detailed)
    }

    /// The first entry the new events added or changed (none when they are not of the thread), and whether the plan
    /// changed.
    fn take(&mut self, events: &[Logged], detailed: bool) -> (Option<usize>, bool) {
        if self.read != 0 && events.first().is_some_and(|first| first.seq < self.oldest) {
            self.read = events.last().map_or(self.read, |last| last.seq);
            return self.again(events, detailed);
        }
        let new = &events[events.partition_point(|logged| logged.seq <= self.read)..];
        let (Some(first), Some(last)) = (events.first(), new.last()) else { return (None, false) };
        if self.read == 0 {
            self.oldest = first.seq;
        }
        self.read = last.seq;
        if new.iter().any(|logged| matches!(logged.ev, Event::Cut { .. } | Event::Uncut { .. })) {
            return self.again(events, detailed);
        }
        let mut planned = false;
        let mut from = new
            .iter()
            .filter_map(|logged| {
                planned |= matches!(logged.ev, Event::Plan { .. } | Event::Cleared {});
                self.feed.push(logged)
            })
            .min();
        if first.seq.saturating_sub(self.oldest) > BEHIND {
            self.feed.forget_before(first.seq);
            self.oldest = first.seq;
            from = Some(0);
        }
        (from.map(|from| feed::regroup(&mut self.rows, self.feed.items(), from, detailed)), planned)
    }

    /// Events left the thread or came back to it: it is made again from those it shows.
    fn again(&mut self, events: &[Logged], detailed: bool) -> (Option<usize>, bool) {
        let before = std::mem::take(&mut self.feed);
        for logged in visible_events(events).iter() {
            self.feed.push(logged);
        }
        self.oldest = events.first().map_or(0, |first| first.seq);
        self.rows = feed::thread_of(self.feed.items(), None, detailed);
        (Some(0), before.plan() != self.feed.plan())
    }
}

#[cfg(test)]
mod tests {
    use super::Thread;
    use crate::protocol::Logged;
    use crate::protocol::parse;
    use crate::state::thread::{Kind, Row};
    use crate::state::{Change, Effects, State, store, thread};
    use serde_json::{Value, json};
    use std::time::{Duration, Instant};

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

    /// Each entry of the conversation, said in a few words.
    fn entries(state: &State, session: &str) -> Vec<String> {
        let items = state.items(session);
        let text = |at: usize| match &items[at].kind {
            Kind::User { text, .. } => format!("user {text}"),
            Kind::Assistant { text, .. } => format!("say {text}"),
            Kind::Turn { .. } => "turn".into(),
            Kind::Notice(notice) => format!("notice {}", notice.text()),
            Kind::Peer { from, .. } => format!("peer {from}"),
            Kind::Tool(call) => format!("call {}", call.call_id),
            other => format!("{other:?}"),
        };
        let failed = |at: &usize| matches!(&items[*at].kind, Kind::Tool(call) if call.ok == Some(false));
        state
            .rows(session)
            .iter()
            .map(|row| match row {
                Row::Item(at) => text(*at),
                Row::Tools(calls) => format!("tools {} failed {}", calls.len(), calls.iter().filter(|at| failed(at)).count()),
                Row::Action(at) => format!("action {}", text(*at)),
                Row::Pictures(runs) => format!("pictures {}", runs.len()),
            })
            .collect()
    }

    #[test]
    fn a_long_log_gives_its_rows_in_order() {
        let state = open(real_log(130));
        let rows = entries(&state, "a");
        assert_eq!(rows.len(), 130 * 8);
        assert_eq!(rows[..4], ["user Please look at part 0", "tools 2 failed 0", "say ## Part 0.0", "tools 2 failed 0"]);
        assert_eq!(rows[1038..], ["say ## Part 129.2", "turn"]);
        assert_eq!(state.store.log("a").unwrap().last_seq(), 130 * 17);
    }

    #[test]
    fn a_failed_action_is_counted_on_its_row() {
        let mut state = open(vec![json!({ "k": "act", "who": "chef", "id": "1", "tool": "Read", "detail": "a.ts" }), say("between")]);
        let effects = live(&mut state, 3, json!({ "k": "act_done", "who": "chef", "id": "1", "ok": false }));
        assert_eq!(entries(&state, "a"), ["tools 1 failed 1", "say between"]);
        assert_eq!(effects.changes, vec![rows("a", 0)]);
    }

    #[test]
    fn only_the_entries_from_the_first_that_changed_are_told() {
        let call = |id: &str| json!({ "k": "act", "who": "chef", "id": id, "tool": "Read", "detail": "a.ts" });
        let mut state = open(vec![json!({ "k": "start", "text": "go" }), call("1")]);
        // the run grows: that entry, and none before it
        assert_eq!(live(&mut state, 3, call("2")).changes, vec![rows("a", 1)]);
        // a new entry after it: the run is as it was
        assert_eq!(live(&mut state, 4, say("done")).changes, vec![rows("a", 2)]);
        // nothing of the thread in it
        assert_eq!(live(&mut state, 5, json!({ "k": "init", "model": "m" })).changes, vec![]);
        // a message of another session heads the turn it started
        assert_eq!(live(&mut state, 6, json!({ "k": "peer", "from": "M", "text": "hi" })).changes, vec![rows("a", 1)]);
        assert_eq!(entries(&state, "a"), ["user go", "peer M", "tools 2 failed 0", "say done"]);
        assert_eq!(live(&mut state, 7, json!({ "k": "cleared" })).changes, vec![rows("a", 0), Change::Thread(thread::Change::Plan("a".into()))]);
        assert_eq!(state.rows("a").len(), 1);
    }

    #[test]
    fn a_plan_is_told_apart_from_the_entries() {
        let mut state = open(vec![json!({ "k": "start", "text": "go" })]);
        let effects = live(&mut state, 2, json!({ "k": "plan", "items": [{ "text": "a", "status": "pending" }] }));
        assert_eq!(effects.changes, vec![Change::Thread(thread::Change::Plan("a".into()))]);
        assert_eq!(state.thread.plan("a").len(), 1);
    }

    #[test]
    fn each_call_stands_on_its_own_once_asked_for() {
        let call = |id: &str| json!({ "k": "act", "who": "chef", "id": id, "tool": "Read", "detail": "a.ts" });
        let mut state = open(vec![call("1"), call("2")]);
        assert_eq!(entries(&state, "a"), ["tools 2 failed 0"]);
        let effects = said(&mut state, json!({ "t": "preferences", "preferences": { "detailedActions": true } }));
        assert!(effects.changes.contains(&rows("a", 0)), "{:?}", effects.changes);
        assert_eq!(entries(&state, "a"), ["action call 1", "action call 2"]);
    }

    #[test]
    fn a_sub_agent_adds_no_row() {
        let state = open(vec![json!({ "k": "say", "who": "task-1", "text": "inside" }), json!({ "k": "act", "who": "task-1", "id": "1", "tool": "Read", "detail": "a.ts" })]);
        assert!(state.rows("a").is_empty());
    }

    #[test]
    fn an_error_is_a_row() {
        let state = open(vec![json!({ "k": "error", "message": "it broke" })]);
        assert_eq!(entries(&state, "a"), ["notice it broke"]);
    }

    #[test]
    fn partial_text_then_its_message_gives_one_row() {
        let mut state = open(vec![json!({ "k": "start", "text": "go" })]);
        assert_eq!(partial(&mut state, "Hel").changes, vec![writing("a")]);
        partial(&mut state, "Hello");
        assert_eq!(state.writing("a"), Some("Hello"));
        assert_eq!(live(&mut state, 2, say("Hello.")).changes, vec![writing("a"), rows("a", 1)]);
        assert_eq!(state.writing("a"), None);
        assert_eq!(entries(&state, "a"), ["user go", "say Hello."]);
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

    #[test]
    fn what_the_log_dropped_leaves_the_thread_in_time() {
        let log: Vec<Value> = (0..3000).map(|i| say(&format!("{i}"))).collect();
        let mut state = open(log);
        assert_eq!(state.rows("a").len(), 3000);
        for seq in 3001..=3750 {
            live(&mut state, seq, say("more"));
        }
        // not at each event: the entries would all move each time
        assert_eq!(state.rows("a").len(), 3750);
        let effects = live(&mut state, 3751, say("more"));
        assert_eq!(state.rows("a").len(), 3000);
        assert!(effects.changes.contains(&rows("a", 0)));
        assert_eq!(entries(&state, "a")[0], "say 751");
    }

    /// Turns of calls and messages, with a sub-agent in each, `count` events in all.
    fn busy(count: u64) -> Vec<Logged> {
        (1..=count)
            .map(|seq| {
                let turn = (seq - 1) / 10;
                let ev = match (seq - 1) % 10 {
                    0 => json!({ "k": "start", "text": format!("turn {turn}") }),
                    1 => json!({ "k": "hire", "id": format!("s{turn}"), "type": "x", "name": "Mila", "task": "look" }),
                    2 => json!({ "k": "act", "who": format!("s{turn}"), "id": format!("a{turn}"), "tool": "Read", "detail": "a.ts" }),
                    3 => json!({ "k": "act", "who": "chef", "id": format!("b{turn}"), "tool": "Bash", "detail": "ls" }),
                    4 => json!({ "k": "act_done", "who": "chef", "id": format!("b{turn}"), "ok": true }),
                    5 => json!({ "k": "say", "who": "chef", "text": "a word about it https://claude.ai/artifact/a" }),
                    6 => json!({ "k": "report", "who": format!("s{turn}"), "text": "found" }),
                    7 => json!({ "k": "leave", "who": format!("s{turn}"), "ok": true }),
                    8 => json!({ "k": "peer", "from": "Margot", "text": "hello" }),
                    _ => json!({ "k": "end", "ok": true, "text": "", "ms": 1 }),
                };
                serde_json::from_value(json!({ "seq": seq, "at": seq, "ev": ev })).expect("an event")
            })
            .collect()
    }

    #[test]
    fn a_long_thread_is_built_once_and_one_more_event_costs_under_a_millisecond() {
        let mut log = busy(20_000);
        let mut long = Thread::default();
        assert_eq!(long.take(&log, false).0, Some(0));
        assert!(long.rows.len() > 10_000, "{}", long.rows.len());
        // one of each kind that comes at the end of a turn under way, the message that heads it included
        let more = [
            json!({ "k": "start", "text": "again" }),
            json!({ "k": "act", "who": "chef", "id": "last", "tool": "Bash", "detail": "ls" }),
            json!({ "k": "act_done", "who": "chef", "id": "last", "ok": false }),
            json!({ "k": "say", "who": "chef", "text": "done" }),
            json!({ "k": "peer", "from": "Margot", "text": "hello" }),
        ];
        let mut slowest = Duration::ZERO;
        for ev in more {
            let seq = log.len() as u64 + 1;
            log.push(serde_json::from_value(json!({ "seq": seq, "ev": ev })).expect("an event"));
            let started = Instant::now();
            long.take(&log, false);
            slowest = slowest.max(started.elapsed());
        }
        assert!(slowest < Duration::from_millis(1), "{slowest:?}");
        // and the same entries as built in one go
        assert_eq!(long.rows, crate::state::thread::feed::thread_of(long.feed.items(), None, false));
        let mut whole = Thread::default();
        whole.take(&log, false);
        assert_eq!((whole.feed.items(), &whole.rows), (long.feed.items(), &long.rows));
    }

    fn ask(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn cut(why: &str, from: u64, to: u64) -> Value {
        json!({ "k": "cut", "why": why, "from": from, "to": to, "exchanges": 1 })
    }

    fn uncut(of: u64) -> Value {
        json!({ "k": "uncut", "of": of })
    }

    #[test]
    fn a_rewind_takes_its_messages_out_of_the_thread_and_its_undo_brings_them_back() {
        let end = || json!({ "k": "end", "ok": true, "ms": 1 });
        let mut state = open(vec![ask("a"), say("one"), end(), ask("b"), say("two"), end()]);
        let whole = state.items("a").to_vec();
        let effects = live(&mut state, 7, cut("rewind", 4, 6));
        assert!(effects.changes.contains(&rows("a", 0)), "{:?}", effects.changes);
        assert_eq!(entries(&state, "a"), ["user a", "say one", "turn", "Rewound { exchanges: 1, files: None }"]);
        live(&mut state, 8, uncut(7));
        assert_eq!(state.items("a"), whole);
        // a second one, further back, then what is said after it
        live(&mut state, 9, cut("rewind", 1, 8));
        assert_eq!(entries(&state, "a"), ["Rewound { exchanges: 1, files: None }"]);
        live(&mut state, 10, ask("again"));
        assert_eq!(entries(&state, "a"), ["Rewound { exchanges: 1, files: None }", "user again"]);
    }

    #[test]
    fn another_answer_takes_the_place_of_the_one_before_without_a_line() {
        let mut state = open(vec![ask("q"), say("one")]);
        for (seq, ev) in [(3, cut("retry", 1, 2)), (4, ask("q")), (5, say("two"))] {
            live(&mut state, seq, ev);
        }
        assert_eq!(entries(&state, "a"), ["user q", "say two"]);
        live(&mut state, 6, cut("version", 4, 5));
        live(&mut state, 7, uncut(3));
        assert_eq!(entries(&state, "a"), ["user q", "say one"]);
    }

    #[test]
    fn a_plan_that_was_cut_is_told_gone() {
        let mut state = open(vec![ask("a"), json!({ "k": "plan", "items": [{ "text": "x", "status": "pending" }] })]);
        let effects = live(&mut state, 3, cut("rewind", 1, 2));
        assert!(state.thread.plan("a").is_empty());
        assert!(effects.changes.contains(&Change::Thread(thread::Change::Plan("a".into()))), "{:?}", effects.changes);
    }

    /// Rewinds, undos, answers asked again, at every point of a log: the thread kept up to date is the one main builds
    /// in one go from what is visible.
    #[test]
    fn whatever_is_cut_and_brought_back_the_thread_is_that_of_the_visible_events() {
        let mut thread = Thread::default();
        let mut log: Vec<Logged> = vec![];
        let (mut holding, mut cuts): (Vec<u64>, usize) = (vec![], 0);
        for step in 0..400_u64 {
            let seq = step + 1;
            // made up, and the same at each run
            let dice = step.wrapping_mul(2_654_435_761) >> 7;
            let ev = match dice % 9 {
                0 if seq > 4 => {
                    holding.push(seq);
                    cuts += 1;
                    cut(["rewind", "retry", "version"][(dice / 9 % 3) as usize], seq - 1 - dice / 27 % (seq - 1).min(30), seq - 1)
                }
                1 if !holding.is_empty() => uncut(holding.remove((dice / 9) as usize % holding.len())),
                _ => serde_json::to_value(&busy(seq).pop().expect("an event").ev).expect("its value"),
            };
            log.push(serde_json::from_value(json!({ "seq": seq, "at": seq, "ev": ev })).expect("an event"));
            thread.take(&log, false);
            let mut whole = super::feed::Feed::default();
            for logged in crate::rules::cuts::visible_events(&log).iter() {
                whole.push(logged);
            }
            assert_eq!(thread.feed.items(), whole.items(), "after {:?}", log.last());
            assert_eq!(thread.rows, super::feed::thread_of(whole.items(), None, false), "after {:?}", log.last());
        }
        assert!(cuts > 20, "{cuts}");
    }

    #[test]
    fn a_log_of_5000_events_with_three_cuts_opens_as_fast_as_without() {
        let plain = busy(5000);
        let mut with_cuts = plain.clone();
        for (seq, from, to) in [(1000, 900, 999), (2500, 2300, 2499), (4000, 3990, 3999)] {
            with_cuts[seq - 1].ev = serde_json::from_value(cut("rewind", from, to)).expect("a cut");
        }
        // the best of several: the machine has other work
        let took = |log: &[Logged]| {
            let one = || {
                let mut thread = Thread::default();
                let started = Instant::now();
                thread.take(log, false);
                started.elapsed()
            };
            (0..12).map(|_| one()).min().expect("a time")
        };
        let (without, with) = (took(&plain), took(&with_cuts));
        assert!(with < without * 2 + Duration::from_millis(2), "{with:?} for {without:?}");
    }

    #[test]
    fn what_only_a_sub_agents_tab_shows_is_told_too() {
        let mut state = open(vec![json!({ "k": "hire", "id": "t1", "type": "x", "name": "Mila", "task": "look" })]);
        let effects = live(&mut state, 2, json!({ "k": "act", "who": "t1", "id": "1", "tool": "Read", "detail": "a.ts" }));
        // no entry of the conversation is new: it is told past the last one
        assert_eq!(effects.changes, vec![rows("a", 1)]);
        assert_eq!(state.rows("a").len(), 1);
    }

    #[test]
    fn the_entries_kept_up_to_date_are_those_built_in_one_go() {
        // every way an entry can change after it was made, one event at a time
        let events = [
            json!({ "k": "start", "text": "go" }),
            json!({ "k": "act", "who": "chef", "id": "1", "tool": "Read", "detail": "a" }),
            json!({ "k": "act", "who": "chef", "id": "2", "tool": "mcp__x__generate_image", "detail": "a" }),
            json!({ "k": "hire", "id": "w", "type": "image", "name": "Codex", "task": "a", "worker": "codex" }),
            json!({ "k": "hire", "id": "v", "type": "image", "name": "Gemini", "task": "a", "worker": "gemini" }),
            json!({ "k": "act_done", "who": "chef", "id": "2", "ok": false }),
            json!({ "k": "act", "who": "chef", "id": "3", "tool": "Bash", "detail": "ls" }),
            json!({ "k": "ask", "who": "chef", "requestId": "r", "tool": "Bash", "detail": "ls", "callId": "3" }),
            json!({ "k": "start", "text": "a report", "quiet": true }),
            json!({ "k": "act", "who": "chef", "id": "4", "tool": "Bash", "detail": "ls" }),
            json!({ "k": "peer", "from": "M", "text": "hi" }),
            json!({ "k": "ask_done", "requestId": "r", "allow": true }),
            json!({ "k": "files", "who": "chef", "files": [{ "title": "p" }], "generated": { "by": "codex", "run": "w" } }),
            json!({ "k": "act_done", "who": "chef", "id": "2", "ok": true }),
            json!({ "k": "say", "who": "w", "text": "over to you" }),
            json!({ "k": "end", "ok": true, "ms": 1 }),
            json!({ "k": "cleared" }),
            json!({ "k": "act", "who": "chef", "id": "5", "tool": "Bash", "detail": "ls" }),
        ];
        for detailed in [false, true] {
            let mut thread = Thread::default();
            let mut log: Vec<Logged> = vec![];
            for (seq, ev) in events.iter().enumerate() {
                log.push(serde_json::from_value(json!({ "seq": seq + 1, "ev": ev })).expect("an event"));
                let before = thread.rows.clone();
                let from = thread.take(&log, detailed).0;
                assert_eq!(thread.rows, crate::state::thread::feed::thread_of(thread.feed.items(), None, detailed), "after {ev}");
                // nothing before what is told has moved
                let from = from.unwrap_or(before.len());
                assert_eq!(before.get(..from), thread.rows.get(..from), "after {ev}");
            }
        }
    }
}
