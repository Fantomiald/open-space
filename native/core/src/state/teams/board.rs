//! The board of the triggers (`src/state/trigger-board.ts`): how the last runs ended, and what to look at.

use std::collections::HashMap;

use super::triggers::{RunStatus, run_status};
use crate::protocol::{RunSource, Session, Trigger, TriggerKind, TriggerRun};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunTone {
    Ok,
    Capped,
    Bad,
    Ask,
    Live,
    Idle,
}

pub fn tone_of(status: RunStatus) -> RunTone {
    use RunStatus as S;
    match status {
        S::Succeeded | S::Done => RunTone::Ok,
        S::Capped | S::Limited => RunTone::Capped,
        S::Errored | S::Failed | S::Missed | S::Unfinished => RunTone::Bad,
        S::Working | S::Script => RunTone::Live,
        S::Asking => RunTone::Ask,
        S::Queued | S::Seat | S::Cancelled | S::Skipped | S::Nothing => RunTone::Idle,
    }
}

/// The sessions by id, to find the one of each run.
struct Sessions<'a>(HashMap<&'a str, &'a Session>);

impl<'a> Sessions<'a> {
    fn of(sessions: &'a [Session]) -> Self {
        Self(sessions.iter().map(|session| (session.id.as_str(), session)).collect())
    }

    fn status(&self, run: &TriggerRun) -> RunStatus {
        run_status(run, run.session_id.as_deref().and_then(|id| self.0.get(id).copied()))
    }

    fn tone(&self, run: &TriggerRun) -> RunTone {
        tone_of(self.status(run))
    }
}

fn counted(run: &TriggerRun) -> bool {
    run.source != RunSource::Test
}

/// The tone of each trigger's last run, tests left out.
pub fn last_tones<'a>(runs: &'a [TriggerRun], sessions: &[Session]) -> HashMap<&'a str, RunTone> {
    let sessions = Sessions::of(sessions);
    let mut tones = HashMap::new();
    for run in runs.iter().filter(|run| counted(run)) {
        tones.entry(run.trigger_id.as_str()).or_insert_with(|| sessions.tone(run));
    }
    tones
}

/// The run whose script is at work: it has no session to say so.
pub fn script_run_of<'a>(runs: &'a [TriggerRun], trigger: &str) -> Option<&'a TriggerRun> {
    runs.iter().find(|run| run.trigger_id == trigger && run_status(run, None) == RunStatus::Script)
}

pub fn needs_check(tone: Option<RunTone>) -> bool {
    matches!(tone, Some(RunTone::Capped | RunTone::Bad))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardFilter {
    All,
    Cron,
    Webhook,
    Paused,
    Check,
}

pub const FILTERS: [BoardFilter; 5] = [BoardFilter::All, BoardFilter::Cron, BoardFilter::Webhook, BoardFilter::Paused, BoardFilter::Check];

pub fn matches_filter(filter: BoardFilter, trigger: &Trigger, tone: Option<RunTone>) -> bool {
    match filter {
        BoardFilter::All => true,
        BoardFilter::Cron => trigger.input.kind == TriggerKind::Cron,
        BoardFilter::Webhook => trigger.input.kind == TriggerKind::Webhook,
        BoardFilter::Paused => !trigger.input.enabled,
        BoardFilter::Check => needs_check(tone),
    }
}

/// What the sessions of a trigger are doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Perm,
    Work,
}

/// Why a trigger is watched, the most pressing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WatchKind {
    Ask,
    Check,
    Work,
}

pub fn watch_of(busy: Option<Busy>, tone: Option<RunTone>) -> Option<WatchKind> {
    match busy {
        Some(Busy::Perm) => Some(WatchKind::Ask),
        _ if needs_check(tone) => Some(WatchKind::Check),
        busy => busy.map(|_| WatchKind::Work),
    }
}
