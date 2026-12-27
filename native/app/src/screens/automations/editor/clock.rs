//! When an automation starts, on the clock of the system, and how the page writes it (`scheduleLabel` and `dayLabel` of
//! `AutomataDialog.tsx`).
//!
//! The core says the next start for a time zone that only its own library reads: here a zone is what the system adds to
//! the universal time at an instant.

use rune::time::LocalTime;
use snowkite_core::help::format::{Locale, capitalized};
use snowkite_core::protocol::{TimeFormat, TriggerInput, TriggerKind};
use snowkite_core::rules::cron::{Cron, parse_cron};
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::teams::triggers::{Schedule, day_groups, monthly_of, schedule_of};
use snowkite_core::words::t;

use crate::Snowkite;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// What the local time adds to an instant, both in milliseconds.
type Zone = fn(i64) -> i64;

fn system(at: i64) -> i64 {
    i64::from(LocalTime::at(at).offset) * 1000
}

/// The next minute the expression names after `now`, none within about five years. A time the clock skips is not
/// said, one it says twice counts the first time.
fn next_run(cron: &Cron, now: i64, zone: Zone) -> Option<i64> {
    let after = |local: i64, step: i64| (local.div_euclid(step) + 1) * step;
    let mut local = after(now + zone(now), MINUTE);
    let last = local + 5 * 366 * DAY;
    while local <= last {
        let date = LocalTime::at_offset(local, 0);
        let on_day = cron.days.contains(&(date.day as u8));
        // 1970 started on a Thursday
        let on_weekday = cron.weekdays.contains(&((local.div_euclid(DAY) + 4).rem_euclid(7) as u8));
        let comes = if cron.any_day || cron.any_weekday { on_day && on_weekday } else { on_day || on_weekday };
        local = if !comes || !cron.months.contains(&(date.month as u8)) {
            after(local, DAY)
        } else if !cron.hours.contains(&(date.hour as u8)) {
            after(local, HOUR)
        } else {
            let said = |offset: i64| Some(local - offset).filter(|&at| at + zone(at) == local && at > now);
            let at = said(zone(local - DAY)).or_else(|| said(zone(local + DAY)));
            if at.is_some() && cron.minutes.contains(&(date.minute as u8)) {
                return at;
            }
            after(local, MINUTE)
        };
    }
    None
}

const WEEKDAYS: [[&str; 7]; 2] =
    [["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"], ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]];
/// In whole, and how many letters of it are its short form.
const MONTHS: [[(&str, usize); 12]; 2] = [
    [
        ("janvier", 4),
        ("février", 4),
        ("mars", 0),
        ("avril", 3),
        ("mai", 0),
        ("juin", 0),
        ("juillet", 4),
        ("août", 0),
        ("septembre", 4),
        ("octobre", 3),
        ("novembre", 3),
        ("décembre", 3),
    ],
    [
        ("January", 3),
        ("February", 3),
        ("March", 3),
        ("April", 3),
        ("May", 3),
        ("June", 3),
        ("July", 3),
        ("August", 3),
        ("September", 3),
        ("October", 3),
        ("November", 3),
        ("December", 3),
    ],
];

/// The present, and how the user reads the time.
#[derive(Clone, Copy)]
pub struct Clock {
    pub now: i64,
    locale: Locale,
    half_days: bool,
    zone: Zone,
}

impl Clock {
    pub fn at(app: &Snowkite, now: i64) -> Self {
        let locale = locale();
        let half_days = match app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()) {
            Some(TimeFormat::H12) => true,
            Some(TimeFormat::H24) => false,
            _ => locale == Locale::En,
        };
        Self { now, locale, half_days, zone: system }
    }

    /// When a schedule starts next after `from`: `Some(None)` when it never comes, `None` when it is no schedule.
    pub fn next(&self, trigger: &TriggerInput, from: i64) -> Option<Option<i64>> {
        let cron = parse_cron(&trigger.cron).filter(|_| trigger.kind == TriggerKind::Cron)?;
        Some(next_run(&cron, from, self.zone))
    }

    /// Its `count` next starts.
    pub fn nexts(&self, trigger: &TriggerInput, count: usize) -> Vec<i64> {
        let first = self.next(trigger, self.now).flatten();
        std::iter::successors(first, |&at| self.next(trigger, at + MINUTE).flatten()).take(count).collect()
    }

    fn hour(&self, hour: u32, minute: u32) -> String {
        if !self.half_days {
            return format!("{hour:02}:{minute:02}");
        }
        format!("{:02}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" })
    }

    fn date(&self, at: i64) -> LocalTime {
        LocalTime::at_offset(at + (self.zone)(at), 0)
    }

    fn day_of(&self, at: i64) -> i64 {
        (at + (self.zone)(at)).div_euclid(DAY)
    }

    fn weekday(&self, at: i64) -> &'static str {
        WEEKDAYS[usize::from(self.locale == Locale::En)][(self.day_of(at) + 4).rem_euclid(7) as usize]
    }

    /// "14:05" or "02:05 PM".
    pub fn time(&self, at: i64) -> String {
        let date = self.date(at);
        self.hour(date.hour, date.minute)
    }

    /// The day of a start to come: "today", "tomorrow", then its name.
    pub fn day(&self, at: i64) -> String {
        let french = self.locale == Locale::Fr;
        match self.day_of(at) - self.day_of(self.now) {
            ..=0 if french => "aujourd’hui".to_owned(),
            ..=0 => "today".to_owned(),
            1 if french => "demain".to_owned(),
            1 => "tomorrow".to_owned(),
            _ => self.weekday(at).to_owned(),
        }
    }

    /// "Wednesday, December 10".
    pub fn long_day(&self, at: i64) -> String {
        let (date, weekday) = (self.date(at), self.weekday(at));
        let (month, _) = MONTHS[usize::from(self.locale == Locale::En)][date.month as usize - 1];
        if self.locale == Locale::Fr { format!("{weekday} {} {month}", date.day) } else { format!("{weekday}, {month} {}", date.day) }
    }

    /// "Wed, Dec 10".
    pub fn short_day(&self, at: i64) -> String {
        let date = self.date(at);
        let weekday: String = self.weekday(at).chars().take(3).collect();
        let (month, short) = MONTHS[usize::from(self.locale == Locale::En)][date.month as usize - 1];
        let cut: String = month.chars().take(short).collect();
        match (self.locale, short) {
            (Locale::Fr, 0) => format!("{weekday}. {} {month}", date.day),
            (Locale::Fr, _) => format!("{weekday}. {} {cut}.", date.day),
            _ => format!("{weekday}, {cut} {}", date.day),
        }
    }

    /// When an automation starts, in words.
    pub fn schedule(&self, trigger: &TriggerInput) -> String {
        let words = &t().automata.triggers;
        if trigger.kind == TriggerKind::Webhook {
            return words.webhook.to_owned();
        }
        let time = |hour: u8, minute: u8| self.hour(hour.into(), minute.into());
        let every = &words.fields.frequencies;
        match schedule_of(&trigger.cron) {
            Schedule::Custom => match monthly_of(&trigger.cron) {
                Some(monthly) => format!("{}, {}", (words.monthly)(f64::from(monthly.day)), time(monthly.hour, monthly.minute)),
                None => (words.cron)(&trigger.cron),
            },
            Schedule::Hours { every: hours, .. } => every.get(&format!("hours{hours}")).unwrap_or_default().to_owned(),
            Schedule::Days { days, hour, minute } if days.len() == 7 => format!("{}, {}", every.daily, time(hour, minute)),
            Schedule::Days { days, hour, minute } => {
                let name = |day: u8| t().automata.board.days[usize::from(day)];
                let groups = day_groups(&days).into_iter().map(|group| match group[..] {
                    [first, .., last] => format!("{}-{}", name(first), name(last)),
                    _ => group.iter().map(|day| name(*day)).collect(),
                });
                format!("{}, {}", capitalized(&groups.collect::<Vec<_>>().join(", ")), time(hour, minute))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paris around its two changes of time of 2026, at 01:00 universal time.
    fn paris(at: i64) -> i64 {
        let (spring, autumn) = (1_774_746_000_000, 1_792_890_000_000);
        if (spring..autumn).contains(&at) { 2 * HOUR } else { HOUR }
    }

    /// 2026-12-23 10:30 in Paris, a Wednesday.
    const NOW: i64 = 1_798_018_200_000;

    fn clock(locale: Locale) -> Clock {
        Clock { now: NOW, locale, half_days: locale == Locale::En, zone: paris }
    }

    fn on(cron: &str) -> TriggerInput {
        TriggerInput { kind: TriggerKind::Cron, cron: cron.into(), ..TriggerInput::default() }
    }

    #[test]
    fn the_next_starts_are_those_the_schedule_names() {
        let clock = clock(Locale::En);
        assert_eq!(clock.nexts(&on("0 8 * * 1-5"), 3), [21 * HOUR + 30 * MINUTE, 45 * HOUR + 30 * MINUTE, 5 * DAY - 150 * MINUTE].map(|after| NOW + after));
        assert_eq!(clock.next(&on("0 0 31 2 *"), NOW), Some(None), "never");
        assert_eq!(clock.next(&on("every day"), NOW), None);
        assert_eq!(clock.next(&TriggerInput { kind: TriggerKind::Webhook, ..on("* * * * *") }, NOW), None);
        // 02:30 is not said the night the clock goes forward, and said twice the night it goes back
        let (spring, autumn) = (1_774_746_000_000, 1_792_890_000_000);
        assert_eq!(clock.next(&on("30 2 * * *"), spring - 12 * HOUR), Some(Some(spring + 23 * HOUR + 30 * MINUTE)));
        assert_eq!(clock.next(&on("30 2 * * *"), autumn - 12 * HOUR), Some(Some(autumn - 30 * MINUTE)));
    }

    #[test]
    fn days_and_times_are_written_as_the_page_writes_them() {
        let (fr, en) = (clock(Locale::Fr), clock(Locale::En));
        assert_eq!((fr.time(NOW), en.time(NOW)), ("10:30".into(), "10:30 AM".into()));
        assert_eq!((fr.day(NOW), en.day(NOW + DAY), en.day(NOW + 2 * DAY)), ("aujourd’hui".into(), "tomorrow".into(), "Friday".into()));
        assert_eq!((fr.long_day(NOW), en.long_day(NOW)), ("mercredi 23 décembre".into(), "Wednesday, December 23".into()));
        assert_eq!((fr.short_day(NOW), en.short_day(NOW)), ("mer. 23 déc.".into(), "Wed, Dec 23".into()));
        assert_eq!(fr.short_day(NOW + 80 * DAY), "sam. 13 mars");
    }
}
