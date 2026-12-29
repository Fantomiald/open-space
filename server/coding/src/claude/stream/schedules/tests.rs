use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;

/// A zone with summer time, so that a day of 23 or 25 hours is counted as the clock on the wall counts it.
fn zone() -> TimeZone {
    TimeZone::get("Europe/Paris").unwrap()
}

/// `new Date(year, month - 1, day, hour, minute).getTime()`.
fn local(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> f64 {
    zone().to_timestamp(date(year, month, day).at(hour, minute, 0, 0)).unwrap().as_millisecond() as f64
}

fn now() -> f64 {
    local(2026, 10, 21, 9, 0)
}

fn minutes(count: f64) -> f64 {
    count * 60_000.0
}

fn apply(schedules: Schedules, change: ScheduleChange) -> Schedules {
    apply_schedule(&schedules, &change, now(), &zone())
}

fn cron(cron: &str, recurring: bool) -> ScheduleChange {
    ScheduleChange::Cron { cron: cron.into(), recurring }
}

/// holds a /loop wake-up until its time, clamped like Claude Code does, and drops it when the loop stops
#[test]
fn holds_a_loop_wake_up() {
    let planned = apply(Schedules::default(), ScheduleChange::Wakeup { seconds: 1200.0 });
    assert_eq!(scheduled_until(&planned, now()), now() + minutes(20.0));
    assert_eq!(scheduled_until(&apply(Schedules::default(), ScheduleChange::Wakeup { seconds: 10.0 }), now()), now() + minutes(1.0));
    assert_eq!(scheduled_until(&apply(planned.clone(), ScheduleChange::WakeupStop), now()), 0.0);
    assert_eq!(scheduled_until(&planned, now() + minutes(21.0)), 0.0, "its time is past");
}

/// holds a one-shot job until its pinned time, a recurring one for the 7 days it lives, and lets the recurring one go first on a delete
#[test]
fn holds_a_job_until_its_time() {
    let mut planned = apply(Schedules::default(), cron("30 14 21 10 *", false));
    planned = apply(planned, cron("*/5 * * * *", true));
    assert_eq!(pending_schedules(&planned, now()), 2);
    assert_eq!(scheduled_until(&planned, now()), now() + minutes(7.0 * 24.0 * 60.0));
    planned = apply(planned, ScheduleChange::CronDelete);
    assert_eq!(scheduled_until(&planned, now()), local(2026, 10, 21, 14, 30));
}

/// reads the time of a one-shot job, next year when this year's is past, and nothing from a repeating expression
#[test]
fn reads_the_time_of_a_one_shot_job() {
    assert_eq!(once_at("30 14 21 10 *", now(), &zone()), Some(local(2026, 10, 21, 14, 30)));
    assert_eq!(once_at("0 8 21 10 *", now(), &zone()), Some(local(2027, 10, 21, 8, 0)));
    assert_eq!(once_at("*/5 * * * *", now(), &zone()), None);
}

// what `new Date(year, month, day, hour, minute)` makes of fields past their end, and of the hours summer time skips
// or repeats (values of node in the same zone)
#[test]
fn counts_a_date_past_its_end_as_javascript_does() {
    let at = |fields: &str| once_at(fields, now(), &zone()).unwrap();
    assert_eq!(at("0 9 31 11 *"), local(2026, 12, 1, 9, 0));
    assert_eq!(at("0 24 31 12 *"), local(2027, 1, 1, 0, 0));
    assert_eq!(at("0 9 0 12 *"), local(2026, 11, 30, 9, 0));
    assert_eq!(at("0 9 1 13 *"), local(2027, 1, 1, 9, 0));
    // 02:30 happens twice on 25 October 2026 (the first is taken), and does not exist on 28 March 2027 (read as 03:30)
    assert_eq!(at("30 2 25 10 *"), 1_792_888_200_000.0);
    assert_eq!(at("30 2 28 3 *"), 1_806_197_400_000.0);
    assert_eq!(once_at("0 9 1", now(), &zone()), None);
    assert_eq!(once_at("0 9 99999999999999999999 1 *", now(), &zone()), None);
}
