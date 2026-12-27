//! Times, numbers and paths as the page writes them (`src/lib/format.ts`). The page has `Intl`; here the French and
//! English rules it applies are written out, and held to its own output by `intl-values.json`.
//!
//! Nothing here reads a clock or a setting: the language, the time format, the time zone and the present are given,
//! and the words are those of the caller ([`TimeWords`]).

use std::sync::LazyLock;

use crate::rules::js;
use fancy_regex::Regex;
pub use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Locale {
    Fr,
    En,
}

/// The user's time format (`Preferences.timeFormat`): `Auto` is the language's own.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ClockFormat {
    #[default]
    Auto,
    H12,
    H24,
}

/// The words around a time, in the user's language (`t.common` of the page).
pub trait TimeWords {
    fn seconds(&self, count: u64) -> String;
    fn minutes(&self, count: u64) -> String;
    /// `minutes` comes with two digits.
    fn hours(&self, hours: u64, minutes: &str) -> String;
    fn days(&self, count: u64) -> String;
    fn just_now(&self) -> String;
    fn ago(&self, duration: &str) -> String;
    fn since(&self, duration: &str) -> String;
    fn today(&self) -> String;
    fn tomorrow(&self) -> String;
    /// `month` comes with two digits.
    fn on_date(&self, day: u8, month: &str) -> String;
    fn at(&self, day: &str, time: &str) -> String;
}

/// A time outside what a calendar holds is taken for the start of 1970.
fn zoned(zone: &TimeZone, at: i64) -> ZonedDateTime {
    Timestamp::from_millisecond(at).unwrap_or_default().to_zoned_datetime(zone.clone())
}

fn twelve_hours(locale: Locale, clock: ClockFormat) -> bool {
    clock == ClockFormat::H12 || (clock == ClockFormat::Auto && locale == Locale::En)
}

/// The hour as written, and what follows the time: "" or " PM".
fn hour_of(locale: Locale, clock: ClockFormat, time: &ZonedDateTime) -> (i8, &'static str) {
    let hour = time.hour();
    if !twelve_hours(locale, clock) {
        return (hour, "");
    }
    ((hour + 11) % 12 + 1, if hour < 12 { " AM" } else { " PM" })
}

/// "14:05" or "02:05 PM": a time of day.
pub fn clock(locale: Locale, format: ClockFormat, zone: &TimeZone, at: i64) -> String {
    let time = zoned(zone, at);
    let (hour, half) = hour_of(locale, format, &time);
    format!("{hour:02}:{:02}{half}", time.minute())
}

fn day_of(locale: Locale, time: &ZonedDateTime) -> String {
    match locale {
        Locale::Fr => format!("{:02}/{:02}", time.day(), time.month()),
        Locale::En => format!("{:02}/{:02}", time.month(), time.day()),
    }
}

/// "23/12" in French, "12/23" in English.
pub fn day(locale: Locale, zone: &TimeZone, at: i64) -> String {
    day_of(locale, &zoned(zone, at))
}

/// "23/12 14:05:09": when a line of the logs came, to the second.
pub fn log_time(locale: Locale, format: ClockFormat, zone: &TimeZone, at: i64) -> String {
    let time = zoned(zone, at);
    let (hour, half) = hour_of(locale, format, &time);
    let comma = if locale == Locale::En { "," } else { "" };
    format!("{}{comma} {hour:02}:{:02}:{:02}{half}", day_of(locale, &time), time.minute(), time.second())
}

/// "14 h" or "2 PM".
pub fn hour(locale: Locale, format: ClockFormat, zone: &TimeZone, at: i64) -> String {
    let time = zoned(zone, at);
    match (hour_of(locale, format, &time), locale) {
        ((hour, ""), Locale::Fr) => format!("{hour:02} h"),
        ((hour, ""), Locale::En) => format!("{hour:02}"),
        ((hour, half), _) => format!("{hour}{half}"),
    }
}

fn weekday_of(locale: Locale, time: &ZonedDateTime) -> &'static str {
    let day = time.weekday().to_monday_zero_offset() as usize;
    match locale {
        Locale::Fr => ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"][day],
        Locale::En => ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][day],
    }
}

pub fn weekday(locale: Locale, zone: &TimeZone, at: i64) -> &'static str {
    weekday_of(locale, &zoned(zone, at))
}

/// A span in milliseconds, in its largest unit.
pub fn duration(words: &dyn TimeWords, span: i64) -> String {
    let seconds = (span.max(0) as u64 + 500) / 1000;
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    if seconds < 60 {
        words.seconds(seconds)
    } else if minutes < 60 {
        words.minutes(minutes)
    } else if hours < 24 {
        words.hours(hours, &format!("{:02}", minutes % 60))
    } else {
        words.days(hours / 24)
    }
}

/// Minutes of agent time: hours are not turned into days, it is time spent, not elapsed.
pub fn minutes(words: &dyn TimeWords, minutes: f64) -> String {
    let rounded = minutes.round().max(0.0) as u64;
    if rounded < 60 { words.minutes(rounded) } else { words.hours(rounded / 60, &format!("{:02}", rounded % 60)) }
}

/// How long something has been going on: to the second under an hour (`formatElapsed`).
pub fn elapsed(words: &dyn TimeWords, span: i64) -> String {
    let seconds = span.max(0) / 1000;
    match seconds / 60 {
        0 => format!("{seconds} s"),
        minutes @ ..60 => format!("{minutes} min {:02}", seconds % 60),
        _ => duration(words, span),
    }
}

/// A rough time, never under a minute.
pub fn rounded_minutes(span: i64) -> String {
    format!("{} min", js::round(span as f64 / 60_000.0).max(1.0))
}

/// A countdown, minutes and seconds: "4:32", "59:07".
pub fn countdown(span: i64) -> String {
    let seconds = (span.max(0) as u64).div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// How long a session has been in its state: "now" under a minute, so the lists do not tick every second.
pub fn age(words: &dyn TimeWords, span: i64) -> String {
    if span < 60_000 { words.just_now() } else { duration(words, span) }
}

/// "3 min ago", or "now" under a minute.
pub fn ago(words: &dyn TimeWords, span: i64) -> String {
    if span < 60_000 { words.just_now() } else { words.ago(&duration(words, span)) }
}

/// "for 3 min".
pub fn since(words: &dyn TimeWords, from: i64, now: i64) -> String {
    words.since(&duration(words, now.saturating_sub(from)))
}

/// A usage window's reset comes in Unix seconds or in milliseconds.
fn milliseconds(at: i64) -> i64 {
    if at < 1_000_000_000_000 { at.saturating_mul(1000) } else { at }
}

/// When a usage window frees up: "today at 19:40", "tomorrow at 08:00", "Monday at 14:00".
pub fn reset_label(words: &dyn TimeWords, locale: Locale, zone: &TimeZone, resets_at: i64, now: i64) -> String {
    let (date, now) = (zoned(zone, milliseconds(resets_at)), zoned(zone, now));
    let days = now.date().until(date.date()).map_or(0, |span| span.get_days());
    let day = match days {
        ..=0 => words.today(),
        1 => words.tomorrow(),
        2..7 => weekday_of(locale, &date).into(),
        _ => words.on_date(date.day() as u8, &format!("{:02}", date.month())),
    };
    words.at(&day, &format!("{:02}:{:02}", date.hour(), date.minute()))
}

/// Whether a usage window has started again since it was read.
pub fn has_reset(resets_at: Option<i64>, now: i64) -> bool {
    resets_at.is_some_and(|at| milliseconds(at) <= now)
}

/// How worrying a usage is: calm, getting high, nearly out.
pub fn usage_level(utilization: f64) -> &'static str {
    if utilization >= 0.9 {
        "high"
    } else if utilization >= 0.7 {
        "rising"
    } else {
        "calm"
    }
}

/// `value` times ten to the `shift`, rounded half up on its shortest decimal writing, as `Intl` does: the whole part,
/// and the digits after the point, `most` at most.
fn rounded(value: f64, shift: usize, most: usize) -> (String, String) {
    let text = format!("{}", value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).collect();
    let point = whole.len() + shift;
    digits.resize(digits.len().max(point + most + 1), b'0');
    let up = digits[point + most] >= b'5';
    digits.truncate(point + most);
    let mut point = point;
    if up {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                point += 1;
                break;
            }
            at -= 1;
            if digits[at] == b'9' {
                digits[at] = b'0';
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let text = |digits: &[u8]| digits.iter().map(|&digit| char::from(digit)).collect::<String>();
    let whole = text(&digits[..point]);
    let whole = whole.trim_start_matches('0');
    (if whole.is_empty() { "0".into() } else { whole.into() }, text(&digits[point..]))
}

/// A number as the language writes it: at least `least` digits after the point, its thousands apart when `grouped`.
fn number(locale: Locale, (whole, fraction): (String, String), least: usize, grouped: bool) -> String {
    let (thousands, point) = match locale {
        Locale::Fr => ('\u{202f}', ','),
        Locale::En => (',', '.'),
    };
    let mut written = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if grouped && at > 0 && (whole.len() - at) % 3 == 0 {
            written.push(thousands);
        }
        written.push(digit);
    }
    let kept = fraction.trim_end_matches('0').len().max(least);
    if kept > 0 {
        written.push(point);
        written.push_str(&fraction[..kept]);
    }
    written
}

/// A count short enough for a chip: "842", "1.4k", "11k". The thousands are cut, not rounded, so 1,999 is never "2k".
pub fn short_count(locale: Locale, count: u64) -> String {
    if count < 1000 {
        return count.to_string();
    }
    let digits = if count < 10_000 { 10.0 } else { 1.0 };
    let (size, unit) = if count < 1_000_000 { ((count as f64 / 1000.0 * digits).floor() / digits, 'k') } else { ((count as f64 / 100_000.0).floor() / 10.0, 'M') };
    format!("{}{unit}", number(locale, rounded(size, 0, 1), 0, false))
}

/// A file's size, in kilobytes or megabytes.
pub fn size(locale: Locale, bytes: u64) -> String {
    let big = bytes >= 1_000_000;
    let amount = if big { bytes as f64 / 1_000_000.0 } else { (bytes as f64 / 1000.0).max(0.1) };
    let unit = match (locale, big) {
        (Locale::Fr, false) => "\u{202f}ko",
        (Locale::Fr, true) => "\u{202f}Mo",
        (Locale::En, false) => " kB",
        (Locale::En, true) => " MB",
    };
    format!("{}{unit}", number(locale, rounded(amount, 0, 1), 0, true))
}

/// Dollars as the usage view shows them: "$9.70", "$1,736" from a thousand on, "$0.004" for a fraction of a cent;
/// `round` leaves the cents out from ten dollars on (an axis' ticks).
pub fn dollars(locale: Locale, amount: f64, round: bool) -> String {
    let digits = if amount >= 1000.0 || (round && (amount >= 10.0 || amount == 0.0)) {
        0
    } else if amount > 0.0 && amount < 0.01 {
        3
    } else {
        2
    };
    let written = number(locale, rounded(amount, 0, digits), digits, true);
    let sign = if amount < 0.0 { "-" } else { "" };
    match locale {
        Locale::Fr => format!("{sign}{written}\u{a0}$"),
        Locale::En => format!("{sign}${written}"),
    }
}

/// A count of tokens in short: "12.4M", "279.5K", "840".
pub fn tokens(locale: Locale, count: u64) -> String {
    let units = match locale {
        Locale::Fr => ["\u{a0}k", "\u{a0}M", "\u{a0}Md", "\u{a0}Bn"],
        Locale::En => ["K", "M", "B", "T"],
    };
    if count < 1000 {
        return count.to_string();
    }
    let mut unit = (count.ilog10() as usize / 3 - 1).min(units.len() - 1);
    let mut short = rounded(count as f64 / 1000_f64.powi(unit as i32 + 1), 0, 1);
    // 999,950 is "1M", not "1000K"
    if short.0 == "1000" && unit + 1 < units.len() {
        unit += 1;
        short = ("1".into(), String::new());
    }
    // the last unit has no thousands mark until five digits, as Intl's compact writing
    let grouped = short.0.len() > 4;
    format!("{}{}", number(locale, short, 0, grouped), units[unit])
}

/// A share as a percentage: "88.7%" ("88,7 %" in French), "<0.1%" for a sliver that is not nothing.
pub fn percent(locale: Locale, share: f64) -> String {
    let write = |value: f64| {
        let sign = if locale == Locale::Fr { "\u{a0}%" } else { "%" };
        format!("{}{sign}", number(locale, rounded(value, 2, 1), 0, true))
    };
    if share > 0.0 && share < 0.001 { format!("<{}", write(0.001)) } else { write(share) }
}

/// "1 session", "3 sessions": the singular for what the language counts as one (0 too in French).
pub fn plural(locale: Locale, count: u64, one: &str, many: &str) -> String {
    let single = count == 1 || (locale == Locale::Fr && count == 0);
    format!("{count} {}", if single { one } else { many })
}

/// "medium" gives "Medium".
pub fn capitalized(text: &str) -> String {
    let mut rest = text.chars();
    match rest.next() {
        Some(first) => first.to_uppercase().chain(rest).collect(),
        None => String::new(),
    }
}

/// A drive, a UNC share or a root (`shared/paths.ts`).
pub fn is_absolute_folder(path: &str) -> bool {
    match path.as_bytes() {
        [b'/', ..] => true,
        [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
        [b'\\', b'\\', ..] => {
            let mut parts = path[2..].split('\\');
            parts.next().is_some_and(|server| !server.is_empty()) && parts.next().is_some_and(|share| !share.is_empty())
        }
        _ => false,
    }
}

/// The last folder of a path: the project name.
pub fn folder_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(path)
}

/// A path cut after its last `/` or `\`.
pub fn split_path(path: &str) -> (&str, &str) {
    path.split_at(path.rfind(['/', '\\']).map_or(0, |at| at + 1))
}

fn drive(path: &str) -> Option<&str> {
    match path.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => Some(&path[2..]),
        _ => None,
    }
}

/// A folder path without its trailing separator, except for a drive or filesystem root.
pub fn without_trailing_separator(folder: &str) -> &str {
    let is_separator = |c| c == '/' || c == '\\';
    let root = drive(folder).is_some_and(|rest| matches!(rest, "" | "/" | "\\"));
    if root || (!folder.is_empty() && folder.chars().all(is_separator)) { folder } else { folder.trim_end_matches(is_separator) }
}

/// Native full paths on Windows; familiar home-relative paths on Unix.
pub fn home_relative(path: &str) -> String {
    let windows = drive(path).is_some_and(|rest| rest.starts_with(['/', '\\'])) || path.starts_with("\\\\") || path.starts_with("//");
    if windows {
        return path.replace('/', "\\");
    }
    for homes in ["/Users/", "/home/"] {
        if let Some(rest) = path.strip_prefix(homes) {
            let end = rest.find('/').unwrap_or(rest.len());
            if end > 0 {
                return format!("~{}", &rest[end..]);
            }
        }
    }
    path.into()
}

/// A message's preview without its Markdown marks. The page's `plainText` takes the callout and section marks out
/// first (`shared/plain-formats.ts`): give it the text without them.
pub fn without_marks(text: &str) -> String {
    static MARKS: LazyLock<[(Regex, &str); 3]> = LazyLock::new(|| {
        [(r"!?\[([^\]]*)\]\([^)]*\)", "$1"), (r"(?m)^\s{0,3}(?:#{1,6}\s+|>\s?|[-*+]\s+|[0-9]+[.)]\s+)", ""), (r"`+|\*\*|__|~~", "")]
            .map(|(pattern, by)| (Regex::new(pattern).expect("a fixed pattern"), by))
    });
    let mut plain = text.to_string();
    for (pattern, by) in MARKS.iter() {
        plain = pattern.replace_all(&plain, *by).into_owned();
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}
