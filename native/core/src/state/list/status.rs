//! What a session or a pipeline run is doing, and the groups of the list by state (src/state/status.ts). What a run is
//! at is worked out with the pipelines: it is given here, as `reason`.

use std::collections::{HashMap, HashSet};

use super::queue::{AttentionItem, AttentionKind, Seen, attention_kind, attention_queue, concerns_user, is_paused, is_working};
use crate::protocol::SessionState::{Closed, Done, Error, Perm, Wait};
use crate::protocol::{Session, TeamRun};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Permission,
    Question,
    Finished,
    Error,
    Working,
    Compacting,
    Paused,
}

impl From<AttentionKind> for Status {
    fn from(kind: AttentionKind) -> Self {
        match kind {
            AttentionKind::Permission => Self::Permission,
            AttentionKind::Question => Self::Question,
            AttentionKind::Finished => Self::Finished,
            AttentionKind::Error => Self::Error,
        }
    }
}

pub fn session_status(session: &Session, seen: &Seen) -> Option<Status> {
    if let Some(kind) = attention_kind(session, seen) {
        return Some(kind.into());
    }
    if session.compacting.is_some() {
        Some(Status::Compacting)
    } else if is_paused(session) {
        Some(Status::Paused)
    } else {
        is_working(session).then_some(Status::Working)
    }
}

/// Where a pipeline run is (`RunReason`, src/state/teams.ts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunReason {
    Permission,
    Question,
    Go,
    Blocked,
    Interrupted,
    Answer,
    Ko,
    Halted,
    Working,
    Failed,
    Waiting,
    Finished,
    Resting,
}

impl RunReason {
    /// Whether it waits for the user to do something.
    pub fn needs_user(self) -> bool {
        matches!(self, Self::Permission | Self::Question | Self::Go | Self::Blocked | Self::Interrupted | Self::Answer | Self::Ko)
    }
}

/// None for a run at rest.
pub fn run_status(reason: RunReason) -> Option<Status> {
    Some(match reason {
        RunReason::Permission => Status::Permission,
        RunReason::Question | RunReason::Go | RunReason::Blocked | RunReason::Interrupted | RunReason::Answer => Status::Question,
        RunReason::Ko | RunReason::Failed => Status::Error,
        RunReason::Halted | RunReason::Waiting => Status::Paused,
        RunReason::Working => Status::Working,
        RunReason::Finished => Status::Finished,
        RunReason::Resting => return None,
    })
}

/// The status of each run that has not ended, by its id.
pub type RunStatuses = HashMap<String, Option<Status>>;

pub fn run_statuses(runs: &[TeamRun], reason: impl Fn(&TeamRun) -> RunReason) -> RunStatuses {
    runs.iter().filter(|run| run.ended != Some(true)).map(|run| (run.id.clone(), run_status(reason(run)))).collect()
}

const TOLD_TOGETHER: [Status; 6] = [Status::Permission, Status::Question, Status::Error, Status::Finished, Status::Working, Status::Compacting];

/// What several sessions say together: what waits for the user first, then who works.
pub fn most_telling(statuses: impl IntoIterator<Item = Option<Status>>) -> Option<Status> {
    statuses.into_iter().flatten().filter_map(|status| TOLD_TOGETHER.iter().position(|told| *told == status)).min().map(|at| TOLD_TOGETHER[at])
}

/// What a status asks of the user, if anything.
pub fn attention_of(status: Option<Status>) -> Option<AttentionKind> {
    match status? {
        Status::Permission => Some(AttentionKind::Permission),
        Status::Question => Some(AttentionKind::Question),
        Status::Finished => Some(AttentionKind::Finished),
        Status::Error => Some(AttentionKind::Error),
        Status::Working | Status::Compacting | Status::Paused => None,
    }
}

/// A hidden session shows once it needs the user: asking, or broken.
pub fn not_hidden(session: &Session) -> bool {
    !session.hidden || matches!(session.state, Perm | Error)
}

/// The sessions the list, the status panel and the "for you" count show: not those of a closed pipeline run (but the
/// `kept` ones, filed in a section), nor the hidden ones.
pub fn outside_ended_runs<'a>(sessions: impl IntoIterator<Item = &'a Session>, runs: &[TeamRun], kept: &HashSet<&str>) -> Vec<&'a Session> {
    // whether each run is closed
    let closed: HashMap<&str, bool> = runs.iter().map(|run| (run.id.as_str(), run.ended == Some(true) && !kept.contains(run.id.as_str()))).collect();
    sessions
        .into_iter()
        .filter(|&session| not_hidden(session) && session.team.as_ref().is_none_or(|team| closed.get(team.run_id.as_str()).map_or(session.state != Closed, |closed| !closed)))
        .collect()
}

/// The sessions of a run, its lead first.
pub fn run_sessions<'a>(run: &TeamRun, by_id: &HashMap<&str, &'a Session>) -> Vec<&'a Session> {
    let members = run.members.iter().filter_map(|member| member.session_id.as_deref());
    run.lead_session_id.as_deref().into_iter().chain(members).filter_map(|id| by_id.get(id).copied()).collect()
}

/// "Your turn": the sessions outside the runs, then one line for each run that calls the user.
pub fn user_queue<'a>(all: impl IntoIterator<Item = &'a Session>, runs: &[TeamRun], seen: &Seen, reason: impl Fn(&TeamRun) -> RunReason) -> Vec<AttentionItem<'a>> {
    let all: Vec<&Session> = all.into_iter().collect();
    let by_id: HashMap<&str, &Session> = all.iter().map(|&session| (session.id.as_str(), session)).collect();
    let live: Vec<(&TeamRun, Vec<&Session>)> =
        runs.iter().filter(|run| run.ended != Some(true)).map(|run| (run, run_sessions(run, &by_id))).filter(|(_, own)| !own.is_empty()).collect();
    let known: HashSet<&str> = live.iter().map(|(run, _)| run.id.as_str()).collect();
    let alone = outside_ended_runs(all, runs, &HashSet::new()).into_iter().filter(|session| session.team.as_ref().is_none_or(|team| !known.contains(team.run_id.as_str())));
    let mut queue = attention_queue(alone, seen);
    queue.retain(concerns_user);
    for (run, own) in live {
        let reason = reason(run);
        let calls = reason.needs_user() || matches!(reason, RunReason::Finished | RunReason::Failed);
        if let Some(kind) = attention_of(run_status(reason)).filter(|_| calls) {
            queue.push(AttentionItem { session: own[0], kind });
        }
    }
    queue
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPlace {
    Active,
    Resting,
    Automata,
}

/// Put away by the user, or stopped with nothing left to read.
pub fn is_at_rest(session: &Session, seen: &Seen) -> bool {
    session.resting || (matches!(session.state, Closed | Done | Error) && attention_kind(session, seen).is_none())
}

/// A room's sessions: those of the triggers are apart. For the resting one, one group, the oldest first; else what
/// waits for the user, who works, then who is ready.
pub fn state_groups<'a>(all: impl IntoIterator<Item = &'a Session>, seen: &Seen, place: SessionPlace) -> Vec<Vec<&'a Session>> {
    let oldest = |a: &&Session, b: &&Session| a.created_at.total_cmp(&b.created_at);
    let own = all.into_iter().filter(|session| (place == SessionPlace::Automata) == session.trigger.is_some());
    if place == SessionPlace::Resting {
        let mut resting: Vec<&Session> = own.filter(|session| is_at_rest(session, seen)).collect();
        resting.sort_by(oldest);
        return vec![resting];
    }
    let sessions: Vec<&Session> = own.filter(|session| !is_at_rest(session, seen)).collect();
    let queue: Vec<&Session> = attention_queue(sessions.iter().copied(), seen).iter().map(|item| item.session).collect();
    let mut rest: Vec<&Session> = sessions.into_iter().filter(|session| attention_kind(session, seen).is_none()).collect();
    rest.sort_by(oldest);
    let working = rest.iter().copied().filter(|session| is_working(session)).collect();
    let ready = rest.into_iter().filter(|session| session.state == Wait && !is_working(session)).collect();
    vec![queue, working, ready]
}

pub fn resting_sessions<'a>(all: &'a [Session], runs: &[TeamRun], seen: &Seen, kept: &HashSet<&str>) -> Vec<&'a Session> {
    let own = outside_ended_runs(all.iter().filter(|session| session.trigger.is_none()), runs, kept);
    state_groups(own, seen, SessionPlace::Resting).remove(0)
}
