//! What Claude Code planned to do later on its own (ScheduleWakeup of /loop, CronCreate): it lives only in its process, so
//! the process is kept until then. Pure functions, no clock of their own.

use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::Serialize;
use shared::lists::js;

/// Something the session's agent planned to do later on its own, once the tool call that plans it went through.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleChange {
    Wakeup { seconds: f64 },
    WakeupStop,
    Cron { cron: String, recurring: bool },
    CronDelete,
}

/// Until when each planned wake-up may still come, epoch ms: the /loop's next one, and one per cron job.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schedules {
    pub wake_at: f64,
    pub crons: Vec<f64>,
}

const MINUTE: f64 = 60_000.0;
/// Claude Code expires a recurring job after 7 days, and clamps a wake-up between 1 min and 1 h
const RECURRING_MS: f64 = 7.0 * 24.0 * 60.0 * MINUTE;
const ONCE_FALLBACK_MS: f64 = 24.0 * 60.0 * MINUTE;

pub fn apply_schedule(schedules: &Schedules, change: &ScheduleChange, now: f64, zone: &TimeZone) -> Schedules {
    let mut next = schedules.clone();
    match change {
        ScheduleChange::Wakeup { seconds } => next.wake_at = now + seconds.clamp(60.0, 3600.0) * 1000.0,
        ScheduleChange::WakeupStop => next.wake_at = 0.0,
        ScheduleChange::Cron { cron, recurring } => {
            next.crons.push(if *recurring { now + RECURRING_MS } else { once_at(cron, now, zone).unwrap_or(now + ONCE_FALLBACK_MS) });
        }
        // the deleted job is not known by its id here: the one held the longest goes (a recurring one before a one-shot)
        ScheduleChange::CronDelete => {
            next.crons.sort_by(f64::total_cmp);
            next.crons.pop();
        }
    }
    next
}

/// The times still to come.
fn to_come(schedules: &Schedules, now: f64) -> impl Iterator<Item = f64> {
    std::iter::once(schedules.wake_at).chain(schedules.crons.iter().copied()).filter(move |at| *at > now)
}

/// The latest moment something planned may still wake the session up (0: nothing is planned any more).
pub fn scheduled_until(schedules: &Schedules, now: f64) -> f64 {
    to_come(schedules, now).fold(0.0, f64::max)
}

/// How many planned wake-ups are still to come.
pub fn pending_schedules(schedules: &Schedules, now: f64) -> usize {
    to_come(schedules, now).count()
}

/// `new Date(year, month - 1, day, hour, minute)`: a field past its end goes on into the next one, an hour the clock skips
/// is read after it, and one it repeats is taken the first time. None past the dates jiff counts.
fn local(year: i16, [minute, hour, day, month]: [i64; 4], zone: &TimeZone) -> Option<f64> {
    // added one at a time: the parts of a jiff span all have the same sign, and day 0 is one back
    let spans = [Span::new().try_months(month - 1), Span::new().try_days(day - 1), Span::new().try_hours(hour), Span::new().try_minutes(minute)];
    let mut at: DateTime = date(year, 1, 1).at(0, 0, 0, 0);
    for span in spans {
        at = at.checked_add(span.ok()?).ok()?;
    }
    Some(zone.to_ambiguous_timestamp(at).compatible().ok()?.as_millisecond() as f64)
}

/// The time a one-shot job runs ("30 14 28 2 *": minute, hour, day and month pinned, in local time), the next one from
/// `now`; None when the expression does not pin them. Claude Code may run it up to 90 s early.
pub fn once_at(cron: &str, now: f64, zone: &TimeZone) -> Option<f64> {
    let mut fields = js::trim(cron).split(js::is_space).filter(|field| !field.is_empty());
    let mut pinned = || fields.next().filter(|field| field.bytes().all(|byte| byte.is_ascii_digit()))?.parse::<i64>().ok();
    let fields = [pinned()?, pinned()?, pinned()?, pinned()?];
    let year = zone.to_datetime(Timestamp::from_millisecond(now as i64).ok()?).year();
    let at = local(year, fields, zone)?;
    if at > now - MINUTE { Some(at) } else { local(year + 1, fields, zone) }
}

#[cfg(test)]
mod tests;
