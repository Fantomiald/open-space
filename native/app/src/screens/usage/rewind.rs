//! A week told back: how long the agents worked, on what, when, and what it cost.

use rune::{Cx, El, LiveRegion, Shadow, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::{TimeZone, folder_name};
use snowkite_core::protocol::CostReport;
use snowkite_core::rules::usage::{USAGE_DAYS, day_of, is_priced, model_name};
use snowkite_core::state::accounts::usage::{Metric, Rewind, days_after, days_until, monday_of, rewind_of, series_of};
use snowkite_core::words::t;

use super::days;
use super::look::{Chart, Column, Look, Rank, dot};
use crate::kit::frames::empty;
use crate::kit::{digits, icon_button};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The numbers of a week, and the weeks around it.
pub struct Told {
    monday: String,
    /// the first days of the weeks beside it, none past the days kept or past this week
    before: Option<String>,
    after: Option<String>,
    series: Vec<String>,
    week: Rewind,
}

impl Told {
    fn of(report: &CostReport, monday: Option<&String>, zone: &TimeZone) -> Self {
        let today = day_of(report.generated_at, zone);
        let this = monday_of(&today);
        let monday = monday.cloned().unwrap_or_else(|| this.clone());
        let oldest = days_until(&today, USAGE_DAYS as usize).first().map(|day| monday_of(day)).unwrap_or_default();
        let series = series_of(report);
        Self {
            before: (monday > oldest).then(|| days_until(&monday, 8).swap_remove(0)),
            after: (monday < this).then(|| days_after(&monday, 8).pop().unwrap_or_default()),
            week: rewind_of(report, &monday, &series, zone),
            monday,
            series,
        }
    }
}

pub fn view(look: &Look, report: &CostReport, cx: &Cx<Snowkite>) -> Vec<El> {
    let usage = &look.app.usage;
    let told = usage.told.get_or_init(|| Told::of(report, usage.chosen.monday.as_ref(), &look.zone));
    let week = &told.week;
    let mut all = vec![steps(look, told), tiles(look, week)];
    if week.minutes == 0.0 && week.cost == 0.0 {
        let words = &t().common.empty.quiet_week;
        all.push(empty(icons::gauge(), words.title, Some(words.text), look.theme).py(40.0));
        return all;
    }
    all.push(look.split([sessions(look, week, cx), costs(look, told, cx)]));
    all.push(look.split([heat(look, week), models(look, told)]));
    all
}

/// The week shown, and the ones beside it.
fn steps(look: &Look, told: &Told) -> El {
    let words = &t().usage.rewind;
    let step = |key: &str, name: &str, icon: El, to: &Option<String>| {
        let to = to.clone();
        let button = icon_button(key, name, icon).disabled(to.is_none());
        let button = button.on_press(move |app: &mut Snowkite, _: &mut Tx| {
            app.usage.chosen.monday.clone_from(&to);
            app.usage.chosen.column = None;
            app.usage.chosen.cell = None;
            app.usage.told.take();
        });
        button.build(look.theme)
    };
    let last = told.week.days.last().map_or("", String::as_str);
    let range = format!("{} - {}", days::short(&told.monday, look.locale), days::short(last, look.locale));
    let said = digits(text(range.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM)).color(look.theme.colors.text));
    let said = row().min_w(160.0).justify_center().role("status").label(range).live_region(LiveRegion::Polite).child(said);
    let line = row().w_full().gap(12.0).items_center().justify_center();
    line.child(step("usage-week-before", words.previous, icons::chevron_left(), &told.before)).child(said).child(step(
        "usage-week-after",
        words.next,
        icons::chevron_right(),
        &told.after,
    ))
}

fn tiles(look: &Look, week: &Rewind) -> El {
    let words = &t().usage.rewind;
    let none = || (words.none.to_owned(), None);
    let peak = week.peak.map_or_else(none, |(from, minutes)| ((words.hours)(from as f64, from as f64 + 3.0), Some((words.peak_hint)(&look.minutes(minutes)))));
    let project = week.top_project.as_ref().map_or_else(none, |(project, count)| {
        let name = folder_name(project);
        ((if name.is_empty() { t().usage.no_project } else { name }).to_owned(), Some((words.top_project_hint)(*count as f64)))
    });
    let day = week.busiest_day.as_ref().map_or_else(none, |(day, minutes)| {
        let name = days::long_weekday(day, look.locale).to_owned();
        (name, Some((words.busiest_day_hint)(&look.minutes(*minutes))))
    });
    let hint = |words: &str| Some(words.to_owned());
    look.tiles(vec![
        look.tile(icons::clock(), words.agent_time, look.minutes(week.minutes), hint(words.agent_time_hint), false),
        look.tile(icons::activity(), words.sessions, week.sessions.to_string(), hint(words.sessions_hint), false),
        look.tile(icons::cost(), words.cost, look.dollars(week.cost), hint(words.cost_hint), false),
        look.tile(icons::peak(), words.peak, peak.0, peak.1, false),
        look.tile(icons::folder(), words.top_project, project.0, project.1, false),
        look.tile(icons::week(), words.busiest_day, day.0, day.1, false),
    ])
}

fn sessions(look: &Look, week: &Rewind, cx: &Cx<Snowkite>) -> El {
    let words = &t().usage.rewind;
    let columns = week.days.iter().zip(&week.sessions_by_day).map(|(day, count)| Column {
        title: days::long_weekday(day, look.locale).to_owned(),
        label: days::weekday(day, look.locale),
        values: vec![*count as f64],
        lines: vec![(None, words.sessions.to_owned(), count.to_string())],
    });
    let chart = Chart { key: "usage-sessions", name: words.sessions_by_day, label_width: 32.0 };
    let chart = look.columns(chart, columns.collect(), &[look.theme.colors.text_muted], |value| value.round().to_string(), cx);
    look.card(words.sessions_by_day, [look.eyebrow(words.sessions_by_day), chart])
}

fn costs(look: &Look, told: &Told, cx: &Cx<Snowkite>) -> El {
    let words = &t().usage.rewind;
    let columns = told.week.cost_by_day.iter().map(|(day, spent)| (days::long_weekday(day, look.locale).to_owned(), days::weekday(day, look.locale), spent));
    let chart = Chart { key: "usage-costs", name: words.cost_by_day, label_width: 32.0 };
    look.card(words.cost_by_day, [look.eyebrow(words.cost_by_day), look.spent(chart, columns.collect(), &told.series, Metric::Cost, cx)])
}

/// The activity of each hour of the week, from pale to bright.
fn heat(look: &Look, week: &Rewind) -> El {
    const GAP: f32 = 3.0;
    let words = &t().usage.rewind;
    let c = &look.theme.colors;
    let levels = [c.heat_0, c.heat_1, c.heat_2, c.heat_3, c.heat_4];
    let most = week.heatmap.iter().flatten().copied().fold(1.0, f64::max);
    let pointed = look.app.usage.chosen.cell;
    let line = |name: El, cells: Vec<El>| row().w_full().gap(GAP).items_center().child(row().w(28.0).child(name)).children(cells);
    let cell = || el().grow(1.0).flex_basis(0.0).min_w(0.0);
    let hours = (0..24).map(|hour| {
        let name = if hour % 3 == 0 { hour.to_string() } else { String::new() };
        // wider than its column, over the empty ones after it
        cell().h(16.0).child(row().absolute(0.0, 0.0).size(20.0, 16.0).child(digits(text(name).font(sizes::CAPTION).color(c.text_muted))))
    });
    let mut map = col().key("usage-heat").w_full().gap(GAP).role("img").label(words.heatmap_label).child(line(el(), hours.collect()));
    for (day, minutes) in week.heatmap.iter().enumerate() {
        let name: String = days::weekday(&week.days[day], look.locale).chars().take(2).collect();
        let name = text(snowkite_core::help::format::capitalized(&name)).font(sizes::SMALL).color(c.text_muted);
        let cells = minutes.iter().enumerate().map(|(hour, minutes)| {
            let level = if *minutes == 0.0 { 0 } else { ((minutes / most * 4.0).ceil() as usize).min(4) };
            let square = cell().key(format!("usage-heat-{day}-{hour}")).aspect_ratio(1.0).radius(3.0).fill(levels[level]);
            let square = square.on_hover_change(move |app: &mut Snowkite, over, _: &mut Tx| {
                let kept = &mut app.usage.chosen.cell;
                if over {
                    *kept = Some((day, hour));
                } else if *kept == Some((day, hour)) {
                    *kept = None;
                }
            });
            if pointed == Some((day, hour)) { square.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.5, color: c.text, inset: false }) } else { square }
        });
        map = map.child(line(name, cells.collect()));
    }
    // a space keeps the line's height while nothing is pointed at
    let caption = pointed.map_or_else(
        || "\u{a0}".to_owned(),
        |(day, hour)| {
            let when = (words.hours)(hour as f64, hour as f64 + 1.0);
            format!("{} {when} : {}", days::long_weekday(&week.days[day], look.locale), look.minutes(week.heatmap[day][hour]))
        },
    );
    look.card(words.heatmap, [look.eyebrow(words.heatmap), map, look.small(caption).live_region(LiveRegion::Polite)])
}

fn models(look: &Look, told: &Told) -> El {
    let words = &t().usage;
    let rows = told.week.models.iter().map(|(model, spent)| {
        let color = look.color_of(&told.series, model);
        Rank {
            color: Some(color),
            mark: dot(color),
            title: look.title(model_name(model)),
            detail: format!("{} · {}", (words.turns)(spent.turns as f64), look.tokens_of(&spent.tokens)),
            cost: spent.cost,
            price: if is_priced(model) { look.dollars(spent.cost) } else { words.unpriced.to_owned() },
            share: None,
        }
    });
    look.card(words.rewind.models, [look.eyebrow(words.rewind.models), look.ranking(words.rewind.models, rows.collect())])
}
