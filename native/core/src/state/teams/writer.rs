//! A pipeline, or an automation, written by an agent in the background, and the saves of others told from those made here
//! (`src/state/team-writer.ts`).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use crate::protocol::{Agent, Event, Logged, Session, SessionState, Team};
use crate::rules::js;

/// `MAX_AGENT_NAME`, `MAX_TEAM_PROMPT` and `MAX_SKILLS` of shared/agents.ts, and the longest role it keeps.
const MAX_NAME: usize = 40;
const MAX_ROLE: usize = 60;
const MAX_PROMPT: usize = 8000;
const MAX_SKILLS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Writing,
    Done,
    Unchanged,
    Failed,
}

/// One change asked of an agent, followed until the turn of its session ends.
#[derive(Debug)]
pub struct TeamWriter {
    /// none until its session shows
    pub session_id: Option<String>,
    pub request: String,
    pub step: Step,
    /// the pipelines, the automations or the dashboards there were
    pub(super) known_teams: Vec<String>,
    /// the sessions there were when it was asked: its own is a new one
    pub(super) known_sessions: HashSet<String>,
    pub(super) busy: bool,
    pub(super) changed: bool,
    /// the dashboard it made, or changed
    pub made: Option<String>,
}

/// Whether a session is in a turn, its first one not counted before it began.
pub fn busy(session: &Session) -> bool {
    session.state != SessionState::Starting && (session.state == SessionState::Perm || session.working())
}

/// How the writer ends on this news of its session, if it does. `was_busy`: [`busy`] of the news before.
pub fn writer_end(was_busy: bool, session: &Session) -> Option<Step> {
    match session.state {
        _ if session.turn_failed => Some(Step::Failed),
        SessionState::Error => Some(Step::Failed),
        SessionState::Closed | SessionState::Done => Some(Step::Done),
        SessionState::Wait if was_busy && !session.working() => Some(Step::Done),
        _ => None,
    }
}

/// The last thing a session said itself.
pub fn last_said(events: &[Logged]) -> &str {
    let said = events.iter().rev().find_map(|event| match &event.ev {
        Event::Say { who, text, .. } if who == "chef" => Some(text.as_str()),
        _ => None,
    });
    said.unwrap_or_default()
}

/// What an answer that ends with an agent says of it. Its model is the user's to choose.
pub fn written_agent(answer: &str) -> Option<Agent> {
    let end = answer.rfind('}')?;
    let read = |start: usize| {
        let raw: Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
        let text = |key: &str, most: usize| js::slice(js::trim(raw[key].as_str().unwrap_or_default()), 0, most);
        let skills = raw["skills"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|skill| skill.trim_start_matches('/').to_owned());
        let agent = Agent {
            name: text("name", MAX_NAME),
            role: text("role", MAX_ROLE),
            prompt: text("prompt", MAX_PROMPT),
            skills: skills.filter(|skill| !skill.is_empty()).take(MAX_SKILLS).collect(),
            ..Agent::default()
        };
        (!agent.name.is_empty() && !agent.prompt.is_empty()).then_some(agent)
    };
    answer.match_indices('{').map(|(start, _)| start).find_map(read)
}

/// The pipeline it wrote: the new one, or the one asked for when it did change.
pub fn written_team<'a>(team: &str, writer: &TeamWriter, teams: &'a [Team]) -> Option<&'a Team> {
    if team.is_empty() {
        return teams.iter().find(|each| !writer.known_teams.contains(&each.id));
    }
    teams.iter().find(|each| writer.changed && each.id == team)
}

/// The saves a window remembers for each thing it edits, until the server says them back.
const MAX_SENT: usize = 20;

/// What this window saved, by the id of what was saved.
pub struct Sent<T>(BTreeMap<String, Vec<T>>);

impl<T> Default for Sent<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T: PartialEq + Clone> Sent<T> {
    /// `next` is being sent, the server holding `current` as far as it said.
    pub fn sending(&mut self, id: &str, current: &T, next: &T) {
        let sent = self.0.entry(id.to_owned()).or_default();
        // the server says nothing of a save that changes nothing: one remembered would hide the next change of another
        if sent.last().unwrap_or(current) != next {
            sent.push(next.clone());
            sent.drain(..sent.len().saturating_sub(MAX_SENT));
        }
    }

    /// What was sent and never said back, by id and as sent last. Forgotten from here on.
    pub fn unheard(&mut self) -> impl Iterator<Item = (String, T)> {
        std::mem::take(&mut self.0).into_iter().filter_map(|(id, mut sent)| sent.pop().map(|last| (id, last)))
    }

    /// The ids of what changed and was not saved here.
    pub fn changed_elsewhere<'a>(&mut self, before: impl IntoIterator<Item = (&'a str, &'a T)>, after: impl IntoIterator<Item = (&'a str, &'a T)>) -> Vec<String>
    where
        T: 'a,
    {
        let before: HashMap<&str, &T> = before.into_iter().collect();
        let mut elsewhere = Vec::new();
        for (id, next) in after {
            if before.get(id).is_none_or(|previous| *previous == next) {
                continue;
            }
            let mine = self.0.get_mut(id);
            match mine.and_then(|mine| mine.iter().position(|each| each == next).map(|echoed| (mine, echoed))) {
                Some((mine, echoed)) => {
                    mine.drain(..=echoed);
                }
                None => {
                    // the draft is about to be read from theirs: a save of mine landing on top is news again
                    self.0.remove(id);
                    elsewhere.push(id.to_owned());
                }
            }
        }
        elsewhere
    }
}
