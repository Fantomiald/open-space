//! When things happen, on the clock of the system: the page's `formatClock`, `dayLabel`, `shortDate` and `dayName`, and
//! the next start of a schedule.
//!
//! `state::teams` says the last one too, for a time zone that only the core's own library reads: here it is what the
//! system adds to the universal time at an instant, a `Zone`.

use rune::time::LocalTime;
use snowkite_core::help::format::{Locale, capitalized};
use snowkite_core::protocol::{TimeFormat, TriggerInput, TriggerKind};
use snowkite_core::rules::cron::{Cron, parse_cron};
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::teams::triggers::{Schedule, day_groups, monthly_of, schedule_of};
use snowkite_core::words::t;

use crate::Snowkite;

pub(super) const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
pub(super) const DAY: i64 = 24 * HOUR;

/// What the local time adds to an instant, both in milliseconds.
pub type Zone<'a> = &'a dyn Fn(i64) -> i64;

pub(super) fn system(at: i64) -> i64 {
    i64::from(LocalTime::at(at).offset) * 1000
}

/// The local time of an instant, counted as if it were universal.
fn local_of(at: i64, zone: Zone) -> i64 {
    at + zone(at)
}

/// The instants of a local time: two where a clock set back says it twice, none where one set forward never says it.
fn instants_of(local: i64, zone: Zone) -> impl Iterator<Item = i64> {
    [zone(local - DAY), zone(local + DAY)].into_iter().map(move |offset| local - offset).filter(move |&at| local_of(at, zone) == local)
}

/// The day of the calendar an instant falls on, as a number.
pub(super) fn day_of(at: i64, zone: Zone) -> i64 {
    local_of(at, zone).div_euclid(DAY)
}

fn day_matches(cron: &Cron, local: i64, date: LocalTime) -> bool {
    let on_day = cron.days.contains(&(date.day as u8));
    // 1970 started on a Thursday
    let on_weekday = cron.weekdays.contains(&((local.div_euclid(DAY) + 4).rem_euclid(7) as u8));
    if cron.any_day || cron.any_weekday { on_day && on_weekday } else { on_day || on_weekday }
}

/// The next minute the expression names after `now`, none within about five years. `again`: a time the clock says twice
/// still counts the second time, once the first is past.
fn next_run(cron: &Cron, now: i64, zone: Zone, again: bool) -> Option<i64> {
    let after = |local: i64, step: i64| (local.div_euclid(step) + 1) * step;
    let mut local = after(local_of(now, zone), MINUTE);
    let limit = local + 5 * 366 * DAY;
    while local <= limit {
        let date = LocalTime::at_offset(local, 0);
        local = if !cron.months.contains(&(date.month as u8)) || !day_matches(cron, local, date) {
            after(local, DAY)
        } else if !cron.hours.contains(&(date.hour as u8)) {
            after(local, HOUR)
        } else {
            let at = instants_of(local, zone).find(|&at| at > now || !again).filter(|&at| at > now && cron.minutes.contains(&(date.minute as u8)));
            if at.is_some() {
                return at;
            }
            after(local, MINUTE)
        };
    }
    None
}

/// When a trigger on a schedule starts next.
pub(super) fn next_start(trigger: &TriggerInput, now: i64, zone: Zone) -> Option<i64> {
    let cron = parse_cron(&trigger.cron).filter(|_| trigger.kind == TriggerKind::Cron)?;
    next_run(&cron, now, zone, false)
}

const WEEKDAYS: [[&str; 7]; 2] =
    [["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"], ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]];
const MONTHS: [[&str; 12]; 2] = [
    ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
];
const SHORT_MONTHS: [[&str; 12]; 2] = [
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

/// The present and how the user reads the time.
#[derive(Clone, Copy)]
pub struct Clock<'a> {
    pub now: i64,
    pub locale: Locale,
    pub half_days: bool,
    pub zone: Zone<'a>,
}

impl Clock<'static> {
    pub fn at(app: &Snowkite, now: i64) -> Self {
        let locale = locale();
        let half_days = match app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()) {
            Some(TimeFormat::H12) => true,
            Some(TimeFormat::H24) => false,
            _ => locale == Locale::En,
        };
        Self { now, locale, half_days, zone: &system }
    }
}

impl Clock<'_> {
    /// When a schedule starts next after `from`: `Some(None)` when it never comes, `None` when it is no schedule.
    pub fn next(&self, trigger: &TriggerInput, from: i64) -> Option<Option<i64>> {
        let cron = parse_cron(&trigger.cron).filter(|_| trigger.kind == TriggerKind::Cron)?;
        Some(next_run(&cron, from, self.zone, true))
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
        LocalTime::at_offset(local_of(at, self.zone), 0)
    }

    fn word<const N: usize>(&self, words: &[[&'static str; N]; 2], at: usize) -> &'static str {
        words[usize::from(self.locale == Locale::En)][at]
    }

    fn weekday(&self, at: i64) -> &'static str {
        self.word(&WEEKDAYS, (day_of(at, self.zone) + 4).rem_euclid(7) as usize)
    }

    /// "14:05" or "02:05 PM".
    pub fn time(&self, at: i64) -> String {
        let date = self.date(at);
        self.hour(date.hour, date.minute)
    }

    /// How many days of the calendar from today.
    fn days_to(&self, at: i64) -> i64 {
        day_of(at, self.zone) - day_of(self.now, self.zone)
    }

    /// "yesterday", "in 3 days".
    fn relative(&self, days: i64) -> String {
        let french = self.locale == Locale::Fr;
        let word = match (days, french) {
            (0, true) => "aujourd’hui",
            (-1, true) => "hier",
            (1, true) => "demain",
            (-2, true) => "avant-hier",
            (2, true) => "après-demain",
            (0, false) => "today",
            (-1, false) => "yesterday",
            (1, false) => "tomorrow",
            (..0, true) => return format!("il y a {} jours", -days),
            (_, true) => return format!("dans {days} jours"),
            (..0, false) => return format!("{} days ago", -days),
            (_, false) => return format!("in {days} days"),
        };
        word.to_owned()
    }

    /// The day an instant falls on, seen from today.
    pub fn day(&self, at: i64) -> String {
        let days = self.days_to(at);
        if days <= 1 { self.relative(days) } else { self.weekday(at).to_owned() }
    }

    /// The day and the time.
    pub fn day_and_time(&self, at: i64) -> String {
        format!("{} {}", self.day(at), self.time(at))
    }

    /// The time alone today, then the day before it.
    pub fn short(&self, at: i64) -> String {
        match self.days_to(at) {
            0 => self.time(at),
            -1 => self.day_and_time(at),
            _ => {
                let date = self.date(at);
                let (first, second) = if self.locale == Locale::Fr { (date.day, date.month) } else { (date.month, date.day) };
                format!("{first:02}/{second:02} {}", self.time(at))
            }
        }
    }

    /// The title of a day in the history.
    pub fn heading(&self, at: i64) -> String {
        let days = self.days_to(at);
        if days >= -1 {
            return capitalized(&self.relative(days));
        }
        capitalized(&self.long_day(at))
    }

    /// "Wednesday, December 10".
    pub fn long_day(&self, at: i64) -> String {
        let (date, weekday) = (self.date(at), self.weekday(at));
        let month = self.word(&MONTHS, date.month as usize - 1);
        if self.locale == Locale::Fr { format!("{weekday} {} {month}", date.day) } else { format!("{weekday}, {month} {}", date.day) }
    }

    /// "Dec 10".
    pub fn short_day(&self, at: i64) -> String {
        let date = self.date(at);
        let month = self.word(&SHORT_MONTHS, date.month as usize - 1);
        if self.locale == Locale::Fr { format!("{} {month}", date.day) } else { format!("{month} {}", date.day) }
    }

    /// "Wed, Dec 10".
    pub fn short_weekday(&self, at: i64) -> String {
        let weekday: String = self.weekday(at).chars().take(3).collect();
        if self.locale == Locale::Fr { format!("{weekday}. {}", self.short_day(at)) } else { format!("{weekday}, {}", self.short_day(at)) }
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
            Schedule::Hours { every: 1, .. } => every.hours1.to_owned(),
            Schedule::Hours { every: 3, .. } => every.hours3.to_owned(),
            Schedule::Hours { .. } => every.hours6.to_owned(),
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

    fn next(cron: &str, now: i64) -> Option<i64> {
        next_start(&TriggerInput { kind: TriggerKind::Cron, cron: cron.into(), ..TriggerInput::default() }, now, &paris)
    }

    /// 2026-12-23 10:30 in Paris, a Wednesday.
    const NOW: i64 = 1_798_018_200_000;

    fn clock(locale: Locale) -> Clock<'static> {
        Clock { now: NOW, locale, half_days: locale == Locale::En, zone: &paris }
    }

    #[test]
    fn the_next_start_is_the_next_minute_the_schedule_names() {
        assert_eq!(next("*/15 * * * *", NOW), Some(NOW + 15 * MINUTE));
        assert_eq!(next("0 8 * * *", NOW), Some(NOW + 21 * HOUR + 30 * MINUTE));
        assert_eq!(next("0 9 * * 1", NOW), Some(NOW + 5 * DAY - 90 * MINUTE), "Monday, by its number");
        assert_eq!(next("30 10 1 1 *", NOW), Some(NOW + 9 * DAY));
        assert_eq!(next("0 0 31 2 *", NOW), None, "never");
        assert_eq!(next("not a cron", NOW), None);
        let hook = TriggerInput { cron: "* * * * *".into(), kind: TriggerKind::Webhook, ..TriggerInput::default() };
        assert_eq!(next_start(&hook, NOW, &paris), None);
    }

    #[test]
    fn a_change_of_time_moves_the_next_start_with_the_clock() {
        // 2026-03-28 12:00 universal: the clock skips from 02:00 to 03:00 that night
        let saturday = 1_774_699_200_000;
        assert_eq!(next("0 8 * * *", saturday), Some(1_774_746_000_000 + 5 * HOUR));
        assert_eq!(next("30 2 * * *", saturday), Some(1_774_746_000_000 + 23 * HOUR + 30 * MINUTE), "02:30 is not said that night");
        // the night of 2026-10-25 says 02:30 twice: the first one
        assert_eq!(next("30 2 * * *", 1_792_890_000_000 - 12 * HOUR), Some(1_792_890_000_000 - 30 * MINUTE));
        // 02:10 said again: the board's 02:30 already came
        assert_eq!(next("30 2 * * *", 1_792_890_000_000 + 10 * MINUTE), Some(1_792_890_000_000 + 24 * HOUR + 30 * MINUTE));
    }

    #[test]
    fn days_and_times_are_written_as_the_page_writes_them() {
        let (fr, en) = (clock(Locale::Fr), clock(Locale::En));
        assert_eq!((fr.time(NOW), en.time(NOW)), ("10:30".into(), "10:30 AM".into()));
        assert_eq!((fr.short(NOW - DAY), en.short(NOW - DAY)), ("hier 10:30".into(), "yesterday 10:30 AM".into()));
        assert_eq!((fr.short(NOW - 3 * DAY), en.short(NOW - 3 * DAY)), ("20/12 10:30".into(), "12/20 10:30 AM".into()));
        assert_eq!((fr.day(NOW + DAY), en.day(NOW + 2 * DAY)), ("demain".into(), "Friday".into()));
        assert_eq!((fr.day(NOW - 2 * DAY), en.day(NOW - 3 * DAY)), ("avant-hier".into(), "3 days ago".into()));
        assert_eq!((fr.heading(NOW), en.heading(NOW - DAY)), ("Aujourd’hui".into(), "Yesterday".into()));
        assert_eq!((fr.heading(NOW - 2 * DAY), en.heading(NOW - 2 * DAY)), ("Lundi 21 décembre".into(), "Monday, December 21".into()));
        assert_eq!((fr.short_weekday(NOW), en.short_weekday(NOW)), ("mer. 23 déc.".into(), "Wed, Dec 23".into()));
        assert_eq!(en.short(NOW - 11 * HOUR), "yesterday 11:30 PM", "the day of the calendar, not 24 hours");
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
        // 02:10 said again: the editor's 02:30 comes again too
        assert_eq!(clock.next(&on("30 2 * * *"), autumn + 10 * MINUTE), Some(Some(autumn + 30 * MINUTE)));
    }

    #[test]
    fn the_editor_writes_days_and_times_as_the_page_does() {
        let (fr, en) = (clock(Locale::Fr), clock(Locale::En));
        assert_eq!((fr.time(NOW), en.time(NOW)), ("10:30".into(), "10:30 AM".into()));
        assert_eq!((fr.day(NOW), en.day(NOW + DAY), en.day(NOW + 2 * DAY)), ("aujourd’hui".into(), "tomorrow".into(), "Friday".into()));
        assert_eq!((fr.long_day(NOW), en.long_day(NOW)), ("mercredi 23 décembre".into(), "Wednesday, December 23".into()));
        assert_eq!((fr.short_weekday(NOW), en.short_weekday(NOW)), ("mer. 23 déc.".into(), "Wed, Dec 23".into()));
        assert_eq!(fr.short_weekday(NOW + 80 * DAY), "sam. 13 mars");
    }
}
