//! shared/cron.ts: a cron expression of five fields (minute, hour, day of the month, month, day of the week), in local
//! time, as crontab reads it: "*", numbers, ranges "1-5", steps "*/15" or "1-30/5", lists "1,15". The day of the week
//! goes from 0 (Sunday) to 7 (Sunday again). When both day fields are restricted, a day matching either runs; when either
//! starts with "*" ("*/2" too), a day must match both (Vixie cron's rule).
//!
//! Times are milliseconds since 1970. The local time is the one of the zone given, turned into an instant as JavaScript's
//! `Date` does it: a time the clock skips moves forward, one it says twice is the first of the two.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};

use super::js;

/// The fields of an expression, each as the set of values it allows; `any_day` and `any_weekday`: it started with "*".
#[derive(Debug, Clone, PartialEq)]
pub struct Cron {
    pub minutes: BTreeSet<u8>,
    pub hours: BTreeSet<u8>,
    pub days: BTreeSet<u8>,
    pub months: BTreeSet<u8>,
    pub weekdays: BTreeSet<u8>,
    pub any_day: bool,
    pub any_weekday: bool,
}

const BOUNDS: [(u8, u8); 5] = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
/// The longest jump of the clock taken for a change of time (DST); a longer one is the clock set, or another time zone.
const MAX_SKIPPED_MINUTES: f64 = 180.0;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// `\d+`. As a float: a step of any length is one that goes past the end.
fn digits(text: &str) -> Option<f64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn parse_field(field: &str, (low, high): (u8, u8)) -> Option<BTreeSet<u8>> {
    let (low, high) = (f64::from(low), f64::from(high));
    let mut values = BTreeSet::new();
    for part in field.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(digits(step)?)),
            None => (part, None),
        };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (low, high),
            Some((from, to)) => (digits(from)?, digits(to)?),
            // "5/10" means from 5 to the end, by 10
            None => {
                let from = digits(range)?;
                (from, if step.is_some() { high } else { from })
            }
        };
        let step = step.unwrap_or(1.0);
        if step < 1.0 || from < low || to > high || from > to {
            return None;
        }
        let mut value = from;
        while value <= to {
            values.insert(value as u8);
            value += step;
        }
    }
    Some(values)
}

/// The expression read, or `None` when it is not five valid fields.
pub fn parse_cron(expression: &str) -> Option<Cron> {
    let fields: Vec<&str> = expression.split(js::is_space).filter(|field| !field.is_empty()).collect();
    let [minutes, hours, days, months, weekdays] = fields[..] else { return None };
    let (any_day, any_weekday) = (days.starts_with('*'), weekdays.starts_with('*'));
    let mut cron = Cron {
        minutes: parse_field(minutes, BOUNDS[0])?,
        hours: parse_field(hours, BOUNDS[1])?,
        days: parse_field(days, BOUNDS[2])?,
        months: parse_field(months, BOUNDS[3])?,
        weekdays: parse_field(weekdays, BOUNDS[4])?,
        any_day,
        any_weekday,
    };
    if cron.weekdays.contains(&7) {
        cron.weekdays.insert(0);
    }
    Some(cron)
}

pub fn is_cron(expression: &str) -> bool {
    parse_cron(expression).is_some()
}

/// The date and time `at` says on a clock set to UTC; `None` outside the years jiff counts.
fn civil(at: i64) -> Option<DateTime> {
    Timestamp::from_millisecond(at).ok().map(|instant| Offset::UTC.to_datetime(instant))
}

fn day_matches(cron: &Cron, date: DateTime) -> bool {
    let on_day = cron.days.contains(&date.day().unsigned_abs());
    let on_weekday = cron.weekdays.contains(&date.weekday().to_sunday_zero_offset().unsigned_abs());
    if cron.any_day || cron.any_weekday { on_day && on_weekday } else { on_day || on_weekday }
}

/// The local time at `at`, in milliseconds as if local time were UTC.
fn local_of(at: i64, zone: &TimeZone) -> i64 {
    let offset = Timestamp::from_millisecond(at).map_or(0, |instant| zone.to_offset(instant).seconds());
    at.saturating_add(i64::from(offset) * 1000)
}

/// The instant of a local time, counted as `local_of` counts it.
fn instant_of(local: i64, zone: &TimeZone) -> Option<i64> {
    zone.to_ambiguous_timestamp(civil(local)?).compatible().ok().map(Timestamp::as_millisecond)
}

/// The local wall-clock minute of `at`, counted from 1970 as if local time were UTC: the same number comes back in the
/// hour a change of time sets back, and the numbers of the hour it sets forward never come.
pub fn wall_minute_of(at: f64, zone: &TimeZone) -> f64 {
    (local_of(at as i64, zone) - at as i64).div_euclid(MINUTE) as f64 + minute_of(at)
}

fn wall_matches(cron: &Cron, wall: f64) -> bool {
    civil((wall as i64).saturating_mul(MINUTE)).is_some_and(|date| {
        cron.minutes.contains(&date.minute().unsigned_abs())
            && cron.hours.contains(&date.hour().unsigned_abs())
            && cron.months.contains(&date.month().unsigned_abs())
            && day_matches(cron, date)
    })
}

/// Whether the expression runs in the minute of `at` (local time).
pub fn cron_matches(cron: &Cron, at: f64, zone: &TimeZone) -> bool {
    wall_matches(cron, wall_minute_of(at, zone))
}

/// Whether the expression names a local minute the clock skipped between `from` and `to` (the hour a change of time sets
/// forward): crontab runs such a job at once rather than not at all, but one of every hour, which only goes on.
pub fn skipped_run_due(cron: &Cron, from: f64, to: f64, zone: &TimeZone) -> bool {
    if every_hour(cron) {
        return false;
    }
    let end = wall_minute_of(to, zone);
    let skipped = end - wall_minute_of(from, zone) - (minute_of(to) - minute_of(from));
    if skipped <= 0.0 || skipped > MAX_SKIPPED_MINUTES {
        return false;
    }
    (1..=skipped as u32).any(|back| wall_matches(cron, end - f64::from(back)))
}

/// Whether every hour of the day is in the expression: such a job runs again in the hour a change of time repeats, and
/// has none to catch up for the one it skips.
fn every_hour(cron: &Cron) -> bool {
    cron.hours.len() == 24
}

/// A minute a job ran at or is at: the minute of the epoch, and the one on the local clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockMinute {
    pub minute: f64,
    pub wall: f64,
}

/// Whether the local minute `now` already went by when the expression last ran (`fired`): the clock was set back, by a
/// change of time and no more, and the job is not one of every hour.
pub fn repeated_run(cron: &Cron, fired: ClockMinute, now: ClockMinute) -> bool {
    let back = now.minute - fired.minute - (now.wall - fired.wall);
    now.wall <= fired.wall && back <= MAX_SKIPPED_MINUTES && !every_hour(cron)
}

/// The start of the next minute after `from` when the expression runs, or `None` when none comes within about 5 years
/// ("0 0 31 2 *").
pub fn next_cron_run(cron: &Cron, from: f64, zone: &TimeZone) -> Option<f64> {
    let midnight = |date: i64| instant_of(local_of(date, zone).div_euclid(DAY) * DAY, zone);
    // as `setSeconds(0, 0)` then `setMinutes(minutes + 1)` of a `Date`, each through the local time
    let mut date = instant_of(local_of(from as i64, zone).div_euclid(MINUTE) * MINUTE, zone)?;
    date = instant_of(local_of(date, zone) + MINUTE, zone)?;
    let limit = from + (5 * 366 * DAY) as f64;
    while date as f64 <= limit {
        let local = local_of(date, zone);
        let now = civil(local)?;
        date = if !cron.months.contains(&now.month().unsigned_abs()) {
            // the first of the next month, at the same time of day until midnight is asked
            let next = now.date().last_of_month().tomorrow().ok()?.to_datetime(now.time());
            midnight(instant_of(Offset::UTC.to_timestamp(next).ok()?.as_millisecond(), zone)?)?
        } else if !day_matches(cron, now) {
            midnight(instant_of(local + DAY, zone)?)?
        } else if !cron.hours.contains(&now.hour().unsigned_abs()) {
            instant_of(local.div_euclid(HOUR) * HOUR + HOUR, zone)?
        } else if !cron.minutes.contains(&now.minute().unsigned_abs()) {
            instant_of(local + MINUTE, zone)?
        } else {
            return Some(date as f64);
        };
    }
    None
}

/// The minute `at` falls in, as a number that changes once a minute (local time is not needed: minutes are whole
/// everywhere).
pub fn minute_of(at: f64) -> f64 {
    (at / 60_000.0).floor()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    fn paris() -> TimeZone {
        TimeZone::get("Europe/Paris").expect("the tz database")
    }

    fn at(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> f64 {
        paris().to_timestamp(date(year, month, day).at(hour, minute, 0, 0)).expect("a time").as_millisecond() as f64
    }

    fn cron(expression: &str) -> Cron {
        parse_cron(expression).unwrap_or_else(|| panic!("{expression}"))
    }

    fn matches(cron: &Cron, at: f64) -> bool {
        cron_matches(cron, at, &paris())
    }

    fn next(cron: &Cron, from: f64) -> Option<f64> {
        next_cron_run(cron, from, &paris())
    }

    /// reads five fields, and refuses what crontab would
    #[test]
    fn reads_five_fields() {
        for good in ["* * * * *", "0 8 * * *", "*/15 9-18 * * 1-5", "0 0 1,15 * *", "5/10 * * * 7"] {
            assert!(is_cron(good), "{good}");
        }
        for bad in ["", "* * * *", "60 * * * *", "* 24 * * *", "* * 0 * *", "* * * 13 *", "* * * * 8", "*/0 * * * *", "5-1 * * * *", "a * * * *", "* * * * * *"] {
            assert!(!is_cron(bad), "{bad}");
        }
    }

    #[test]
    fn reads_a_field_as_the_typescript_does() {
        // white space of JavaScript around and between, a step beyond the range, a range with a step
        assert_eq!(cron("\u{feff}*/99999999999999999999999 1-9/4\t* * *\n").minutes, [0].into());
        assert_eq!(cron("* 1-9/4 * * *").hours, [1, 5, 9].into());
        for bad in ["1/2/3 * * * *", "*-5 * * * *", "1- * * * *", "+1 * * * *", "١ * * * *", "1,, * * * *"] {
            assert!(!is_cron(bad), "{bad}");
        }
    }

    /// matches the minutes it names, in local time
    #[test]
    fn matches_the_minutes_it_names() {
        let weekdays = cron("0 8 * * 1-5");
        assert!(matches(&weekdays, at(2026, 11, 9, 8, 0)), "a Monday at 8:00");
        assert!(!matches(&weekdays, at(2026, 11, 9, 8, 1)));
        assert!(!matches(&weekdays, at(2026, 11, 8, 8, 0)), "a Sunday");
        assert!(matches(&cron("* * * * 7"), at(2026, 11, 8, 3, 3)), "7 is Sunday too");
    }

    /// runs a day matching either day field when both are restricted (crontab)
    #[test]
    fn runs_a_day_matching_either_day_field() {
        let both = cron("0 0 13 * 5");
        assert!(matches(&both, at(2026, 11, 13, 0, 0)), "the 13th");
        assert!(matches(&both, at(2026, 11, 20, 0, 0)), "a Friday");
        assert!(!matches(&both, at(2026, 11, 19, 0, 0)));
    }

    /// reads a day field starting with "*" as unrestricted, so a "*/2" day and a weekday must both match (Vixie cron)
    #[test]
    fn reads_a_star_day_field_as_unrestricted() {
        let odd_mondays = cron("0 9 */2 * 1");
        assert!(matches(&odd_mondays, at(2026, 11, 9, 9, 0)), "Monday the 9th, an odd day");
        assert!(!matches(&odd_mondays, at(2026, 11, 16, 9, 0)), "Monday the 16th, an even day");
        assert!(!matches(&odd_mondays, at(2026, 11, 11, 9, 0)), "Wednesday the 11th, not a Monday");
        assert_eq!(next(&odd_mondays, at(2026, 11, 9, 10, 0)), Some(at(2026, 11, 23, 9, 0)));
    }

    /// tells a local minute the clock comes back to from a new one, for a job that is not of every hour
    #[test]
    fn tells_a_repeated_minute() {
        let twice = cron("*/20 2 * * *");
        let minute = |minute, wall| ClockMinute { minute, wall };
        let fired = minute(1000.0, 500.0);
        assert!(repeated_run(&twice, fired, minute(1020.0, 460.0)), "2:00 again, after 2:40");
        assert!(repeated_run(&twice, fired, minute(1060.0, 500.0)), "2:40 again");
        assert!(!repeated_run(&twice, fired, minute(1061.0, 501.0)), "past the hour that came back");
        assert!(!repeated_run(&twice, fired, minute(1020.0, 160.0)), "another time zone, six hours back");
        assert!(!repeated_run(&cron("*/20 * * * *"), fired, minute(1020.0, 460.0)), "a job of every hour");
    }

    /// finds the next run, and none for a day that never comes
    #[test]
    fn finds_the_next_run() {
        let daily = cron("0 8 * * *");
        assert_eq!(next(&daily, at(2026, 11, 9, 7, 59)), Some(at(2026, 11, 9, 8, 0)));
        assert_eq!(next(&daily, at(2026, 11, 9, 8, 0)), Some(at(2026, 11, 10, 8, 0)));
        assert_eq!(next(&cron("30 6 1 1 *"), at(2026, 11, 9, 0, 0)), Some(at(2027, 1, 1, 6, 30)));
        assert_eq!(next(&cron("*/20 * * * *"), at(2026, 11, 9, 10, 41)), Some(at(2026, 11, 9, 11, 0)));
        assert_eq!(next(&cron("0 0 31 2 *"), at(2026, 11, 9, 0, 0)), None);
    }

    #[test]
    fn catches_up_the_hour_the_clock_skips() {
        let tz = paris();
        // 29 March 2026: 2:00 becomes 3:00
        let (before, after) = (at(2026, 3, 29, 1, 59), at(2026, 3, 29, 3, 0));
        assert!(skipped_run_due(&cron("30 2 * * *"), before, after, &tz));
        assert!(!skipped_run_due(&cron("30 4 * * *"), before, after, &tz));
        assert!(!skipped_run_due(&cron("30 * * * *"), before, after, &tz), "a job of every hour only goes on");
        assert!(!skipped_run_due(&cron("30 2 * * *"), at(2026, 3, 28, 1, 59), at(2026, 3, 28, 2, 0), &tz), "no change of time");
        assert_eq!(wall_minute_of(after, &tz) - wall_minute_of(before, &tz), 61.0);
        assert_eq!(minute_of(after) - minute_of(before), 1.0);
    }

    /// The next run node gives (shared/cron.ts) for 260 expressions and times, most of them around a change of time.
    #[test]
    fn gives_the_next_run_node_gives() {
        let cases: Vec<(String, String, f64, Option<f64>)> = serde_json::from_str(include_str!("../../../../server/shared/src/automation/cron-runs.json")).expect("the cases");
        assert!(cases.len() >= 200, "{}", cases.len());
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(zone, expression, from, expected)| {
                let got = next_cron_run(&cron(expression), *from, &TimeZone::get(zone).expect("a zone"));
                (got != *expected).then(|| format!("{zone} '{expression}' from {from}: {got:?}, node {expected:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{} of {}\n{}", wrong.len(), cases.len(), wrong.join("\n"));
    }
}
