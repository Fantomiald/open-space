//! Days ("2026-12-23") as a browser writes them in the language shown.

use snowkite_core::help::format::Locale;
use snowkite_core::state::accounts::usage::{days_after, monday_of};

const DAYS: [[&str; 7]; 2] =
    [["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"], ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]];
const MONTHS: [[&str; 12]; 2] = [
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
];

fn at(locale: Locale) -> usize {
    usize::from(locale == Locale::En)
}

/// "mercredi", "Wednesday".
pub fn long_weekday(day: &str, locale: Locale) -> &'static str {
    let place = days_after(&monday_of(day), 7).iter().position(|each| each == day);
    place.map_or("", |place| DAYS[at(locale)][place])
}

/// "mer.", "Wed".
pub fn weekday(day: &str, locale: Locale) -> String {
    let start: String = long_weekday(day, locale).chars().take(3).collect();
    if locale == Locale::Fr { start + "." } else { start }
}

/// "23 déc.", "Dec 23".
pub fn short(day: &str, locale: Locale) -> String {
    let mut parts = day.split('-').skip(1).map(|part| part.parse::<usize>().unwrap_or(0));
    let (month, date) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let month = MONTHS[at(locale)].get(month.wrapping_sub(1)).copied().unwrap_or_default();
    if locale == Locale::Fr { format!("{date} {month}") } else { format!("{month} {date}") }
}

/// "mer. 23 déc.", "Wed, Dec 23".
pub fn named(day: &str, locale: Locale) -> String {
    let comma = if locale == Locale::Fr { "" } else { "," };
    format!("{}{comma} {}", weekday(day, locale), short(day, locale))
}
