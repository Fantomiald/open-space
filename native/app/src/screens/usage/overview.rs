//! What was spent over a period: by day or by hour, by kind of tokens, by model, by project, and day by day.

use std::collections::BTreeMap;

use rune::{Cursor, Cx, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, TimeZone, folder_name, home_relative, percent};
use snowkite_core::protocol::CostReport;
use snowkite_core::rules::usage::{HOUR_MS, USAGE_DAYS, day_of, is_priced, model_name, total_tokens};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::usage::{
    AgentRow, Metric, OTHERS, PERIODS, Span, Spending, Summary, agent_usage_in, by_model, by_project, days_until, per_day, per_hour, rebuilds_on, rows_of, series_of, sessions_in,
    spent_on, summary_of,
};
use snowkite_core::words::t;

use super::look::{Chart, Look, Rank, dot, medium};
use super::{days, place_of};
use crate::kit::{Button, Choice, Tone, digits, ring, segmented};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The days listed before the others are asked for.
const DAYS_SHOWN: usize = 7;
const PROJECTS_SHOWN: usize = 8;

type Spent = BTreeMap<String, Spending>;

/// The numbers of a report over a period.
pub struct Figures {
    today: String,
    yesterday: String,
    series: Vec<String>,
    /// today, the last 7 days and the last 30
    tiles: [Spending; 3],
    rebuilds: (u64, f64),
    hours: Vec<(f64, Spent)>,
    days: Vec<(String, Spent)>,
    summary: Summary,
    sessions: usize,
    models: Vec<(String, Spending)>,
    projects: Vec<(String, Spending)>,
    agents: Vec<AgentRow>,
    /// the days something was spent on, the last one first
    recent: Vec<(String, Spent)>,
}

impl Figures {
    fn of(report: &CostReport, period: Span, zone: &TimeZone) -> Self {
        let today = day_of(report.generated_at, zone);
        let series = series_of(report);
        let mut recent = per_day(report, &days_until(&today, USAGE_DAYS as usize), &series);
        recent.retain(|(_, spent)| !spent.is_empty());
        recent.reverse();
        let mut projects = by_project(report, period, zone);
        projects.truncate(PROJECTS_SHOWN);
        let (hours, days) = match period {
            Span::Last(count) => (vec![], per_day(report, &days_until(&today, count), &series)),
            _ => (per_hour(report, &series), vec![]),
        };
        Self {
            yesterday: days_until(&today, 2).swap_remove(0),
            tiles: [1, 7, 30].map(|count| spent_on(report, Span::Last(count), zone)),
            rebuilds: rebuilds_on(report, &days_until(&today, 30)),
            summary: summary_of(&rows_of(report, period, zone).0),
            sessions: sessions_in(report, period, zone),
            models: by_model(report, period, zone),
            agents: agent_usage_in(report, period, zone),
            today,
            series,
            hours,
            days,
            projects,
            recent,
        }
    }

    fn name_of(&self, day: &str, look: &Look) -> String {
        if day == self.today {
            t().usage.today.to_owned()
        } else if day == self.yesterday {
            t().usage.yesterday.to_owned()
        } else {
            days::named(day, look.locale)
        }
    }
}

pub fn view(look: &Look, report: &CostReport, cx: &Cx<Snowkite>) -> Vec<El> {
    let usage = &look.app.usage;
    let figures = usage.figures.get_or_init(|| Figures::of(report, usage.chosen.period, &look.zone));
    let mut all = vec![tiles(look, figures), spending(look, figures, cx), totals(look, &figures.summary), parts(look, &figures.summary)];
    all.push(look.split([models(look, figures), projects(look, figures)]));
    all.extend(agents(look, &figures.agents));
    all.push(by_day(look, report, figures));
    all
}

fn tiles(look: &Look, figures: &Figures) -> El {
    let words = &t().usage;
    let [today, week, month] = &figures.tiles;
    let follows = look.app.state.store.preferences().and_then(|preferences| preferences.cache_timer).unwrap_or(false);
    let (count, usd) = figures.rebuilds;
    let rebuilds = (follows && count > 0).then_some((count, usd));
    // three in a narrow window have room for their words alone
    let small = look.narrow && rebuilds.is_none();
    let mut tiles = vec![
        look.tile(icons::cost(), words.tiles.today, look.dollars(today.cost), Some((words.turns)(today.turns as f64)), small),
        look.tile(icons::trend(), words.tiles.week, look.dollars(week.cost), Some(look.tokens_of(&week.tokens)), small),
        look.tile(icons::week(), words.tiles.month, look.dollars(month.cost), Some(look.tokens_of(&month.tokens)), small),
    ];
    if let Some((count, usd)) = rebuilds {
        let hint = (words.chart.over)(&(words.rebuilds.count)(count as f64), 30.0);
        tiles.push(look.tile(icons::cache(), words.rebuilds.label, look.dollars(usd), Some(hint), false));
    }
    look.tiles(tiles)
}

fn spending(look: &Look, figures: &Figures, cx: &Cx<Snowkite>) -> El {
    let words = &t().usage.chart;
    let chosen = &look.app.usage.chosen;
    let (metric, summary) = (chosen.metric, &figures.summary);
    let cost = metric == Metric::Cost;
    let total = if cost { look.dollars(summary.cost) } else { look.tokens(summary.processed) };
    let what = if cost { words.metrics.cost } else { words.metrics.tokens };
    let (title, over, name) = match chosen.period {
        Span::Last(days) => (if cost { words.cost } else { words.tokens }, (words.over)(&total, days as f64), (words.label)(what, days as f64)),
        _ => (if cost { words.cost_hourly } else { words.tokens_hourly }, (words.over_hours)(&total), (words.label_hours)(what)),
    };
    let sub = text(format!("{over} · {}", (words.sessions)(figures.sessions as f64))).font(sizes::BODY).color(look.theme.colors.text).wrap();
    let metrics = vec![Choice::new("cost", words.metrics.cost), Choice::new("tokens", words.metrics.tokens)];
    let metrics = segmented("usage-metric", words.metric, metrics, Some(usize::from(!cost))).on_choose(|app: &mut Snowkite, at, _: &mut Tx| {
        app.usage.chosen.metric = if at == 0 { Metric::Cost } else { Metric::Tokens };
    });
    let periods = PERIODS.map(|period| match period {
        Span::Last(days) => Choice::new(days.to_string(), (words.ranges)(days as f64)),
        _ => Choice::new("24h", words.range_hours),
    });
    let periods = segmented("usage-period", words.range, periods.into(), place_of(chosen.period)).on_choose(|app: &mut Snowkite, at, _: &mut Tx| {
        app.usage.chosen.period = PERIODS[at];
        app.usage.chosen.column = None;
        app.usage.figures.take();
    });
    let controls = row().flex_wrap().gap(8.0).child(metrics.build(look.theme)).child(periods.build(look.theme));
    let head = row().w_full().flex_wrap().gap(12.0).items_start().justify_between().child(col().gap(2.0).child(look.eyebrow(title)).child(sub)).child(controls);
    if summary.processed == 0 {
        return look.card(title, [head, look.nothing()]);
    }
    let hour = |at: f64| format::hour(look.locale, look.clock, &look.zone, at as i64);
    // the server cuts hours on UTC boundaries: in a half-hour time zone a column's label is off by those 30 minutes
    let hours = figures.hours.iter().map(|(at, spent)| ((words.hour_range)(&hour(*at), &hour(at + HOUR_MS)), hour(*at), spent));
    let days = figures.days.iter().map(|(day, spent)| (figures.name_of(day, look), days::short(day, look.locale), spent));
    let chart = Chart { key: "usage-chart", name: &name, label_width: 60.0 };
    look.card(title, [head, look.legend(&figures.series), look.spent(chart, hours.chain(days).collect(), &figures.series, metric, cx)])
}

fn totals(look: &Look, summary: &Summary) -> El {
    let words = &t().usage.totals;
    let c = &look.theme.colors;
    let all = [
        (words.processed, look.tokens(summary.processed)),
        (words.cached_input, look.tokens(summary.cached_input)),
        (words.uncached_input, look.tokens(summary.uncached_input)),
        (words.output, look.tokens(summary.output)),
        (words.savings, look.dollars(summary.savings)),
    ];
    let all = all.map(|(name, value)| col().gap(2.0).child(look.small(name.to_owned()).wrap()).child(digits(text(value).font(sizes::HEADING).color(c.text))));
    look.card(words.title, [look.eyebrow(words.title), look.cells(all.into(), 120.0)])
}

fn parts(look: &Look, summary: &Summary) -> El {
    let words = &t().usage.parts;
    let c = &look.theme.colors;
    if summary.cost == 0.0 {
        return look.card(words.title, [look.eyebrow(words.title), look.nothing()]);
    }
    let spent = &summary.parts;
    let all = [
        (words.input, spent.input, c.working),
        (words.cache_write, spent.cache_write, c.permission),
        (words.cache_read, spent.cache_read, c.reply),
        (words.output, spent.output, c.compact),
    ];
    let shares = all.iter().filter(|(_, cost, _)| *cost > 0.0).map(|(_, cost, color)| el().h_full().grow((cost / summary.cost) as f32).flex_basis(0.0).min_w(2.0).fill(*color));
    let bar = row().w_full().h(12.0).gap(2.0).radius(6.0).clip_rounded(6.0).fill(c.chart_grid).role("img").label(words.label).children(shares);
    let legend = all.map(|(name, cost, color)| {
        let value = digits(text(look.dollars(cost)).font(sizes::HEADING).color(c.text));
        let share = look.small(percent(look.locale, cost / summary.cost));
        let name = row().w_full().gap(8.0).items_center().child(dot(color)).child(look.small(name.to_owned()).truncate().shrink().min_w(0.0));
        col().gap(2.0).child(name).child(row().pl(16.0).gap(8.0).items_baseline().child(value).child(share))
    });
    look.card(words.title, [look.eyebrow(words.title), bar, look.cells(legend.into(), 128.0)])
}

fn models(look: &Look, figures: &Figures) -> El {
    let words = &t().usage;
    let whole = figures.summary.cost;
    let rows = figures.models.iter().map(|(model, spent)| {
        let (color, priced) = (look.color_of(&figures.series, model), is_priced(model));
        Rank {
            color: Some(color),
            mark: dot(color),
            title: look.title(model_name(model)),
            detail: look.detail(&spent.tokens),
            cost: spent.cost,
            price: if priced { look.dollars(spent.cost) } else { words.unpriced.to_owned() },
            share: (priced && whole > 0.0).then(|| percent(look.locale, spent.cost / whole)),
        }
    });
    look.card(words.by_model, [look.eyebrow(words.by_model), look.ranking(words.by_model, rows.collect())])
}

fn projects(look: &Look, figures: &Figures) -> El {
    let words = &t().usage;
    let rows = figures.projects.iter().enumerate().map(|(at, (project, spent))| {
        let title = if project.is_empty() { look.title(words.no_project.to_owned()) } else { look.title(folder_name(project).to_owned()).help(home_relative(project)) };
        Rank {
            color: None,
            mark: icons::sized(icons::folder(), sizes::ICON_MD).color(look.theme.colors.text_muted),
            title: title.key(format!("usage-project-{at}")),
            detail: look.tokens_of(&spent.tokens),
            cost: spent.cost,
            price: look.dollars(spent.cost),
            share: None,
        }
    });
    look.card(words.by_project, [look.eyebrow(words.by_project), look.ranking(words.by_project, rows.collect())])
}

/// What the sessions run on other agents used in the period, when there were some.
fn agents(look: &Look, rows: &[AgentRow]) -> Option<El> {
    if rows.is_empty() {
        return None;
    }
    let words = &t().usage.agents;
    let nobody = snowkite_core::protocol::Preferences::default();
    let preferences = look.app.state.store.preferences().unwrap_or(&nobody);
    let lines = rows.iter().enumerate().map(|(at, one)| {
        let name = agent_name(&one.provider, preferences);
        let title = if one.model.is_empty() { name } else { format!("{name} · {}", one.model) };
        let tokens = one.tokens.map(|count| (t().usage.tokens_short)(&look.tokens(count)));
        let detail: Vec<String> = [(t().usage.turns)(one.turns as f64)].into_iter().chain(tokens).collect();
        let price = one.cost_usd.map_or_else(|| words.no_cost.to_owned(), |cost| look.dollars(cost));
        look.ranked(at, look.title(title), detail.join(" · "), None, price, None)
    });
    let what = text(words.what).font(sizes::BODY).color(look.theme.colors.text).wrap();
    let head = col().w_full().gap(2.0).child(look.eyebrow(words.title)).child(what);
    Some(look.card(words.title, [head, col().w_full().role("list").label(words.title).children(lines)]))
}

fn by_day(look: &Look, report: &CostReport, figures: &Figures) -> El {
    let words = &t().usage;
    let c = &look.theme.colors;
    let chosen = &look.app.usage.chosen;
    let shown = if chosen.all_days { figures.recent.len() } else { DAYS_SHOWN };
    let lines = figures.recent.iter().take(shown).enumerate().map(|(at, (day, spent))| {
        let open = chosen.open_day.as_deref() == Some(day);
        let edge = (at > 0).then(|| el().w_full().h(1.0).fill(c.border));
        let one = col().key(format!("usage-day-{at}-line")).w_full().role("listitem").children(edge).child(day_line(look, figures, at, day, spent, open));
        one.children(open.then(|| day_detail(look, report, figures, at, day)))
    });
    let list = col().w_full().role("list").label(words.by_day).children(lines);
    let older = figures.recent.len().saturating_sub(shown);
    let more = (older > 0).then(|| {
        let more = Button::new("usage-more", (words.more)(older as f64)).tone(Tone::Quiet);
        row().w_full().child(more.on_press(|app: &mut Snowkite, _: &mut Tx| app.usage.chosen.all_days = true).build(look.theme))
    });
    look.card(words.by_day, [Some(look.eyebrow(words.by_day)), Some(list), more].into_iter().flatten())
}

fn day_line(look: &Look, figures: &Figures, at: usize, day: &str, spent: &Spent, open: bool) -> El {
    let c = &look.theme.colors;
    let mut entries: Vec<_> = spent.iter().collect();
    entries.sort_by(|(_, a), (_, b)| b.cost.total_cmp(&a.cost));
    let cost = look.dollars(entries.iter().map(|(_, spending)| spending.cost).sum());
    let tokens = (t().usage.tokens_short)(&look.tokens(entries.iter().map(|(_, spending)| total_tokens(&spending.tokens)).sum()));
    let models: Vec<String> = entries.iter().map(|(model, _)| if *model == OTHERS { t().usage.chart.others.to_owned() } else { model_name(model) }).collect();
    let (name, models) = (figures.name_of(day, look), models.join(", "));
    let said = [&name, &models, &tokens, &cost].map(String::as_str).join(", ");

    let mark = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_MD).color(c.text_muted);
    let cost = digits(text(cost).font(medium()).color(c.text));
    let rest = |inside: El| row().grow(1.0).flex_basis(0.0).min_w(0.0).child(inside.truncate());
    let line = row().key(format!("usage-day-{at}")).w_full().py(8.0).gap(12.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer);
    let line = line.child(mark).child(text(name).font(medium()).color(c.text).nowrap());
    let line = if look.narrow {
        line.child(rest(look.small(tokens))).child(cost)
    } else {
        line.child(rest(look.small(models))).child(look.small(tokens)).child(row().w(88.0).justify_end().child(cost))
    };
    let turned = (!open).then(|| day.to_owned());
    let press = move |app: &mut Snowkite, _: &mut Tx| app.usage.chosen.open_day.clone_from(&turned);
    headless::Button::new(ring(line, look.theme)).label(said).on_press(press).build().expanded(open)
}

/// Each model of a day.
fn day_detail(look: &Look, report: &CostReport, figures: &Figures, at: usize, day: &str) -> El {
    let c = &look.theme.colors;
    let day = [day.to_owned()];
    let lines = by_model(report, Span::Days(&day), &look.zone).into_iter().map(|(model, spent)| {
        let name = text(model_name(&model)).font(TextStyle { weight: sizes::REGULAR, ..medium() }).color(c.text).truncate().shrink().min_w(0.0);
        let name = row().w(128.0).gap(8.0).items_center().child(dot(look.color_of(&figures.series, &model))).child(name);
        let detail = row().grow(1.0).flex_basis(0.0).min_w(0.0).child(look.small(look.detail(&spent.tokens)).truncate());
        let cost = digits(text(look.dollars(spent.cost)).font(medium()).color(c.text));
        row().w_full().gap(12.0).items_center().role("listitem").child(name).child(detail).child(cost)
    });
    let list = col().key(format!("usage-day-{at}-detail")).w_full().px(12.0).py(8.0).gap(4.0).radius(sizes::RADIUS_MD).fill(c.canvas).role("list");
    col().w_full().pl(28.0).pb(8.0).child(list.children(lines))
}
