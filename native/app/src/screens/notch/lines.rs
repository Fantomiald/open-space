//! What the notch says of each agent: a line for a session, one for a pipeline, and what a line asks.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use snowkite_core::protocol::{PermissionPrompt, Question, Session, SessionState, TeamRun, TeamRunMember};
use snowkite_core::state::list::queue::{Seen, display_name, is_paused, is_working};
use snowkite_core::state::list::recap::{allowed_here, answered_here};
use snowkite_core::state::list::session_line::{plain, session_line};
use snowkite_core::state::list::status::{Status, outside_ended_runs, run_sessions, run_status, session_status};
use snowkite_core::state::teams::runs::run_progress;
use snowkite_core::words::t;

use crate::Snowkite;
use crate::screens::board::run_reason;
use crate::screens::questions::held_by_a_limit;

/// One that ended says so this long, even read at once: in milliseconds.
const LINGERS: f64 = 600_000.0;

#[derive(Debug)]
pub struct Line<'a> {
    /// of the run, for a pipeline: who speaks there changes
    pub id: &'a str,
    /// the one that asks, else the one that spoke last
    pub session: &'a Session,
    pub name: &'a str,
    /// the agents of a pipeline, its lead first, then the sessions they opened; none for a session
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

    /// Its last end, by the turns of all that are in it.
    pub fn end(&self) -> String {
        format!("{} {}", self.id, self.sessions().iter().map(|session| session.turns).sum::<u64>())
    }

    /// How much longer it says it is done although it was read, in milliseconds.
    pub fn lingers(&self, app: &Snowkite) -> Option<f64> {
        let all = self.sessions();
        let ended = all.iter().all(|session| session.state == SessionState::Wait && session.quiet_from.is_none() && !is_working(session) && !is_paused(session));
        if !ended || !all.iter().any(|session| session.turns > 0) || app.notch.read.contains(&self.end()) {
            return None;
        }
        let since = all.iter().map(|session| session.state_since).fold(0.0, f64::max);
        Some(since + LINGERS - app.notch.now).filter(|left| *left > 0.0 && *left <= LINGERS + 60_000.0)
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

    let live: HashMap<&str, Vec<&Session>> =
        runs.iter().filter(|run| run.ended != Some(true)).map(|run| (run.id.as_str(), run_sessions(run, &by_id))).filter(|(_, own)| !own.is_empty()).collect();
    let mut opened: HashMap<&str, Vec<&Session>> = HashMap::new();
    let mut all = vec![];
    for session in outside_ended_runs(sessions, runs, &HashSet::new()) {
        if let Some(run) = run_of(session, &by_id).filter(|run| live.contains_key(run)) {
            if session.team.is_none() {
                opened.entry(run).or_default().push(session);
            }
            continue;
        }
        let need = session.permissions.first().map(Need::of).or_else(|| need(session));
        all.push(Line { id: &session.id, session, name: display_name(&session.name, session.title.as_deref()), agents: vec![], status: session_status(session, seen), need });
    }
    for run in runs {
        let Some(own) = live.get(run.id.as_str()) else { continue };
        let opened = opened.remove(run.id.as_str()).unwrap_or_default();
        let whole = || own.iter().chain(&opened).copied();
        let such = |status: Status| opened.iter().copied().find(|session| session_status(session, seen) == Some(status));
        let reason = run_reason(run_progress(run, sessions, seen).reason);
        let working = whole().filter(|session| is_working(session)).max_by(|a, b| a.state_since.total_cmp(&b.state_since));
        let asking = whole().find(|session| !session.permissions.is_empty());
        let question = such(Status::Question).filter(|_| !reason.needs_user());
        let broken = such(Status::Error).filter(|_| !reason.needs_user() && working.is_none());
        let status = if asking.is_some() {
            Some(Status::Permission)
        } else if reason.needs_user() {
            run_status(reason)
        } else if question.is_some() {
            Some(Status::Question)
        } else if working.is_some() {
            Some(Status::Working)
        } else if broken.is_some() {
            Some(Status::Error)
        } else {
            run_status(reason)
        };
        let session = asking.or(question).or(working).or(broken).unwrap_or(own[0]);
        let asked = session.permissions.first().map(Need::of).or_else(|| whole().find_map(need));
        let asked = asked.or_else(|| (reason.needs_user() || question.is_some()).then_some(Need::There(t().common.notch.wants_you)));
        let mut agents = agents(run, &by_id, seen);
        let theirs = opened.iter().map(|session| Agent {
            name: display_name(&session.name, session.title.as_deref()).to_owned(),
            session: Some(session),
            status: session_status(session, seen),
            step: String::new(),
        });
        agents.extend(theirs.filter(|agent| agent.status.is_some()));
        all.push(Line { id: &run.id, session, name: &run.team_name, agents, status, need: asked });
    }
    for line in &mut all {
        if line.status.is_none() && line.need.is_none() && line.lingers(app).is_some() {
            line.status = Some(Status::Finished);
        }
    }
    all
}

/// The pipeline a session works for: its own, else that of the agent that opened it.
fn run_of<'a>(session: &'a Session, by_id: &HashMap<&str, &'a Session>) -> Option<&'a str> {
    let mut at = session;
    for _ in 0..=by_id.len() {
        if let Some(team) = &at.team {
            return Some(&team.run_id);
        }
        at = by_id.get(at.spawned_by.as_deref()?)?;
    }
    None
}

/// Who waits the longest first, then the latest first.
fn by_time(a: &Line, b: &Line) -> Ordering {
    let order = a.session.state_since.total_cmp(&b.session.state_since);
    if a.asks() { order } else { order.reverse() }
}

/// How many are in each state, the most pressing first, with the words for it.
pub fn counts(lines: &[Line]) -> Vec<(Status, usize, String)> {
    let words = &t().common.notch;
    let states = [(0, Status::Permission), (1, Status::Error), (2, Status::Finished), (3, Status::Working)];
    let of = |(rank, status)| {
        let count = lines.iter().filter(|line| line.rank() == rank).count();
        let said = [words.waiting, words.failed, words.finished, words.working][usize::from(rank)];
        (count > 0).then(|| (status, count, said(count as f64)))
    };
    states.into_iter().filter_map(of).collect()
}
