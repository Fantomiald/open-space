//! The board of the triggers (`src/state/trigger-board.ts`): what the week did, what to look at, and the day around
//! now. The clock and the time zone are given.

use std::cmp::Ordering;
use std::collections::HashMap;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::triggers::{RunStatus, next_start, run_status};
use crate::protocol::{RunSource, Session, Trigger, TriggerKind, TriggerRun};

/// A day, in milliseconds.
pub const DAY: f64 = 86_400_000.0;
const HOUR: f64 = 3_600_000.0;
const WEEK: f64 = 7.0 * DAY;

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

fn success_of(tones: impl Iterator<Item = RunTone>) -> Option<i32> {
    let (ok, all) = tones.fold((0_u32, 0_u32), |(ok, all), tone| match tone {
        RunTone::Ok => (ok + 1, all + 1),
        RunTone::Capped | RunTone::Bad => (ok, all + 1),
        _ => (ok, all),
    });
    (all > 0).then(|| (f64::from(ok) / f64::from(all) * 100.0).round() as i32)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Next {
    pub at: f64,
    /// how many start then
    pub count: usize,
}

#[derive(Debug, PartialEq)]
pub struct BoardStats {
    pub runs: usize,
    pub capped: usize,
    pub success: Option<i32>,
    pub trend: Option<i32>,
    pub check: usize,
    pub next: Option<Next>,
}

/// When an enabled trigger starts next.
fn start_of(trigger: &Trigger, after: f64, zone: &TimeZone) -> Option<f64> {
    let input = &trigger.input;
    next_start(&input.kind, &input.cron, after, zone).flatten().filter(|_| input.enabled)
}

pub fn board_stats(triggers: &[Trigger], runs: &[TriggerRun], sessions: &[Session], now: f64, zone: &TimeZone) -> BoardStats {
    let tones = last_tones(runs, sessions);
    let by_id = Sessions::of(sessions);
    let between = |from: f64, to: f64| runs.iter().filter(move |run| counted(run) && run.at > from && run.at <= to);
    let week: Vec<RunTone> = between(now - WEEK, now).map(|run| by_id.tone(run)).collect();
    let success = success_of(week.iter().copied());
    let previous = success_of(between(now - 2.0 * WEEK, now - WEEK).map(|run| by_id.tone(run)));
    let starts: Vec<f64> = triggers.iter().filter_map(|trigger| start_of(trigger, now, zone)).collect();
    let first = starts.iter().copied().reduce(f64::min);
    BoardStats {
        runs: week.len(),
        capped: week.iter().filter(|&&tone| tone == RunTone::Capped).count(),
        success,
        trend: success.zip(previous).map(|(success, previous)| success - previous),
        check: triggers.iter().filter(|trigger| needs_check(tones.get(trigger.id.as_str()).copied())).count(),
        next: first.map(|at| Next { at, count: starts.iter().filter(|&&each| each == at).count() }),
    }
}

fn instant(at: f64) -> Timestamp {
    Timestamp::from_millisecond(at as i64).unwrap_or_default()
}

fn local_day(at: f64, zone: &TimeZone) -> Date {
    zone.to_datetime(instant(at)).date()
}

/// How many days of the calendar before now.
fn days_back(at: f64, now: f64, zone: &TimeZone) -> i64 {
    local_day(at, zone).until(local_day(now, zone)).map_or(i64::MAX, |span| span.get_days().into())
}

/// The runs of each of the last seven days, today last.
pub fn week_bars(runs: &[TriggerRun], now: f64, zone: &TimeZone) -> [u32; 7] {
    let mut counts = [0; 7];
    for run in runs.iter().filter(|run| counted(run) && run.at <= now) {
        if let back @ 0..7 = days_back(run.at, now, zone) {
            counts[6 - back as usize] += 1;
        }
    }
    counts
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

/// The worst end of a trigger's runs on each of the last `days` days, today last.
pub fn day_tones(runs: &[TriggerRun], trigger: &str, sessions: &[Session], now: f64, days: usize, zone: &TimeZone) -> Vec<Option<RunTone>> {
    const WORST: [RunTone; 5] = [RunTone::Bad, RunTone::Capped, RunTone::Ask, RunTone::Live, RunTone::Ok];
    let sessions = Sessions::of(sessions);
    let mut found = vec![Vec::new(); days];
    for run in runs.iter().filter(|run| run.trigger_id == trigger && counted(run)) {
        let index = days as i64 - 1 - days_back(run.at, now, zone);
        if let Some(day) = usize::try_from(index).ok().and_then(|index| found.get_mut(index)) {
            day.push(sessions.tone(run));
        }
    }
    found.iter().map(|tones| WORST.into_iter().find(|tone| tones.contains(tone))).collect()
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardSort {
    Next,
    Name,
}

/// `compare` sorts names as `localeCompare` does.
pub fn sort_triggers<'a>(triggers: &'a [Trigger], sort: BoardSort, now: f64, zone: &TimeZone, compare: impl Fn(&String, &String) -> Ordering) -> Vec<&'a Trigger> {
    // those that never start after those that will, the paused ones last
    let rank = |trigger: &Trigger| match sort {
        BoardSort::Name => 0.0,
        BoardSort::Next if !trigger.input.enabled => f64::INFINITY,
        BoardSort::Next => start_of(trigger, now, zone).unwrap_or(f64::MAX),
    };
    let mut ranked: Vec<(f64, &Trigger)> = triggers.iter().map(|trigger| (rank(trigger), trigger)).collect();
    ranked.sort_by(|(a, first), (b, second)| a.total_cmp(b).then_with(|| compare(&first.input.name, &second.input.name)));
    ranked.into_iter().map(|(_, trigger)| trigger).collect()
}

/// The last five runs of a trigger, oldest first, the missing ones before.
pub fn last_five(runs: &[TriggerRun], trigger: &str, sessions: &[Session]) -> [Option<RunStatus>; 5] {
    let sessions = Sessions::of(sessions);
    let mut five = [None; 5];
    let own = runs.iter().filter(|run| run.trigger_id == trigger && counted(run));
    for (slot, run) in five.iter_mut().rev().zip(own) {
        *slot = Some(sessions.status(run));
    }
    five
}

/// A run, or a start to come, on the track of the day.
#[derive(Debug, Clone, PartialEq)]
pub struct DayMark {
    pub at: f64,
    /// none for a start to come
    pub tone: Option<RunTone>,
    pub trigger_id: String,
    pub status: Option<RunStatus>,
    /// from 0 to 1 along the track, the same for the marks that stand together
    pub left: f64,
    /// the place among those
    pub index: u32,
}

const MAX_PLANNED: usize = 48;

/// The runs of the last `span` and the starts of the next one.
pub fn day_marks(triggers: &[Trigger], runs: &[TriggerRun], sessions: &[Session], now: f64, span: f64, zone: &TimeZone) -> Vec<DayMark> {
    let (start, end) = (now - span, now + span);
    let sessions = Sessions::of(sessions);
    let mark = |at, trigger_id: &str, status: Option<RunStatus>| DayMark { at, tone: status.map(tone_of), trigger_id: trigger_id.to_owned(), status, left: 0.0, index: 0 };
    let past = runs.iter().filter(|run| counted(run) && run.at >= start && run.at <= now).map(|run| mark(run.at, &run.trigger_id, Some(sessions.status(run))));
    let mut marks: Vec<DayMark> = past.collect();
    for trigger in triggers {
        let times = std::iter::successors(start_of(trigger, now, zone), |&at| start_of(trigger, at, zone));
        marks.extend(times.take_while(|&at| at <= end).take(MAX_PLANNED).map(|at| mark(at, &trigger.id, None)));
    }
    marks.sort_by(|a, b| a.at.total_cmp(&b.at));
    let gap = span / 72.0;
    let (mut cluster, mut index) = (f64::NEG_INFINITY, 0);
    for mark in &mut marks {
        if mark.at - cluster > gap * f64::from(index + 1) {
            (cluster, index) = (mark.at, 0);
        } else {
            index += 1;
        }
        (mark.left, mark.index) = ((cluster - start) / (end - start), index);
    }
    marks
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    pub at: f64,
    pub hour: i8,
    pub left: f64,
}

/// The hours written under the track: those of the day that `every` divides.
pub fn day_ticks(now: f64, span: f64, every: i8, zone: &TimeZone) -> Vec<Tick> {
    let (start, end) = (now - span, now + span);
    let local = |at: f64| zone.to_datetime(instant(at));
    let into = local(start);
    let past_the_hour = f64::from(into.minute()) * 60_000.0 + f64::from(into.second()) * 1000.0 + f64::from(into.millisecond());
    let hours = std::iter::successors(Some(start - past_the_hour + HOUR), |at| Some(at + HOUR)).take_while(|&at| at < end);
    let tick = |at: f64| {
        let hour = local(at).hour();
        (hour % every == 0).then_some(Tick { at, hour, left: (at - start) / (end - start) })
    };
    hours.filter_map(tick).collect()
}
