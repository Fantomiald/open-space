//! What waited, failed and finished while the user was away (src/state/recap.ts). How a pipeline run stands and how a
//! trigger's run ended are worked out with the pipelines and the automations: they are given (`reason`, `judge`).

use std::collections::{HashMap, HashSet};

use super::queue::{AttentionKind, Seen, display_name, is_working};
use super::status::{RunReason, not_hidden, run_sessions, user_queue};
use crate::protocol::{Absence, PermissionPrompt, Question, RunSource, Session, TeamRun, Trigger, TriggerRun};
use crate::rules::js;

const DAY: f64 = 86_400_000.0;
const MAX_OPTIONS: usize = 4;
const MAX_DETAIL: usize = 220;
const FINISHED_TO_OPEN: usize = 3;

#[derive(Debug)]
pub enum AskKind<'a> {
    Question {
        prompt: &'a PermissionPrompt,
        question: &'a Question,
    },
    Permission {
        prompt: &'a PermissionPrompt,
    },
    /// answered in the session: `reason` says whether a question or a permission
    Elsewhere {
        reason: AttentionKind,
        text: &'a str,
    },
    Pending {
        items: Vec<&'a str>,
    },
}

#[derive(Debug)]
pub struct RecapAsk<'a> {
    pub session: &'a Session,
    pub name: &'a str,
    pub at: f64,
    pub kind: AskKind<'a>,
}

#[derive(Debug)]
pub enum Failure<'a> {
    Session(&'a Session),
    /// the last run of a trigger, and its session when it is still there
    Run {
        trigger: &'a Trigger,
        run: &'a TriggerRun,
        session_id: Option<&'a str>,
    },
}

#[derive(Debug)]
pub struct RecapFailure<'a> {
    pub name: &'a str,
    pub at: f64,
    pub what: Failure<'a>,
}

#[derive(Debug)]
pub struct RecapFinished<'a> {
    pub session: &'a Session,
    pub name: &'a str,
    pub at: f64,
    pub result: Option<&'a str>,
}

/// At work now, a pipeline's run once, under its own name.
#[derive(Debug)]
pub struct RecapWorking<'a> {
    pub session: &'a Session,
    pub name: &'a str,
    pub at: f64,
}

#[derive(Debug, Default)]
pub struct Recap<'a> {
    pub working: Vec<RecapWorking<'a>>,
    pub asks: Vec<RecapAsk<'a>>,
    pub failures: Vec<RecapFailure<'a>>,
    pub finished: Vec<RecapFinished<'a>>,
    pub quiet_triggers: usize,
}

/// How a trigger's run ended, for the recap: one to check (capped or bad), one that went well, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunVerdict {
    Failed,
    Ok,
    Other,
}

/// `'f`: `reason` and `judge` are only asked while the recap is made.
pub struct RecapInput<'a, 'f> {
    pub sessions: &'a [Session],
    pub team_runs: &'a [TeamRun],
    pub seen: &'a Seen,
    pub triggers: &'a [Trigger],
    pub runs: &'a [TriggerRun],
    /// the keys ([`run_key`]) of the failed runs put away
    pub dismissed: &'a [String],
    pub absence: Absence,
    pub reason: &'f dyn Fn(&TeamRun) -> RunReason,
    pub judge: &'f dyn Fn(&TriggerRun, Option<&Session>) -> RunVerdict,
}

/// The day before `now`, in milliseconds: the absence when the server knows none.
pub fn last_day(now: f64) -> Absence {
    Absence { from: now - DAY, to: now }
}

pub fn run_key(run: &TriggerRun) -> String {
    format!("{}:{}", run.trigger_id, run.at)
}

/// A request shown whole, so that it is allowed from the recap knowing all of it: short, on one line, nothing cut and
/// no run of spaces pushing its end out of sight.
pub fn allowed_here(prompt: &PermissionPrompt) -> bool {
    let detail = prompt.detail.as_str();
    let hidden = |pair: (char, char)| js::is_space(pair.0) && js::is_space(pair.1);
    prompt.questions.is_none()
        && prompt.secrets.is_none()
        && prompt.keys.is_none()
        && prompt.diff.is_none()
        && !js::trim(detail).is_empty()
        && js::len(detail) <= MAX_DETAIL
        && !detail.ends_with('…')
        && !detail.contains(['\r', '\n', '\t'])
        && !detail.chars().zip(detail.chars().skip(1)).any(hidden)
}

/// The one question with one choice among a few, answered from the recap.
pub fn answered_here(prompt: &PermissionPrompt) -> Option<&Question> {
    match prompt.questions.as_deref() {
        Some([only]) if !only.multi_select && (1..=MAX_OPTIONS).contains(&only.options.len()) => Some(only),
        _ => None,
    }
}

fn ask_of<'a>(session: &'a Session, name: &'a str, reason: AttentionKind) -> RecapAsk<'a> {
    let prompt = session.permissions.first();
    let kind = match prompt {
        Some(prompt) if allowed_here(prompt) => AskKind::Permission { prompt },
        _ if let Some((prompt, question)) = prompt.and_then(|prompt| Some((prompt, answered_here(prompt)?))) => AskKind::Question { prompt, question },
        _ => {
            let question = prompt.and_then(|prompt| prompt.questions.as_ref()?.first()).map(|question| question.question.as_str());
            AskKind::Elsewhere { reason, text: question.or_else(|| prompt?.reason.as_deref()).unwrap_or_default() }
        }
    };
    RecapAsk { session, name, at: session.state_since, kind }
}

fn name_of(session: &Session) -> &str {
    display_name(&session.name, session.title.as_deref())
}

pub fn recap_of<'a>(input: &RecapInput<'a, '_>) -> Recap<'a> {
    let during = |at: f64| at >= input.absence.from && at <= input.absence.to;
    let by_id: HashMap<&str, &'a Session> = input.sessions.iter().map(|session| (session.id.as_str(), session)).collect();
    let shown: Vec<&'a Session> = input.sessions.iter().filter(|session| not_hidden(session)).collect();
    // each line of "your turn", a run's under its own name and on the agent that asks
    let queue: Vec<(AttentionKind, &'a Session, &'a str)> = user_queue(shown.iter().copied(), input.team_runs, input.seen, input.reason)
        .into_iter()
        .map(|item| {
            let team = item.session.team.as_ref().and_then(|team| input.team_runs.iter().find(|run| run.id == team.run_id));
            let asking = team.and_then(|run| run_sessions(run, &by_id).into_iter().find(|each| !each.permissions.is_empty()));
            (item.kind, asking.unwrap_or(item.session), team.map_or_else(|| name_of(item.session), |run| run.team_name.as_str()))
        })
        .collect();

    let asked_of_user = |kind: AttentionKind| matches!(kind, AttentionKind::Question | AttentionKind::Permission);
    let mut asks: Vec<RecapAsk> = queue.iter().filter(|(kind, ..)| asked_of_user(*kind)).map(|&(kind, session, name)| ask_of(session, name, kind)).collect();
    asks.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut listed: HashSet<&str> = asks.iter().map(|ask| ask.session.id.as_str()).collect();
    let mut pending: Vec<RecapAsk> = shown
        .iter()
        .filter(|&&session| !listed.contains(session.id.as_str()) && !is_working(session))
        .filter_map(|&session| {
            let since: Vec<_> = session.pending.iter().flatten().filter(|item| during(item.since)).collect();
            let at = since.iter().map(|item| item.since).reduce(f64::min)?;
            let items = since.iter().map(|item| item.text.as_str()).collect();
            Some(RecapAsk { session, name: name_of(session), at, kind: AskKind::Pending { items } })
        })
        .collect();
    pending.sort_by(|a, b| a.at.total_cmp(&b.at));
    listed.extend(pending.iter().map(|ask| ask.session.id.as_str()));
    asks.append(&mut pending);

    let mut runs_at_work = HashSet::new();
    let mut working: Vec<RecapWorking> = shown
        .iter()
        .filter(|&&session| is_working(session) && !listed.contains(session.id.as_str()))
        .filter(|session| session.team.as_ref().is_none_or(|team| runs_at_work.insert(team.run_id.as_str())))
        .map(|&session| {
            let run = session.team.as_ref().and_then(|team| input.team_runs.iter().find(|run| run.id == team.run_id));
            RecapWorking { session, name: run.map_or_else(|| name_of(session), |run| run.team_name.as_str()), at: session.busy_since.unwrap_or(session.state_since) }
        })
        .collect();
    working.sort_by(|a, b| b.at.total_cmp(&a.at));

    let mut failures: Vec<RecapFailure> = queue
        .iter()
        .filter(|(kind, session, _)| *kind == AttentionKind::Error && during(session.state_since) && !listed.contains(session.id.as_str()))
        .map(|&(_, session, name)| RecapFailure { name, at: session.state_since, what: Failure::Session(session) })
        .collect();
    listed.extend(failures.iter().filter_map(|failure| match failure.what {
        Failure::Session(session) => Some(session.id.as_str()),
        Failure::Run { .. } => None,
    }));
    let mut finished: Vec<RecapFinished> = queue
        .iter()
        .filter(|(kind, session, _)| *kind == AttentionKind::Finished && during(session.state_since) && !listed.contains(session.id.as_str()))
        .map(|&(_, session, name)| {
            let result = session.result.as_ref().filter(|result| result.turn == session.turns).map(|result| result.text.as_str());
            RecapFinished { session, name, at: session.state_since, result }
        })
        .collect();
    finished.sort_by(|a, b| b.at.total_cmp(&a.at));
    listed.extend(finished.iter().map(|each| each.session.id.as_str()));

    let mut quiet_triggers = 0;
    for trigger in input.triggers {
        let own = input.runs.iter().filter(|run| run.trigger_id == trigger.id && run.source != RunSource::Test);
        // the latest; the first told of two at the same time
        let Some(last) = own.reduce(|latest, run| if run.at > latest.at { run } else { latest }) else { continue };
        if !during(last.at) || last.session_id.as_deref().is_some_and(|id| listed.contains(id)) {
            continue;
        }
        let session = last.session_id.as_deref().and_then(|id| by_id.get(id).copied());
        match (input.judge)(last, session) {
            RunVerdict::Failed if !input.dismissed.contains(&run_key(last)) => {
                failures.push(RecapFailure {
                    name: &trigger.input.name,
                    at: last.at,
                    what: Failure::Run { trigger, run: last, session_id: session.map(|session| session.id.as_str()) },
                });
            }
            RunVerdict::Ok => quiet_triggers += 1,
            RunVerdict::Failed | RunVerdict::Other => {}
        }
    }
    failures.sort_by(|a, b| b.at.total_cmp(&a.at));
    Recap { working, asks, failures, finished, quiet_triggers }
}

pub fn recap_empty(recap: &Recap) -> bool {
    recap.asks.is_empty() && recap.failures.is_empty() && recap.finished.is_empty()
}

pub fn worth_opening(recap: &Recap) -> bool {
    !recap.asks.is_empty() || !recap.failures.is_empty() || recap.finished.len() >= FINISHED_TO_OPEN
}
