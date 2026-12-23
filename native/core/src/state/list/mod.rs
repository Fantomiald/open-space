//! The list of sessions: the ones the browser page lists, in its order (src/state/list-groups.ts), in one flat list.
//! What waits for the user comes first, then who works, then the others, the latest first; what rests is left out.

pub mod folders;
pub mod labels;
pub mod list_groups;
pub mod machines;
pub mod pending;
pub mod pending_later;
pub mod projects;
pub mod queue;
pub mod recap;
pub mod search;
pub mod settings_index;
pub mod status;
pub mod worktrees;

#[cfg(test)]
mod tests;

use super::Effects;
use crate::protocol::SessionState::Closed;
use crate::protocol::{Message, Session};
use crate::rules::tags::unaccented;
use crate::words::t;

pub use labels::Tone;
use queue::{AttentionKind, Seen};
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// what the user put off for later: to be remembered
    PutOff,
}

/// The list draws from what the store holds: all it keeps of its own is what the user put off for later.
#[derive(Default)]
pub struct List {
    /// by session, what it left behind when put off ([`pending_later`])
    later: BTreeMap<String, String>,
}

impl List {
    pub fn hear(&mut self, _: &Message, _: &mut Effects) {}
}

/// What a name is compared by, as `localeCompare` does with `sensitivity: 'base'`: capitals and accents aside. With
/// `numeric`, "Page 2" comes before "Page 10".
// ponytail: punctuation and other alphabets go by code point, not by the rules of the language; an ICU collator if
// someone misses them
pub(crate) fn text_key(text: &str, numeric: bool) -> String {
    let plain = unaccented(text).to_lowercase();
    if !numeric {
        return plain;
    }
    let mut key = String::with_capacity(plain.len() + 8);
    let mut rest = plain.as_str();
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        key.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let digits = rest[..end].trim_start_matches('0');
        // the longer number is the larger one; '0' keeps numbers before letters
        key.push_str(&format!("0{:04}{digits}", digits.len()));
        rest = &rest[end..];
    }
    key.push_str(rest);
    key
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

fn ranked(session: &Session, rank: u8, row: Row) -> Ranked {
    (session.trigger.is_some(), rank, Reverse(queue::since(session) as u64), session.created_at as u64, row)
}

fn title_or_name(session: &Session) -> &str {
    queue::display_name(&session.name, session.title.as_deref())
}

/// A session's own row, unless it rests. What was seen is what the session says, seen on any screen.
fn own_row(session: &Session, seen: &Seen) -> Option<Ranked> {
    if status::is_at_rest(session, seen) {
        return None;
    }
    let kind = queue::attention_kind(session, seen);
    let name = title_or_name(session).to_owned();
    let other = if name == session.name { String::new() } else { session.name.clone() };
    let state = labels::state_words(session, kind).unwrap_or_default();
    let row = Row { id: session.id.clone(), name, other, state, tone: labels::tone_of(session, kind) };
    Some(ranked(session, list_groups::list_rank(session, seen, None), row))
}

/// The one row of a pipeline run, from its agents that are not closed. What the run itself says is not read here: it is
/// shown waiting when none of them asks or works.
fn run_row(agents: &[&Session], front: &Session, seen: &Seen) -> Option<Ranked> {
    let asks = agents.iter().filter_map(|agent| queue::attention_kind(agent, seen)).find(|kind| kind.rank() == 0);
    let works = agents.iter().any(|agent| queue::is_working(agent));
    if asks.is_none() && !works && status::is_at_rest(front, seen) {
        return None;
    }
    let (rank, state, tone) = match asks {
        Some(AttentionKind::Question) => (0, t().session.states.attention.question, Tone::Ask),
        Some(_) => (0, t().session.states.attention.permission, Tone::Ask),
        None if works => (3, t().session.states.work, Tone::Work),
        None => (3, t().teams.states.waiting, Tone::Idle),
    };
    let target = agents.iter().copied().find(|agent| agent.team.as_ref().is_some_and(|team| team.member == "lead")).unwrap_or(front);
    let name = front.team.as_ref()?.name.clone();
    Some(ranked(front, rank, Row { id: target.id.clone(), name, other: title_or_name(target).to_owned(), state, tone }))
}

/// The rows of the list, in its order.
pub fn rows(sessions: &[Session]) -> Vec<Row> {
    let seen: Seen = sessions.iter().filter_map(|session| Some((session.id.clone(), session.seen_seq?))).collect();
    let shown: Vec<&Session> = sessions.iter().filter(|session| status::not_hidden(session)).collect();
    let mut ranked: Vec<Ranked> = shown.iter().filter(|session| session.team.is_none()).filter_map(|session| own_row(session, &seen)).collect();
    let mut runs: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    for &session in shown.iter().filter(|session| session.state != Closed) {
        if let Some(team) = &session.team {
            runs.entry(&team.run_id).or_default().push(session);
        }
    }
    let fronts = list_groups::team_fronts(shown.iter().copied(), &seen);
    ranked.extend(runs.iter().filter_map(|(run, agents)| run_row(agents, fronts.get(run)?, &seen)));
    ranked.sort_by_key(|(trigger, rank, since, created, _)| (*trigger, *rank, *since, *created));
    ranked.into_iter().map(|(.., row)| row).collect()
}

#[cfg(test)]
mod row_tests {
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
    fn a_row_speaks_the_language_chosen() {
        let states: Vec<&str> = rows(&parsed(made_up())).iter().map(|row| row.state).collect();
        assert_eq!(states[..2], ["Autorisation", "Question pour toi"]);
        assert_eq!(states[7], "En attente", "a run too");
    }

    #[test]
    fn what_waits_comes_first_then_who_works_then_the_latest() {
        crate::words::follow(Some("en"));
        assert_eq!(
            names(&rows(&parsed(made_up()))),
            ["Title allow", "Title asks", "Title done", "Title turn", "Title broke", "Title busy", "Title paused", "Flow 0", "Title new", "Title old", "Title auto"]
        );
    }

    #[test]
    fn a_row_has_the_name_the_title_and_the_state_in_words() {
        crate::words::follow(Some("en"));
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
        crate::words::follow(Some("en"));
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
