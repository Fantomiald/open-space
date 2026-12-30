//! What each account and agent used, for the menu of the header: a line each, and the rest on a card beside it.

use rune::time::LocalTime;
use rune::{Align, Color, El, OwnedIcon, Side, TextStyle, col, el, icon, row, text};
use snowkite_core::help::format::{self, Locale, capitalized, usage_level};
use snowkite_core::protocol::{AccountInfo, QuotaWindow, WorkerCli, WorkerLimit};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::tells_usage;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::spend::{amount_text, spent_text, uncounted_mark};
use snowkite_core::state::accounts::windows::{limit_window_name, limit_window_short, live_limits, quota_window_name};
use snowkite_core::state::list::labels::{self, Words};
use snowkite_core::words::t;

use super::{menu, read};
use crate::kit::digits;
use crate::screens::menus::cli_badge;
use crate::screens::shared::marks::live_quota;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub const ROW: &str = "usage-row-";
const STALE_MS: f64 = 3_600_000.0;
const FIVE_HOURS: f64 = 300.0;
const WEEK: f64 = 10_080.0;

#[derive(Clone)]
pub enum Choice {
    Account(String),
    Agent(WorkerCli),
}

struct Window {
    label: String,
    value: f64,
    reset: String,
    /// its length in short, when it is not the week the column is for
    tag: Option<String>,
}

struct Spent {
    amount: String,
    budget: String,
    value: f64,
}

pub struct UsageRow {
    pub key: String,
    pub name: String,
    pub badge: El,
    pub choice: Choice,
    pub checked: bool,
    pub disabled: bool,
    pub uncounted: Option<&'static str>,
    /// read out in place of what is drawn
    pub said: String,
    meta: String,
    five: Option<usize>,
    longer: Option<usize>,
    windows: Vec<Window>,
    pub note: Option<String>,
    hint: Option<&'static str>,
    seen: Option<String>,
    spent: Option<Spent>,
}

const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const DAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// "today at 19:40", "Monday at 14:00": `help::format::reset_label` on the system's clock, whose time zone only the
/// core's own library reads.
pub fn reset_label(at: f64, now: f64) -> String {
    let at = if at < 1e12 { at * 1000.0 } else { at };
    at_the_clock(at, LocalTime::at(at as i64), now, LocalTime::at(now as i64))
}

fn at_the_clock(at: f64, then: LocalTime, now: f64, today: LocalTime) -> String {
    let words = &t().common.reset;
    // the days since 1970 where the user is: the first one was a Thursday
    let day = |at: f64, time: LocalTime| (at as i64 + i64::from(time.offset) * 1000).div_euclid(86_400_000);
    let then_day = day(at, then);
    let day = match then_day - day(now, today) {
        ..=0 => words.today.to_owned(),
        1 => words.tomorrow.to_owned(),
        2..7 => (if labels::locale() == Locale::Fr { DAYS_FR } else { DAYS_EN })[(then_day + 3).rem_euclid(7) as usize].to_owned(),
        _ => (words.on_date)(f64::from(then.day), &format!("{:02}", then.month)),
    };
    (words.at)(&day, &format!("{:02}:{:02}", then.hour, then.minute))
}

fn window(label: String, value: f64, resets_at: Option<f64>, now: f64) -> Window {
    let words = &t().common.quota;
    let reset = resets_at.filter(|at| *at != 0.0).map_or_else(|| words.reset_unknown.to_owned(), |at| (words.resets_at)(&reset_label(at, now)));
    Window { label, value, reset, tag: None }
}

fn account_window(of: &QuotaWindow, now: f64) -> Window {
    let words = &t().common.accounts;
    let label = match of.name.as_str() {
        "five_hour" => words.five_hour.to_owned(),
        "seven_day" => capitalized(words.week),
        name => quota_window_name(name),
    };
    window(label, read::percent(of.utilization), of.resets_at, now)
}

fn agent_window(of: &WorkerLimit, now: f64) -> Window {
    let words = &t().common.accounts;
    let (label, tag) = if of.window_minutes == FIVE_HOURS {
        (words.five_hour.to_owned(), None)
    } else if of.window_minutes == WEEK {
        (capitalized(words.week), None)
    } else {
        (capitalized(&limit_window_name(of.window_minutes)), Some(limit_window_short(of.window_minutes)))
    };
    Window { tag, ..window(label, js::round(of.percent).clamp(0.0, 100.0), Some(of.resets_at), now) }
}

fn fullest(windows: &[Window], but: Option<usize>) -> Option<usize> {
    let others = (0..windows.len()).filter(|at| Some(*at) != but);
    others.reduce(|most, at| if windows[at].value > windows[most].value { at } else { most })
}

fn joined(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

pub fn account_row(account: &AccountInfo, checked: bool, now: f64, theme: &Theme) -> UsageRow {
    let words = &t().common.accounts;
    let name = read::name(account).to_owned();
    let mut row = UsageRow {
        key: format!("{ROW}{}", read::stored(&account.id)),
        badge: read::account_badge(account, 24.0, theme),
        choice: Choice::Account(account.id.clone()),
        checked,
        disabled: account.needs_sign_in(),
        uncounted: None,
        said: String::new(),
        meta: menu::known(account),
        five: None,
        longer: None,
        windows: vec![],
        note: None,
        hint: None,
        seen: None,
        spent: None,
        name,
    };
    if let Some(api) = &account.api {
        let provider = words.providers.get(api.provider.as_str()).filter(|provider| *provider != row.name).unwrap_or_default();
        row.meta = joined([provider.to_owned(), spent_text(account)]);
        if row.disabled {
            row.note = Some(words.no_key.to_owned());
            return row;
        }
        // the amount leaves it no room: it goes under the name
        row.uncounted = uncounted_mark(account);
        if api.budget == 0.0 {
            row.note = Some(amount_text(account));
        } else {
            let (spent, written) = (account.spent.unwrap_or(0.0), |amount| format::dollars(labels::locale(), amount, false));
            row.spent = Some(Spent { amount: written(spent), budget: written(api.budget), value: js::round(spent / api.budget * 100.0).min(100.0) });
        }
        return row;
    }
    if let Some(why) = read::signed_out(account) {
        (row.note, row.hint) = (Some(why.to_owned()), Some(words.sign_in_hint));
        return row;
    }
    if let Some(quota) = &account.quota {
        let live = live_quota(quota, now);
        let (five, longer) = read::windows_of(&live);
        let others = live.windows.iter().filter(|window| window.name != "five_hour");
        row.longer = longer.and_then(|longer| others.clone().position(|window| *window == longer)).map(|at| at + usize::from(five.is_some()));
        row.five = five.is_some().then_some(0);
        row.windows = five.iter().chain(others).map(|window| account_window(window, now)).collect();
        row.seen = quota.seen_at.filter(|at| now - at > STALE_MS).map(|at| (words.seen)(&format::ago(&Words, (now - at) as i64)));
    }
    if read::moved(account) {
        (row.note, row.hint) = (Some(words.to_confirm.to_owned()), Some(words.moved_short));
    } else if row.windows.is_empty() {
        row.note = Some(words.no_usage_short.to_owned());
    }
    row
}

pub fn agent_row(app: &Snowkite, cli: &str, checked: bool, now: f64) -> UsageRow {
    let words = &t().common.accounts;
    let ready = read::is_ready(app, cli);
    let details = app.state.store.home(None).worker_details.get(cli);
    let limits = if ready { live_limits(details.map_or(&[], |details| &details.limits), now) } else { vec![] };
    let windows: Vec<Window> = limits.iter().map(|limit| agent_window(limit, now)).collect();
    let five = limits.iter().position(|limit| limit.window_minutes == FIVE_HOURS);
    let plan = details.and_then(|details| details.plan.as_deref()).map(capitalized);
    let note = match (ready, windows.is_empty()) {
        (false, _) => Some(words.signed_out.to_owned()),
        (true, true) => Some(if tells_usage(cli) { words.no_usage_short } else { words.silent_usage }.to_owned()),
        _ => None,
    };
    UsageRow {
        key: format!("{ROW}agent-{cli}"),
        name: agent_name(cli, read::preferences(app)),
        badge: cli_badge(cli, false, 24.0, &app.look.theme.colors),
        choice: Choice::Agent(cli.to_owned()),
        checked,
        disabled: !ready,
        uncounted: None,
        said: String::new(),
        meta: if ready { (words.agents.ready)(plan.as_deref()) } else { words.agents.kind.to_owned() },
        longer: fullest(&windows, five),
        five,
        windows,
        note,
        hint: (!ready).then_some(words.sign_in_hint),
        seen: None,
        spent: None,
    }
}

/// The one in use first, those signed out last.
pub fn rows(app: &Snowkite) -> Vec<UsageRow> {
    let now = read::now();
    let (chosen, agent) = (read::default_account(app), super::agent_in_use(app));
    let accounts = read::default_first(app).into_iter().map(|account| account_row(account, agent.is_none() && account.id == chosen, now, &app.look.theme));
    let mut rows: Vec<UsageRow> = accounts.collect();
    rows.extend(read::agents(app).iter().map(|cli| agent_row(app, cli, agent.as_ref() == Some(cli), now)));
    rows.sort_by_key(|row| match row {
        UsageRow { checked: true, .. } => 0,
        UsageRow { disabled: true, .. } => 2,
        _ => 1,
    });
    for row in &mut rows {
        row.said = said(row);
    }
    rows
}

fn said(row: &UsageRow) -> String {
    let words = &t().common.accounts;
    let amount = row.spent.as_ref().map(|spent| (words.spent)(&spent.amount, Some(&spent.budget))).or(row.note.clone());
    let five = (words.usage)(row.five.map(|at| row.windows[at].value), None);
    let longer = row.longer.map(|at| format!("{} {}", row.windows[at].label, (t().common.percent)(row.windows[at].value)));
    joined([Some(row.name.clone()), amount, row.uncounted.map(str::to_owned), Some(five), longer].into_iter().flatten())
}

/// Amber from 70, red from 90; none under.
fn level(value: f64, theme: &Theme) -> Option<Color> {
    match usage_level(value / 100.0) {
        "high" => Some(theme.colors.error),
        "rising" => Some(theme.colors.permission),
        _ => None,
    }
}

fn cell(words: El, value: f64, theme: &Theme) -> El {
    let c = &theme.colors;
    let part = el().h_full().w_frac(value as f32 / 100.0).radius(2.0).fill(level(value, theme).unwrap_or(c.working));
    col().gap(3.0).child(row().w_full().justify_end().items_baseline().child(words)).child(el().w_full().h(3.0).radius(2.0).clip_rounded(2.0).fill(c.tint_3).child(part))
}

/// The two columns at the end of a line: a window each, or an amount or a few words over both.
pub fn amounts(used: &UsageRow, theme: &Theme) -> El {
    let c = &theme.colors;
    let figure = |words: String, value: f64| {
        let hot = level(value, theme);
        let font = TextStyle::new(sizes::TEXT_XS, if hot.is_some() { sizes::SEMIBOLD } else { sizes::MEDIUM }).lh(15.0);
        digits(text(words).font(font)).color(hot.unwrap_or(c.text)).truncate()
    };
    let small = |words: String| text(words).font(sizes::CAPTION.lh(15.0)).color(c.text_muted);
    let body = if let Some(note) = &used.note {
        row().min_w(120.0).max_w(168.0).justify_end().child(text(note.clone()).font(sizes::SMALL).color(c.text_muted).truncate())
    } else if let Some(spent) = &used.spent {
        let words = row().gap(4.0).items_baseline().child(figure(spent.amount.clone(), spent.value)).child(small((t().common.accounts.of_budget)(&spent.budget)));
        cell(words, spent.value, theme).min_w(120.0)
    } else {
        let window = |at: Option<usize>| match at.map(|at| &used.windows[at]) {
            Some(window) => {
                let tag = window.tag.as_ref().map(|tag| small(format!("{tag} · ")));
                cell(row().items_baseline().children(tag).child(figure((t().common.percent)(window.value), window.value)), window.value, theme).w(56.0)
            }
            None => el().w(56.0),
        };
        row().gap(8.0).child(window(used.five)).child(window(used.longer))
    };
    body.key(format!("{}-amount", used.key)).a11y_hidden()
}

/// What an account or an agent used, in the list of the settings: a window under each column of `column` points, or both
/// under its name with what each is. None when nothing is known.
pub fn windows(used: &UsageRow, column: Option<f32>, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let gauge = |value: f64, words: String, beside: Option<String>| {
        let part = el().h_full().w_frac(value as f32 / 100.0).radius(3.0).fill(level(value, theme).unwrap_or(c.text_secondary));
        let words = digits(text(words).font(sizes::LABEL)).color(c.text).shrink_by(0.0);
        let beside = beside.map(|beside| digits(text(beside).font(sizes::CAPTION)).color(c.text_faint).truncate().shrink().min_w(0.0));
        let line = row().w_full().gap(8.0).items_baseline().justify_between().child(words).children(beside);
        col().gap(6.0).min_w(0.0).child(line).child(el().w_full().h(3.0).radius(3.0).clip_rounded(3.0).fill(c.tint_3).child(part))
    };
    if let Some(spent) = &used.spent {
        return Some(gauge(spent.value, spent.amount.clone(), Some((t().common.accounts.of_budget)(&spent.budget))).w_full());
    }
    if used.five.is_none() && used.longer.is_none() {
        return None;
    }
    let sized = |one: El| match column {
        Some(width) => one.w(width).shrink_by(0.0),
        None => one.grow(1.0).flex_basis(0.0),
    };
    let window = |at: Option<usize>| {
        let Some(window) = at.map(|at| &used.windows[at]) else { return sized(el()) };
        let beside = window.tag.clone().or_else(|| column.is_none().then(|| window.label.clone()));
        let about = format!("{} · {}", window.label, window.reset);
        sized(gauge(window.value, (t().common.percent)(window.value), beside)).label(about.clone()).help(about)
    };
    Some(row().w_full().gap(if column.is_some() { 16.0 } else { 12.0 }).child(window(used.five)).child(window(used.longer)))
}

/// All of it, beside the menu, at the line it is about.
pub fn card(used: &UsageRow, theme: &Theme) -> El {
    let c = &theme.colors;
    let small = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted);
    let ground = col().key("accounts-usage-card").role("tooltip").min_w(192.0).max_w(384.0).padding(12.0).gap(2.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    let ground =
        theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow)).anchored_fit(used.key.clone(), Side::Right, Align::Start, 16.0).anchored_round().inert();
    let mut card = ground.child(text(used.name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).wrap_anywhere());
    card = card.children([Some(used.meta.as_str()), used.hint].into_iter().flatten().filter(|words| !words.is_empty()).map(|words| small(words).wrap_anywhere()));
    if !used.windows.is_empty() {
        let column = |cells: Vec<El>| col().gap(2.0).children(cells);
        let values = used.windows.iter().map(|window| {
            let words = text((t().common.percent)(window.value)).font(TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM));
            row().w_full().justify_end().child(digits(words).color(level(window.value, theme).unwrap_or(c.text)))
        });
        let table = row().pt(6.0).gap(12.0).child(column(used.windows.iter().map(|window| small(&window.label)).collect())).child(column(values.collect()));
        card = card.child(table.child(column(used.windows.iter().map(|window| small(&window.reset)).collect())));
    }
    card.children(used.seen.as_ref().map(|seen| {
        let clock = icons::sized(icons::clock(), sizes::ICON_XS).color(c.text_muted);
        row().pt(6.0).gap(4.0).items_center().child(clock).child(text(seen.clone()).font(sizes::CAPTION).color(c.text_muted))
    }))
}

/// A badge inside the ring of what is used, out of 1; no ring when nobody knows.
pub fn ringed(badge: El, utilization: Option<f64>, theme: &Theme) -> El {
    let c = &theme.colors;
    let ring = |dash: &str| {
        let drawn = format!(
            "<circle cx=\"15\" cy=\"15\" r=\"13.5\" pathLength=\"100\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" transform=\"rotate(-90 15 15)\"{dash} />"
        );
        icon(OwnedIcon::from_parts("account-ring", 30.0, drawn), 30.0).absolute(0.0, 0.0)
    };
    let rings = utilization.map(|used| {
        let used = read::percent(used);
        [ring("").color(c.tint_3), ring(&format!(" stroke-dasharray=\"{used} 100\"")).color(level(used, theme).unwrap_or(c.working))]
    });
    el().size(30.0, 30.0).center().children(rings.into_iter().flatten()).child(badge).a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_is_said_by_its_day_where_the_user_is() {
        snowkite_core::words::follow(Some("en"));
        // Thursday 24 December 2026, 23:30 in Paris
        let now = 1_798_151_400_000.0;
        let hour = 3_600_000.0;
        let said = |after: f64| {
            let clock = |at: f64| LocalTime::at_offset(at as i64, 3600);
            at_the_clock(now + after * hour, clock(now + after * hour), now, clock(now))
        };
        assert_eq!(said(0.25), "today at 23:45");
        assert_eq!(said(1.0), "tomorrow at 00:30");
        assert_eq!(said(48.0), "Saturday at 23:30");
        assert!(said(24.0 * 8.0).contains("23:30") && !said(24.0 * 8.0).contains("Friday"));
        assert_eq!(reset_label(now / 1000.0, now), reset_label(now, now), "in seconds or in milliseconds");
    }
}
