//! When to ask for a star on GitHub (star-prompt.ts). The record is written as the page writes it.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;
use serde_json::Value;

pub const DAYS_NEEDED: usize = 3;
pub const FINISHED_NEEDED: usize = 10;
pub const LATER_DAYS: f64 = 14.0;
pub const MOST_POSTPONED: u32 = 3;
const DAY: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StarPrompt {
    pub days: Vec<String>,
    pub finished: Vec<String>,
    pub later: f64,
    pub postponed: u32,
    pub over: bool,
}

/// The local day of a time, "2026-12-1": without zeros, unlike the days of the usage.
fn day_of(now: f64, zone: &TimeZone) -> Option<String> {
    let date = Timestamp::from_millisecond(now as i64).ok()?.to_zoned_datetime(zone.clone()).date();
    Some(format!("{}-{}-{}", date.year(), date.month(), date.day()))
}

pub fn with_day(mut prompt: StarPrompt, now: f64, zone: &TimeZone) -> StarPrompt {
    if let Some(day) = day_of(now, zone).filter(|day| prompt.days.len() < DAYS_NEEDED && !prompt.days.contains(day)) {
        prompt.days.push(day);
    }
    prompt
}

pub fn with_finished(mut prompt: StarPrompt, session: &str) -> StarPrompt {
    if prompt.finished.len() < FINISHED_NEEDED && !prompt.finished.iter().any(|each| each == session) {
        prompt.finished.push(session.to_owned());
    }
    prompt
}

pub fn star_due(prompt: &StarPrompt, now: f64) -> bool {
    !prompt.over && prompt.postponed < MOST_POSTPONED && prompt.days.len() >= DAYS_NEEDED && prompt.finished.len() >= FINISHED_NEEDED && now >= prompt.later
}

pub fn postponed(prompt: StarPrompt, now: f64) -> StarPrompt {
    StarPrompt { postponed: prompt.postponed.saturating_add(1), later: now + LATER_DAYS * DAY, ..prompt }
}

pub fn ended(prompt: StarPrompt) -> StarPrompt {
    StarPrompt { over: true, ..prompt }
}

/// The record read back: what is missing or broken in it is fresh.
pub fn parse_prompt(raw: &Value) -> StarPrompt {
    let strings = |key: &str| raw.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect();
    StarPrompt {
        days: strings("days"),
        finished: strings("finished"),
        later: raw.get("later").and_then(Value::as_f64).unwrap_or(0.0),
        postponed: raw.get("postponed").and_then(Value::as_f64).unwrap_or(0.0) as u32,
        over: raw.get("over") == Some(&Value::Bool(true)),
    }
}
