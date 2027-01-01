//! The runs as a list (`src/state/team-runs.ts`): where each stands, the days they are under, and what each is at.

use jiff::tz::TimeZone;

use super::graph::LEAD;
use super::runs::{RunReason, Seen, last_sentence, run_progress};
use crate::protocol::{MemberStep, Session, TeamRun, TeamRunMember, TeamWait};
use crate::rules::js;
use crate::rules::usage::day_of;
use crate::words::t;

/// Where a run stands, in the order they are shown in: those that wait for the user first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Ask,
    Work,
    Halted,
    Failed,
    Done,
}

fn all_done(run: &TeamRun) -> bool {
    run.members.iter().all(|member| member.step == MemberStep::Done)
}

fn ended(run: &TeamRun) -> bool {
    run.ended == Some(true)
}

pub fn run_kind(run: &TeamRun, sessions: &[Session], seen: &Seen) -> RunKind {
    if run.error.is_some() {
        return RunKind::Failed;
    }
    if ended(run) {
        return if all_done(run) { RunKind::Done } else { RunKind::Halted };
    }
    match run_progress(run, sessions, seen).reason {
        reason if reason.needs_user() => RunKind::Ask,
        RunReason::Halted => RunKind::Halted,
        RunReason::Failed => RunKind::Failed,
        reason if all_done(run) && reason != RunReason::Working => RunKind::Done,
        _ => RunKind::Work,
    }
}

/// The step a run waits for the user's own go on.
pub fn awaited(run: &TeamRun) -> Option<&TeamRunMember> {
    let wait = |member: &TeamRunMember| run.crew.as_ref().and_then(|crew| crew.members.iter().find(|each| each.id == member.member_id)).and_then(|each| each.wait.as_ref());
    let asks = |member: &&TeamRunMember| member.step == MemberStep::Ready && matches!(wait(member), None | Some(TeamWait::You { .. }));
    (!ended(run) && run.halted != Some(true)).then(|| run.members.iter().find(asks)).flatten()
}

/// The runs under one title: `day` none for those under way.
#[derive(Debug, PartialEq)]
pub struct RunDay<'a> {
    pub day: Option<String>,
    pub runs: Vec<&'a TeamRun>,
}

/// Those under way, then the others by the day they started, the last one first.
pub fn run_days<'a>(runs: &[&'a TeamRun], kind_of: impl Fn(&TeamRun) -> RunKind, query: &str, zone: &TimeZone) -> Vec<RunDay<'a>> {
    let wanted = js::trim(query).to_lowercase();
    let says = |run: &TeamRun| {
        let names = run.members.iter().filter_map(|member| member.name.as_deref());
        [run.task.as_str(), &run.team_name].into_iter().chain(names).collect::<Vec<_>>().join(" ").to_lowercase().contains(&wanted)
    };
    let mut shown: Vec<(&TeamRun, RunKind)> = runs.iter().filter(|run| wanted.is_empty() || says(run)).map(|run| (*run, kind_of(run))).collect();
    shown.sort_by(|a, b| b.0.at.total_cmp(&a.0.at));
    let (open, over): (Vec<_>, Vec<_>) = shown.into_iter().partition(|(run, kind)| !ended(run) && run.error.is_none() && *kind != RunKind::Done);
    let (asking, others): (Vec<_>, Vec<_>) = open.into_iter().partition(|(_, kind)| *kind == RunKind::Ask);
    let first: Vec<&TeamRun> = asking.into_iter().chain(others).map(|(run, _)| run).collect();
    let mut days = if first.is_empty() { vec![] } else { vec![RunDay { day: None, runs: first }] };
    for (run, _) in over {
        let day = Some(day_of(run.at, zone));
        match days.last_mut().filter(|last| last.day == day) {
            Some(last) => last.runs.push(run),
            None => days.push(RunDay { day, runs: vec![run] }),
        }
    }
    days
}

/// What a run is at, in words.
pub fn run_stage(run: &TeamRun, sessions: &[Session], seen: &Seen) -> String {
    let words = &t().teams;
    let lead = run.lead_name.as_deref().unwrap_or(words.lead);
    let name_of = |id: &str| run.members.iter().find(|member| member.member_id == id && id != LEAD).and_then(|member| member.name.as_deref()).unwrap_or(lead).to_owned();
    if let Some(error) = &run.error {
        return error.clone();
    }
    let kind = run_kind(run, sessions, seen);
    let done = run.members.iter().filter(|member| member.step == MemberStep::Done).count();
    if ended(run) || kind == RunKind::Done {
        return (words.pipes.progress)(done as f64, run.members.len() as f64);
    }
    let go = awaited(run).filter(|_| kind == RunKind::Ask);
    let label = go.and_then(|go| {
        let member = run.crew.as_ref()?.members.iter().find(|member| member.id == go.member_id)?;
        match &member.wait {
            Some(TeamWait::You { label }) => label.clone().filter(|label| !label.is_empty()).map(|label| (words.page.runs.says)(&name_of(&go.member_id), &label)),
            _ => None,
        }
    });
    if let Some(label) = label {
        return label;
    }
    let progress = run_progress(run, sessions, seen);
    let names = progress.members.iter().map(|id| name_of(id)).collect::<Vec<_>>().join(", ");
    let said = &words.list.progress;
    match progress.reason {
        RunReason::Permission => return (said.permission)(&names),
        RunReason::Question => return (said.question)(&names),
        RunReason::Go => return (said.go)(&names),
        RunReason::Blocked => return (said.blocked)(&names),
        RunReason::Interrupted => return (said.interrupted)(&names),
        RunReason::Answer => return (said.answer)(&names),
        RunReason::Ko => return (said.ko)(&names),
        RunReason::Failed => return (said.failed)(&names),
        RunReason::Halted => return (said.halted)(),
        RunReason::Waiting => return (said.waiting)(&names),
        RunReason::Finished => return (said.finished)(),
        RunReason::Resting => return (said.resting)(),
        RunReason::Working => {}
    }
    let working: Vec<&TeamRunMember> = run.members.iter().filter(|member| member.step == MemberStep::Started).collect();
    let names: Vec<String> = working.iter().map(|member| name_of(&member.member_id)).collect();
    if names.len() > 1 {
        return (words.salon.typing)(&names);
    }
    let (id, name) = match working.first() {
        Some(member) => (member.session_id.as_ref(), names[0].as_str()),
        None => (run.lead_session_id.as_ref(), lead),
    };
    let session = id.and_then(|id| sessions.iter().find(|session| session.id == *id));
    let said = session.map(|session| last_sentence(session.last_words.as_deref().unwrap_or(&session.last_message), 140)).unwrap_or_default();
    if said.is_empty() { (words.salon.typing)(&[name.to_owned()]) } else { (words.page.runs.says)(name, &said) }
}
