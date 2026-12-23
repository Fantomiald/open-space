//! The list of sessions: the ones the browser page lists, in its order (src/state/list-groups.ts), in one flat list.
//! What waits for the user comes first, then who works, then the others, the latest first; what rests is left out.

use super::Effects;
use crate::protocol::{Message, Session};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {}

#[derive(Default)]
pub struct List;

impl List {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}

/// The colour of a row's dot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Ask,
    Done,
    Error,
    Work,
    Idle,
}

/// One line of the list: a session, or a whole pipeline run.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// the session a click opens
    pub id: String,
    /// its title, else its name; a run's own name
    pub name: String,
    /// the second line: the session's name, or what a run opens
    pub other: String,
    pub state: &'static str,
    pub tone: Tone,
}

impl Row {
    /// What a screen reader says of it.
    pub fn label(&self) -> String {
        [self.name.as_str(), &self.other, self.state].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// A rank and a row: the lower the rank, the higher in the list.
type Ranked = (bool, u8, Reverse<u64>, u64, Row);

/// Why a session waits for the user: its rank, the words, the colour (attentionKind, src/state/queue.ts).
type Attention = (u8, &'static str, Tone);

impl Session {
    /// As the page reads it: there, and neither null nor false.
    fn has(&self, key: &str) -> bool {
        !matches!(self.rest.get(key), None | Some(Value::Null | Value::Bool(false)))
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.rest.get(key).and_then(Value::as_f64).map(|number| number as u64)
    }

    fn items(&self, key: &str) -> &[Value] {
        self.rest.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// The pipeline run it is an agent of: the run, its name, the member.
    fn team(&self) -> Option<(&str, &str, &str)> {
        let team = self.rest.get("team")?;
        Some((team.get("runId")?.as_str()?, team.get("name")?.as_str()?, team.get("member")?.as_str()?))
    }

    fn title_or_name(&self) -> &str {
        self.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&self.name)
    }

    fn paused(&self) -> bool {
        self.state == "wait" && self.has("pausedUntil")
    }

    fn working(&self) -> bool {
        self.state == "work" || self.state == "starting" || (self.state == "wait" && (!self.items("subagents").is_empty() || self.has("background") || self.paused()))
    }

    fn attention(&self) -> Option<Attention> {
        let unseen = self.number("quietFrom").or_else(|| self.number("lastSeq")).unwrap_or(0) > self.number("seenSeq").unwrap_or(0);
        let asked = self.items("permissions").first();
        if self.state == "perm" || asked.is_some() {
            let question = asked.is_some_and(|asked| asked.get("questions").is_some() || asked.get("secrets").is_some());
            return Some((0, if question { "Question for you" } else { "Permission" }, Tone::Ask));
        }
        let finished = self.state == "wait" && self.number("turns").unwrap_or(0) > 0 && !self.paused() && unseen;
        match () {
            () if self.state == "error" && unseen => Some((2, "Error", Tone::Error)),
            () if finished && self.has("turnFailed") => Some((2, "Error", Tone::Error)),
            () if finished => Some((1, "Done, to review", Tone::Done)),
            () => None,
        }
    }

    /// Asleep, or stopped with nothing left to read: the page puts it away.
    fn at_rest(&self) -> bool {
        self.resting || (matches!(self.state.as_str(), "closed" | "done" | "error") && self.attention().is_none())
    }

    /// The words and the colour of its state (stateLabel, src/state/labels.ts).
    fn state_words(&self) -> (&'static str, Tone) {
        let attention = self.attention();
        let tone = match &attention {
            Some((_, _, tone)) => *tone,
            None if self.has("compacting") => Tone::Work,
            None if self.paused() => Tone::Idle,
            None if self.working() => Tone::Work,
            None => Tone::Idle,
        };
        let words = match attention {
            _ if self.state == "wait" && self.has("turnFailed") && !self.working() => "Failed",
            Some((_, words, _)) => words,
            None if self.has("compacting") => {
                if self.rest.get("compacting").and_then(Value::as_str) == Some("auto") {
                    "Auto-compacting"
                } else {
                    "Compacting"
                }
            }
            None if self.paused() => "Paused (usage limit)",
            None => match self.state.as_str() {
                "starting" => "Starting",
                "work" => "Working",
                "wait" if self.working() => "Working",
                "wait" => "Ready",
                "closed" => "Asleep",
                "done" => "Finished",
                "error" => "Error",
                _ => "Unknown",
            },
        };
        (words, tone)
    }

    fn ranked(&self, rank: u8, row: Row) -> Ranked {
        let since = self.working().then(|| self.number("busySince")).flatten().or_else(|| self.number("stateSince")).unwrap_or(0);
        (self.has("trigger"), rank, Reverse(since), self.number("createdAt").unwrap_or(0), row)
    }

    /// Its own row, unless it rests.
    fn row(&self) -> Option<Ranked> {
        if self.at_rest() {
            return None;
        }
        let rank = self.attention().map_or(if self.working() { 3 } else { 4 }, |(rank, _, _)| rank);
        let (state, tone) = self.state_words();
        let other = if self.title_or_name() == self.name { String::new() } else { self.name.clone() };
        Some(self.ranked(rank, Row { id: self.id.clone(), name: self.title_or_name().to_owned(), other, state, tone }))
    }
}

/// The one row of a pipeline run, from its agents that are not closed. What the run itself says is not read here: it is
/// shown waiting when none of them asks or works.
fn run_row(agents: &[&Session]) -> Option<Ranked> {
    let weight = |agent: &Session| {
        if agent.attention().is_some() {
            0
        } else if agent.working() {
            1
        } else {
            2
        }
    };
    let lead = |agent: &Session| agent.team().is_some_and(|(_, _, member)| member == "lead");
    let front = *agents.iter().min_by_key(|agent| (weight(agent), !lead(agent), Reverse(agent.number("stateSince"))))?;
    let asks = agents.iter().filter_map(|agent| agent.attention()).find(|(rank, _, _)| *rank == 0);
    let works = agents.iter().any(|agent| agent.working());
    if asks.is_none() && !works && front.at_rest() {
        return None;
    }
    let (rank, state, tone) = match asks {
        Some(asks) => asks,
        None if works => (3, "Working", Tone::Work),
        None => (3, "Waiting", Tone::Idle),
    };
    let target = agents.iter().copied().find(|agent| lead(agent)).unwrap_or(front);
    let name = front.team()?.1.to_owned();
    Some(front.ranked(rank, Row { id: target.id.clone(), name, other: target.title_or_name().to_owned(), state, tone }))
}

/// The rows of the list, in its order.
pub fn rows(sessions: &[Session]) -> Vec<Row> {
    let mut ranked = vec![];
    let mut runs: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    for session in sessions {
        if session.has("hidden") && session.state != "perm" && session.state != "error" {
            continue;
        }
        match session.team() {
            None => ranked.extend(session.row()),
            Some((run, _, _)) if session.state != "closed" => runs.entry(run).or_default().push(session),
            Some(_) => {}
        }
    }
    ranked.extend(runs.values().filter_map(|agents| run_row(agents)));
    ranked.sort_by_key(|(trigger, rank, since, created, _)| (*trigger, *rank, *since, *created));
    ranked.into_iter().map(|(.., row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::{Row, Tone, rows};
    use crate::protocol::Session;
    use serde_json::{Value, json};

    /// A session that waits, all of it read, with what `more` says instead.
    fn session(id: &str, since: u64, more: Value) -> Value {
        let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": format!("Title {id}"), "state": "wait", "turns": 3, "lastSeq": 5, "seenSeq": 5, "stateSince": since, "createdAt": since, "subagents": [], "permissions": [] });
        for (key, value) in more.as_object().expect("an object") {
            session[key] = value.clone();
        }
        session
    }

    fn member(id: &str, since: u64, run: &str, member: &str, state: &str) -> Value {
        session(id, since, json!({ "state": state, "team": { "runId": run, "teamId": "t", "name": format!("Flow {run}"), "member": member } }))
    }

    fn made_up() -> Vec<Value> {
        vec![
            session("old", 100, json!({})),
            session("resting", 990, json!({ "resting": true, "state": "closed" })),
            session("new", 200, json!({})),
            session("asleep", 980, json!({ "state": "closed" })),
            session("hidden", 970, json!({ "hidden": true })),
            session("auto", 960, json!({ "trigger": { "id": "x" } })),
            session("busy", 10, json!({ "state": "work", "busySince": 60 })),
            session("paused", 50, json!({ "pausedUntil": 9999 })),
            session("broke", 20, json!({ "state": "error", "seenSeq": 1 })),
            session("turn", 30, json!({ "turnFailed": true, "seenSeq": 1 })),
            session("done", 5, json!({ "seenSeq": 1 })),
            session("asks", 1, json!({ "state": "perm", "permissions": [{ "questions": [] }] })),
            session("allow", 2, json!({ "state": "perm", "permissions": [{ "tool": "Bash" }] })),
            member("m1", 45, "0", "m1", "wait"),
            member("lead", 40, "0", "lead", "wait"),
            member("over", 950, "1", "lead", "closed"),
            member("over1", 940, "1", "m1", "closed"),
        ]
    }

    fn parsed(sessions: Vec<Value>) -> Vec<Session> {
        sessions.into_iter().map(|session| serde_json::from_value(session).expect("a session")).collect()
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn what_waits_comes_first_then_who_works_then_the_latest() {
        assert_eq!(
            names(&rows(&parsed(made_up()))),
            ["Title allow", "Title asks", "Title done", "Title turn", "Title broke", "Title busy", "Title paused", "Flow 0", "Title new", "Title old", "Title auto"]
        );
    }

    #[test]
    fn a_row_has_the_name_the_title_and_the_state_in_words() {
        let rows = rows(&parsed(made_up()));
        let said: Vec<(&str, &str, Tone)> = rows.iter().map(|row| (row.id.as_str(), row.state, row.tone)).collect();
        assert_eq!(
            said,
            [
                ("allow", "Permission", Tone::Ask),
                ("asks", "Question for you", Tone::Ask),
                ("done", "Done, to review", Tone::Done),
                ("turn", "Failed", Tone::Error),
                ("broke", "Error", Tone::Error),
                ("busy", "Working", Tone::Work),
                ("paused", "Paused (usage limit)", Tone::Idle),
                ("lead", "Waiting", Tone::Idle),
                ("new", "Ready", Tone::Idle),
                ("old", "Ready", Tone::Idle),
                ("auto", "Ready", Tone::Idle),
            ]
        );
        assert_eq!((rows[9].name.as_str(), rows[9].other.as_str()), ("Title old", "Name old"));
        let untitled = super::rows(&parsed(vec![session("a", 1, json!({ "title": null }))]));
        assert_eq!((untitled[0].name.as_str(), untitled[0].other.as_str()), ("Name a", ""));
    }

    #[test]
    fn a_pipeline_run_is_one_row_on_its_lead_unless_a_member_needs_more() {
        let run = |more: Value| {
            let mut m1 = member("m1", 45, "0", "m1", "wait");
            for (key, value) in more.as_object().unwrap() {
                m1[key] = value.clone();
            }
            rows(&parsed(vec![member("lead", 40, "0", "lead", "wait"), m1]))
        };
        let one = |row: &Row| (row.id.clone(), row.state);
        assert_eq!(run(json!({})).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Waiting")]);
        assert_eq!(run(json!({ "state": "work" })).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Working")]);
        assert_eq!(run(json!({ "state": "perm", "permissions": [{ "tool": "Bash" }] })).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Permission")]);
    }
}
