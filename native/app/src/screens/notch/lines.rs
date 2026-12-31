//! What the notch says of each agent: a line for a session, one for a pipeline, and what a line asks.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use snowkite_core::protocol::{PermissionPrompt, Question, Session, TeamRun, TeamRunMember};
use snowkite_core::state::list::queue::{Seen, display_name, is_working};
use snowkite_core::state::list::recap::{allowed_here, answered_here};
use snowkite_core::state::list::session_line::{plain, session_line};
use snowkite_core::state::list::status::{Status, outside_ended_runs, run_sessions, run_status, session_status};
use snowkite_core::state::teams::runs::run_progress;
use snowkite_core::words::t;

use crate::Snowkite;
use crate::screens::board::run_reason;
use crate::screens::questions::held_by_a_limit;

#[derive(Debug)]
pub struct Line<'a> {
    /// of the run, for a pipeline: who speaks there changes
    pub id: &'a str,
    /// the one that asks, else the one that spoke last
    pub session: &'a Session,
    pub name: &'a str,
    /// the agents of a pipeline, its lead first; none for a session
    pub agents: Vec<Agent<'a>>,
    pub status: Option<Status>,
    pub need: Option<Need<'a>>,
}

/// An agent of a pipeline.
#[derive(Debug)]
pub struct Agent<'a> {
    pub name: String,
    pub session: Option<&'a Session>,
    pub status: Option<Status>,
    /// where its step is; none for the lead
    pub step: String,
}

/// What an agent waits for, and whether it can be given from here.
#[derive(Debug, PartialEq)]
pub enum Need<'a> {
    Permission(&'a PermissionPrompt),
    Choice(&'a PermissionPrompt, &'a Question),
    /// answered in Snowkite alone: why
    There(&'static str),
}

impl<'a> Need<'a> {
    fn of(prompt: &'a PermissionPrompt) -> Self {
        let words = &t().common.notch;
        if allowed_here(prompt) {
            Self::Permission(prompt)
        } else if let Some(question) = answered_here(prompt) {
            Self::Choice(prompt, question)
        } else if prompt.secrets.is_some() || prompt.keys.is_some() {
            Self::There(words.wants_keys)
        } else if prompt.questions.is_some() {
            Self::There(words.wants_several)
        } else {
            Self::There(words.wants_whole)
        }
    }
}

impl Line<'_> {
    fn rank(&self) -> u8 {
        match self.status {
            _ if self.need.is_some() => 0,
            Some(Status::Permission | Status::Question) => 0,
            Some(Status::Error) => 1,
            Some(Status::Finished) => 2,
            Some(Status::Working | Status::Compacting) => 3,
            Some(Status::Paused) | None => 4,
        }
    }

    /// The one it is, or all those of its pipeline.
    pub fn sessions(&self) -> Vec<&Session> {
        if self.agents.is_empty() { vec![self.session] } else { self.agents.iter().filter_map(|agent| agent.session).collect() }
    }

    /// What it waits for is given in Snowkite alone.
    pub fn opens_snowkite(&self) -> bool {
        matches!(self.need, Some(Need::There(_)))
    }

    pub fn asks(&self) -> bool {
        self.rank() == 0
    }

    pub fn error(&self) -> Option<&str> {
        self.session.error.as_deref().filter(|error| !error.is_empty() && matches!(self.status, Some(Status::Error)))
    }

    /// The words under its name.
    pub fn said(&self, app: &Snowkite) -> String {
        match &self.need {
            Some(Need::Choice(_, question)) => plain(&question.question),
            Some(Need::Permission(_)) => t().recap.waits_permission.to_owned(),
            Some(Need::There(why)) => (*why).to_owned(),
            None if let Some(error) = self.error() => error.to_owned(),
            None => last_words(self.session, app),
        }
    }

    /// The agent of the pipeline whose words these are.
    pub fn speaker(&self) -> Option<&str> {
        self.agents.iter().find(|agent| agent.session.is_some_and(|session| session.id == self.session.id)).map(|agent| agent.name.as_str())
    }
}

/// The last sentence an agent said, else what it does.
pub fn last_words(session: &Session, app: &Snowkite) -> String {
    session_line(session, app.state.store.seen()).text
}

fn agents<'a>(run: &'a TeamRun, by_id: &HashMap<&str, &'a Session>, seen: &Seen) -> Vec<Agent<'a>> {
    let session = |id: &Option<String>| id.as_deref().and_then(|id| by_id.get(id).copied());
    let agent =
        |name: String, session: Option<&'a Session>, step: &str| Agent { name, session, status: session.and_then(|session| session_status(session, seen)), step: step.to_owned() };
    let lead = session(&run.lead_session_id).map(|lead| agent(run.lead_name.clone().unwrap_or_else(|| t().teams.list.lead.to_owned()), Some(lead), ""));
    let named = |member: &TeamRunMember| {
        let crew = run.crew.as_ref().and_then(|crew| crew.members.iter().find(|each| each.id == member.member_id)).map(|each| each.name.clone());
        member.name.clone().or(crew).filter(|name| !name.is_empty()).unwrap_or_else(|| member.member_id.clone())
    };
    lead.into_iter()
        .chain(run.members.iter().map(|member| agent(named(member), session(&member.session_id), t().teams.run.steps.get(member.step.as_str()).unwrap_or_default())))
        .collect()
}

/// Those that wait for the user first, then what broke, what is done, who works. Who only waits for a message is in
/// Snowkite.
pub fn lines(app: &Snowkite) -> Vec<Line<'_>> {
    let mut all = every_line(app);
    all.retain(|line| line.need.is_some() || line.status.is_some());
    all.sort_by(|a, b| a.rank().cmp(&b.rank()).then_with(|| by_time(a, b)));
    all
}

pub fn every_line(app: &Snowkite) -> Vec<Line<'_>> {
    let (sessions, seen) = (app.state.sessions(), app.state.store.seen());
    let runs = &app.state.teams.pipelines().runs;
    let limited: HashSet<&str> = held_by_a_limit(app).collect();
    let by_id: HashMap<&str, &Session> = sessions.iter().map(|session| (session.id.as_str(), session)).collect();
    let need = |session: &'_ Session| limited.contains(session.id.as_str()).then_some(Need::There(t().common.notch.wants_limit));

    let mut all = vec![];
    let mut in_runs = HashSet::new();
    for run in runs.iter().filter(|run| run.ended != Some(true)) {
        let own = run_sessions(run, &by_id);
        let Some(lead) = own.first() else { continue };
        in_runs.insert(run.id.as_str());
        let speaks = || own.iter().filter(|session| is_working(session)).max_by(|a, b| a.state_since.total_cmp(&b.state_since));
        let session = own.iter().find(|session| !session.permissions.is_empty()).or_else(speaks).unwrap_or(lead);
        let reason = run_reason(run_progress(run, sessions, seen).reason);
        let asked = session.permissions.first().map(Need::of).or_else(|| own.iter().find_map(|session| need(session)));
        let asked = asked.or_else(|| reason.needs_user().then_some(Need::There(t().common.notch.wants_you)));
        all.push(Line { id: &run.id, session, name: &run.team_name, agents: agents(run, &by_id, seen), status: run_status(reason), need: asked });
    }
    let alone = outside_ended_runs(sessions, runs, &HashSet::new()).into_iter();
    for session in alone.filter(|session| session.team.as_ref().is_none_or(|team| !in_runs.contains(team.run_id.as_str()))) {
        let need = session.permissions.first().map(Need::of).or_else(|| need(session));
        all.push(Line { id: &session.id, session, name: display_name(&session.name, session.title.as_deref()), agents: vec![], status: session_status(session, seen), need });
    }
    all
}

/// Who waits the longest first, then the latest first.
fn by_time(a: &Line, b: &Line) -> Ordering {
    let order = a.session.state_since.total_cmp(&b.session.state_since);
    if a.asks() { order } else { order.reverse() }
}

/// What the closed notch says of all of them: the most pressing state, and how many are in it.
pub fn summary(lines: &[Line]) -> Option<(Status, usize, String)> {
    let words = &t().common.notch;
    let first = lines.first()?.rank();
    let count = lines.iter().filter(|line| line.rank() == first).count();
    let number = count as f64;
    Some(match first {
        0 => (Status::Permission, count, (words.waiting)(number)),
        1 => (Status::Error, count, (words.failed)(number)),
        2 => (Status::Finished, count, (words.finished)(number)),
        3 => (Status::Working, count, (words.working)(number)),
        _ => return None,
    })
}
