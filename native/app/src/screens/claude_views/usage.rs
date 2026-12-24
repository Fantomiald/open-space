//! /usage: the limits of the plan, what this session took, and what weighed on the week.

use std::time::{SystemTime, UNIX_EPOCH};

use atrium_core::help::format::{Locale, capitalized, duration};
use atrium_core::protocol::{Inspection, LimitKind, UsageLimit, UsageReport, UsageShare};
use atrium_core::rules::js;
use atrium_core::state::list::labels::{Words, locale};
use atrium_core::words::t;
use rune::{Cx, El, TextStyle, col, el, row, text};

use super::{heading, note};
use crate::Atrium;
use crate::kit::digits;
use crate::kit::shown::meter;
use crate::screens::accounts::claude::reset_label;
use crate::screens::changes::line_counts;
use crate::theme::{Theme, sizes};

pub(super) fn report(answer: &Inspection) -> Option<&UsageReport> {
    match answer {
        Inspection::Usage { report } => Some(report),
        _ => None,
    }
}

/// Dollars to the cent: "$1,736.20". French says whose dollars: "1 736,20 $US".
pub(super) fn money(locale: Locale, amount: f64) -> String {
    let cents = js::round(amount * 100.0).max(0.0) as u64;
    let (thousands, point) = if locale == Locale::Fr { ("\u{202f}", ',') } else { (",", '.') };
    let whole = (cents / 100).to_string();
    let groups: Vec<&str> = whole.as_bytes().rchunks(3).rev().filter_map(|group| std::str::from_utf8(group).ok()).collect();
    let written = format!("{}{point}{:02}", groups.join(thousands), cents % 100);
    if locale == Locale::Fr { format!("{written}\u{a0}$US") } else { format!("${written}") }
}

fn limit(key: String, of: &UsageLimit, now: f64, theme: &Theme) -> El {
    let c = &theme.colors;
    let (words, quota) = (&t().session.usage.limits, &t().common.quota);
    let name = match of.kind {
        LimitKind::Session => words.session.to_owned(),
        LimitKind::Weekly => words.weekly.to_owned(),
        LimitKind::WeeklyModel => (words.weekly_model)(of.model.as_deref().unwrap_or_default()),
        _ => words.other.to_owned(),
    };
    let reset = of.resets_at.filter(|at| *at != 0.0).map_or_else(|| quota.reset_unknown.to_owned(), |at| (quota.resets_at)(&reset_label(at, now)));
    let used = digits(text((t().common.percent)(js::round(of.percent))).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(21.0))).color(c.text);
    let title = text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(c.text).wrap().grow(1.0).min_w(0.0);
    let bar = meter(&key, &name, (of.percent / 100.0) as f32, theme).h(8.0).radius(4.0).clip_rounded(4.0);
    col().w_full().gap(4.0).role("listitem").child(row().w_full().gap(12.0).items_baseline().child(title).child(used)).child(bar).child(note(reset, theme))
}

/// The plan, and the rest.
pub(super) fn draw(app: &Atrium, id: &str, report: &UsageReport, cx: &mut Cx<Atrium>) -> (String, El) {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.usage;
    let summary = if report.plan.is_empty() { words.no_plan.to_owned() } else { (words.plan)(&capitalized(&report.plan)) };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64);

    let limits = (!report.limits.is_empty()).then(|| {
        let rows = report.limits.iter().enumerate().map(|(at, of)| limit(format!("usage-{id}-limit-{at}"), of, now, theme));
        col().w_full().gap(16.0).role("list").label(words.label).children(rows)
    });

    let spent = &report.session;
    let written = |words: String| digits(text(words).font(TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM).lh(21.0))).color(c.text);
    let fact = |name: &str, value: El| col().grow(1.0).flex_basis(0.0).min_w(0.0).child(note(name.to_owned(), theme)).child(value);
    let time = |span: f64| written(duration(&Words, span as i64));
    let facts = [
        [fact(words.cost, written(money(locale(), spent.cost_usd))), fact(words.duration, time(spent.duration_ms))],
        [fact(words.api_time, time(spent.api_ms)), fact(words.lines, line_counts(spent.lines_added, spent.lines_removed, cx))],
    ];
    let facts = col().w_full().gap(12.0).children(facts.map(|pair| row().w_full().gap(12.0).children(pair)));
    let session = col().w_full().pt(12.0).child(heading(words.session, theme)).child(el().h(4.0)).child(facts);
    let session = session.children((!report.plan.is_empty()).then(|| note(words.cost_note.to_owned(), theme).pt(8.0)));

    let week = report.week.as_ref().and_then(|week| {
        let shares = [(words.skills, &week.skills), (words.agents, &week.agents), (words.mcp_servers, &week.mcp_servers)];
        let columns: Vec<El> = shares.into_iter().filter(|(_, items)| !items.is_empty()).map(|(title, items)| weights(title, items, theme)).collect();
        (!columns.is_empty()).then(|| {
            let whole = col().w_full().pt(12.0).child(heading(words.week, theme)).child(el().h(4.0));
            let whole = whole.child(note((words.week_counts)(week.requests as f64, week.sessions as f64), theme));
            whole.child(row().w_full().py(8.0).gap(16.0).flex_wrap().items_start().children(columns)).child(note(words.week_note.to_owned(), theme))
        })
    });
    (summary, col().w_full().gap(12.0).children(limits).child(session).children(week))
}

/// What weighed on the week, of one kind.
fn weights(title: &str, items: &[UsageShare], theme: &Theme) -> El {
    let c = &theme.colors;
    let rows = items.iter().map(|item| {
        let name = text(item.name.clone()).font(sizes::SMALL).color(c.text).truncate().grow(1.0).min_w(0.0).help(item.name.clone());
        let percent = digits(text((t().common.percent)(item.percent)).font(sizes::SMALL)).color(c.text_muted);
        let part = el().h_full().w_frac((item.percent / 100.0).clamp(0.02, 1.0) as f32).radius(2.0).fill(c.accent);
        let bar = el().w_full().h(4.0).radius(2.0).clip_rounded(2.0).fill(c.canvas).child(part).a11y_hidden();
        col().w_full().gap(2.0).role("listitem").child(row().w_full().gap(8.0).child(name).child(percent)).child(bar)
    });
    let list = col().w_full().gap(8.0).role("list").label(title).children(rows);
    let title = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(c.text).role("heading");
    col().grow(1.0).flex_basis(144.0).min_w(0.0).gap(4.0).child(title).child(list)
}
