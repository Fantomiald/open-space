//! The usage view's numbers, from the rows the server reads in Claude Code's transcripts: totals, days, models, projects
//! and the week's rewind (usage.ts). `zone` is where the computer is: the days are local ones.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use jiff::ToSpan;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::alphabetical;
use crate::protocol::{ConversationSpan, CostReport, ModelDay, ModelHour, ProjectDay, Tokens};
use crate::rules::usage::{CostParts, HOUR_MS, RECENT_HOURS, add_tokens, cache_savings_of, cost_of, cost_parts, day_of, total_tokens};

/// The colour slots of the charts: the four models that cost most over the whole report, then all the others.
pub const SERIES_SLOTS: usize = 4;
pub const OTHERS: &str = "others";

/// Which rows to add up: those of the last 24 hours, of the last days (today among them), or of the local days given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Span<'a> {
    LastDay,
    Last(usize),
    Days(&'a [String]),
}

/// The periods the overview looks back over.
pub const PERIODS: [Span<'static>; 4] = [Span::LastDay, Span::Last(7), Span::Last(30), Span::Last(90)];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Metric {
    Cost,
    Tokens,
}

/// A row the report spends on: a day or an hour of one model (and of one project, for the project rows).
#[derive(Debug, Clone, Copy)]
pub struct SpendRow<'a> {
    pub model: &'a str,
    pub fast: bool,
    pub tokens: &'a Tokens,
    pub turns: u64,
    pub day: &'a str,
    pub hour: f64,
    pub project: &'a str,
}

fn of_day(row: &ModelDay) -> SpendRow<'_> {
    SpendRow { model: &row.model, fast: row.fast, tokens: &row.tokens, turns: row.turns, day: &row.day, ..SpendRow::default() }
}

fn of_project(row: &ProjectDay) -> SpendRow<'_> {
    SpendRow { model: &row.model, fast: row.fast, tokens: &row.tokens, day: &row.day, project: &row.project, ..SpendRow::default() }
}

fn of_hour(row: &ModelHour) -> SpendRow<'_> {
    SpendRow { model: &row.model, fast: row.fast, tokens: &row.tokens, turns: row.turns, hour: row.hour, project: &row.project, ..SpendRow::default() }
}

impl Default for SpendRow<'_> {
    fn default() -> Self {
        static NO_TOKENS: Tokens = Tokens { input: 0, output: 0, cache_write_5m: 0, cache_write_1h: 0, cache_read: 0 };
        SpendRow { model: "", fast: false, tokens: &NO_TOKENS, turns: 0, day: "", hour: 0.0, project: "" }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spending {
    pub cost: f64,
    pub tokens: Tokens,
    pub turns: u64,
}

fn add(sum: &mut Spending, row: &SpendRow) {
    sum.cost += cost_of(row.model, row.tokens, row.fast, None);
    sum.tokens = add_tokens(&sum.tokens, row.tokens);
    sum.turns += row.turns;
}

/// `count` local days starting `from` days after `first` ("YYYY-MM-DD"); none for a day that is not one.
fn days_from(first: &str, from: i64, count: usize) -> Vec<String> {
    let Ok(first) = first.parse::<Date>() else { return Vec::new() };
    (0..count as i64).filter_map(|index| first.checked_add((from + index).days()).ok()).map(|day| day.to_string()).collect()
}

/// Local days, oldest first: the `count` days that end with `last`.
pub fn days_until(last: &str, count: usize) -> Vec<String> {
    days_from(last, 1 - count as i64, count)
}

/// `count` local days starting with `first`.
pub fn days_after(first: &str, count: usize) -> Vec<String> {
    days_from(first, 0, count)
}

/// The Monday of the week of a day; empty for a day that is not one.
pub fn monday_of(day: &str) -> String {
    let back = day.parse::<Date>().map_or(0, |date| i64::from(date.weekday().to_monday_zero_offset()));
    days_from(day, -back, 1).pop().unwrap_or_default()
}

/// The hours (their start, epoch ms) of the 24 hours view, oldest first: the report's current hour and the 23 before it.
pub fn hours_of(report: &CostReport) -> Vec<f64> {
    let current = (report.generated_at / HOUR_MS).floor() * HOUR_MS;
    (0..RECENT_HOURS).map(|index| current - (RECENT_HOURS - 1 - index) as f64 * HOUR_MS).collect()
}

/// The hours of the last day; a server older than them sends none.
fn recent_of(report: &CostReport) -> &[ModelHour] {
    report.recent.as_deref().unwrap_or_default()
}

/// The local days of a span counted in days.
fn days_in(report: &CostReport, span: Span, zone: &TimeZone) -> HashSet<String> {
    match span {
        Span::LastDay => HashSet::new(),
        Span::Last(count) => days_until(&day_of(report.generated_at, zone), count).into_iter().collect(),
        Span::Days(days) => days.iter().cloned().collect(),
    }
}

/// The rows of a span: by model (with their answers) and by project.
pub fn rows_of<'a>(report: &'a CostReport, span: Span, zone: &TimeZone) -> (Vec<SpendRow<'a>>, Vec<SpendRow<'a>>) {
    if span == Span::LastDay {
        let recent: Vec<SpendRow> = recent_of(report).iter().map(of_hour).collect();
        return (recent.clone(), recent);
    }
    let wanted = days_in(report, span, zone);
    let models = report.models.iter().filter(|row| wanted.contains(&row.day)).map(of_day).collect();
    let projects = report.projects.iter().filter(|row| wanted.contains(&row.day)).map(of_project).collect();
    (models, projects)
}

/// Rows added up under a key each, the costliest first.
fn ranked<'a>(rows: &[SpendRow<'a>], key: impl Fn(&SpendRow<'a>) -> &'a str) -> Vec<(String, Spending)> {
    let mut found: Vec<(String, Spending)> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        let at = *places.entry(key(row)).or_insert_with(|| {
            found.push((key(row).to_owned(), Spending::default()));
            found.len() - 1
        });
        add(&mut found[at].1, row);
    }
    found.sort_by(|(_, a), (_, b)| b.cost.total_cmp(&a.cost).then_with(|| total_tokens(&b.tokens).cmp(&total_tokens(&a.tokens))));
    found
}

/// The models of the report, those that cost most over all of it first: their order gives them their colour for good.
pub fn series_of(report: &CostReport) -> Vec<String> {
    let rows: Vec<SpendRow> = report.models.iter().map(of_day).collect();
    ranked(&rows, |row| row.model).into_iter().map(|(model, _)| model).collect()
}

/// The chart slot of a model: its name when among the first four of `series`, else the others.
pub fn slot_of<'a>(series: &[String], model: &'a str) -> &'a str {
    if series.iter().take(SERIES_SLOTS).any(|each| each == model) { model } else { OTHERS }
}

/// What was spent under each of `keys`, by colour slot; a row of another key is left out.
fn by_slot<'a, K: Eq + Hash>(rows: impl Iterator<Item = SpendRow<'a>>, keys: &[K], key: impl Fn(&SpendRow) -> K, series: &[String]) -> Vec<BTreeMap<String, Spending>> {
    let places: HashMap<&K, usize> = keys.iter().enumerate().map(|(at, key)| (key, at)).collect();
    let mut found = vec![BTreeMap::new(); keys.len()];
    for row in rows {
        let Some(&at) = places.get(&key(&row)) else { continue };
        add(found[at].entry(slot_of(series, row.model).to_owned()).or_default(), &row);
    }
    found
}

/// What was spent on each of `days`, by colour slot.
pub fn per_day(report: &CostReport, days: &[String], series: &[String]) -> Vec<(String, BTreeMap<String, Spending>)> {
    let values = by_slot(report.models.iter().map(of_day), days, |row| row.day.to_owned(), series);
    days.iter().cloned().zip(values).collect()
}

/// What was spent in each of the last 24 hours (its start), oldest first, by colour slot.
pub fn per_hour(report: &CostReport, series: &[String]) -> Vec<(f64, BTreeMap<String, Spending>)> {
    let hours = hours_of(report);
    let keys: Vec<i64> = hours.iter().map(|&hour| hour as i64).collect();
    let values = by_slot(recent_of(report).iter().map(of_hour), &keys, |row| row.hour as i64, series);
    hours.into_iter().zip(values).collect()
}

pub fn measure(spending: Option<&Spending>, metric: Metric) -> f64 {
    spending.map_or(0.0, |spending| match metric {
        Metric::Cost => spending.cost,
        Metric::Tokens => total_tokens(&spending.tokens) as f64,
    })
}

/// What some rows spent together.
fn sum(rows: &[SpendRow]) -> Spending {
    let mut sum = Spending::default();
    rows.iter().for_each(|row| add(&mut sum, row));
    sum
}

/// What was spent over a span, all models together.
pub fn spent_on(report: &CostReport, span: Span, zone: &TimeZone) -> Spending {
    sum(&rows_of(report, span, zone).0)
}

/// The totals of a span: its spending, its cost by kind of tokens, what the cache saved, its tokens by kind.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub cost: f64,
    pub turns: u64,
    pub tokens: Tokens,
    pub parts: CostParts,
    pub savings: f64,
    pub processed: u64,
    pub cached_input: u64,
    pub uncached_input: u64,
    pub cache_write: u64,
    pub output: u64,
}

/// The totals of some rows (the models' of [`rows_of`]).
pub fn summary_of(rows: &[SpendRow]) -> Summary {
    let Spending { cost, tokens, turns } = sum(rows);
    let mut parts = CostParts::default();
    let mut savings = 0.0;
    for row in rows {
        let more = cost_parts(row.model, row.tokens, row.fast, None);
        parts.input += more.input;
        parts.cache_write += more.cache_write;
        parts.cache_read += more.cache_read;
        parts.output += more.output;
        savings += cache_savings_of(row.model, row.tokens, row.fast);
    }
    Summary {
        cost,
        turns,
        parts,
        savings,
        processed: total_tokens(&tokens),
        cached_input: tokens.cache_read,
        uncached_input: tokens.input,
        cache_write: tokens.cache_write_5m + tokens.cache_write_1h,
        output: tokens.output,
        tokens,
    }
}

/// Each model's spending over a span, the costliest first (fast mode counted with its model).
pub fn by_model(report: &CostReport, span: Span, zone: &TimeZone) -> Vec<(String, Spending)> {
    ranked(&rows_of(report, span, zone).0, |row| row.model)
}

/// Each project's (folder's) spending over a span, the costliest first.
pub fn by_project(report: &CostReport, span: Span, zone: &TimeZone) -> Vec<(String, Spending)> {
    ranked(&rows_of(report, span, zone).1, |row| row.project)
}

/// The conversations active in a span: on one of its days, or (24 hours) since the first hour of the chart.
pub fn conversations_in<'a>(report: &'a CostReport, span: Span, zone: &TimeZone) -> Vec<&'a ConversationSpan> {
    let since = hours_of(report)[0];
    let wanted = days_in(report, span, zone);
    let active = |conversation: &&ConversationSpan| match span {
        Span::LastDay => conversation.end >= since,
        _ => conversation.days.iter().any(|day| wanted.contains(day)),
    };
    report.conversations.iter().filter(active).collect()
}

/// How many conversations were active in a span.
pub fn sessions_in(report: &CostReport, span: Span, zone: &TimeZone) -> usize {
    conversations_in(report, span, zone).len()
}

/// The prompt cache rebuilds over `days`, every project and model together: how many, and what they cost above a read.
pub fn rebuilds_on(report: &CostReport, days: &[String]) -> (u64, f64) {
    let rows = report.rebuilds.iter().flatten().filter(|row| days.contains(&row.day));
    rows.fold((0, 0.0), |(count, usd), row| (count + row.count, usd + row.usd))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rewind {
    pub days: Vec<String>,
    pub minutes: f64,
    pub sessions: usize,
    pub cost: f64,
    /// the three hours in a row with the most activity: its first hour, and its minutes (none for a quiet week)
    pub peak: Option<(usize, f64)>,
    /// the project with the most sessions, and how many
    pub top_project: Option<(String, usize)>,
    /// the day with the most minutes
    pub busiest_day: Option<(String, f64)>,
    pub sessions_by_day: Vec<usize>,
    pub cost_by_day: Vec<(String, BTreeMap<String, Spending>)>,
    /// minutes of activity, [day of the week][hour]
    pub heatmap: Vec<[f64; 24]>,
    pub models: Vec<(String, Spending)>,
}

/// The first of those that score most.
fn most<T>(all: impl Iterator<Item = (T, f64)>) -> Option<(T, f64)> {
    all.fold(None, |best, (item, score)| if score > best.as_ref().map_or(0.0, |(_, most)| *most) { Some((item, score)) } else { best })
}

/// The week that starts on `monday`, told back: time, sessions, cost, when and where most happened.
pub fn rewind_of(report: &CostReport, monday: &str, series: &[String], zone: &TimeZone) -> Rewind {
    let days = days_after(monday, 7);
    let mut heatmap = vec![[0.0; 24]; days.len()];
    for hour in &report.hours {
        let day = days.iter().position(|day| *day == hour.day);
        if let Some(minutes) = day.and_then(|at| heatmap[at].get_mut(hour.hour as usize)) {
            *minutes += hour.minutes;
        }
    }
    let minutes_by_day: Vec<f64> = heatmap.iter().map(|hours| hours.iter().sum()).collect();
    let conversations = conversations_in(report, Span::Days(&days), zone);
    let sessions_by_day = days.iter().map(|day| conversations.iter().filter(|conversation| conversation.days.contains(day)).count()).collect();
    let by_hour: Vec<f64> = (0..24).map(|hour| heatmap.iter().map(|row| row[hour]).sum()).collect();
    let peak = most(by_hour.windows(3).enumerate().map(|(from, three)| (from, three.iter().sum())));
    let mut projects: Vec<(&str, usize)> = Vec::new();
    for conversation in &conversations {
        match projects.iter_mut().find(|(project, _)| *project == conversation.project) {
            Some((_, count)) => *count += 1,
            None => projects.push((&conversation.project, 1)),
        }
    }
    projects.sort_by(|(_, a), (_, b)| b.cmp(a));
    Rewind {
        minutes: minutes_by_day.iter().sum(),
        sessions: conversations.len(),
        cost: spent_on(report, Span::Days(&days), zone).cost,
        peak,
        top_project: projects.first().map(|&(project, count)| (project.to_owned(), count)),
        busiest_day: most(days.iter().cloned().zip(minutes_by_day.iter().copied())),
        sessions_by_day,
        cost_by_day: per_day(report, &days, series),
        heatmap,
        models: by_model(report, Span::Days(&days), zone),
        days,
    }
}

/// One line of the other agents' block: an agent and model over the period.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    pub provider: String,
    pub model: String,
    pub turns: u64,
    pub tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

/// The other agents' turns in a period, from what Snowkite itself saw of its sessions on them, the busiest first.
pub fn agent_usage_in(report: &CostReport, span: Span, zone: &TimeZone) -> Vec<AgentRow> {
    let since = report.generated_at - RECENT_HOURS as f64 * HOUR_MS;
    let wanted = days_in(report, span, zone);
    let in_span = |hour: f64| if span == Span::LastDay { hour > since } else { wanted.contains(&day_of(hour, zone)) };
    let mut rows: Vec<AgentRow> = Vec::new();
    for bucket in report.agents.iter().flatten().filter(|bucket| in_span(bucket.hour)) {
        let at = rows.iter().position(|row| row.provider == bucket.provider && row.model == bucket.model).unwrap_or_else(|| {
            rows.push(AgentRow { provider: bucket.provider.clone(), model: bucket.model.clone(), turns: 0, tokens: None, cost_usd: None });
            rows.len() - 1
        });
        let row = &mut rows[at];
        row.turns += bucket.turns;
        if let Some(tokens) = bucket.tokens.filter(|&tokens| tokens > 0) {
            row.tokens = Some(row.tokens.unwrap_or(0) + tokens);
        }
        if let Some(cost) = bucket.cost_usd.filter(|&cost| cost != 0.0) {
            row.cost_usd = Some(row.cost_usd.unwrap_or(0.0) + cost);
        }
    }
    rows.sort_by(|a, b| b.turns.cmp(&a.turns).then_with(|| alphabetical(&a.provider, &b.provider)).then_with(|| alphabetical(&a.model, &b.model)));
    rows
}
