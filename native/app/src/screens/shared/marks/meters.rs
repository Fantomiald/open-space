//! Account usage bars and the quota rings in the header.

use std::rc::Rc;
use std::time::Duration;

use rune::{Cursor, Cx, El, Key, OwnedIcon, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::headless::{FloatingPlacement, HoverCard, Placement, hover_card_key};
use snowkite_core::help::format::{has_reset, usage_level};
use snowkite_core::protocol::{Preferences, Quota, QuotaWindow, WorkerLimit};
use snowkite_core::rules::js;
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::windows::{agent_title, agents_in_use, agents_with_limits, limit_window_name, live_limits, quota_window_name, shortest_limit};
use snowkite_core::state::store::Store;
use snowkite_core::words::t;

use crate::kit::frames::line;
use crate::kit::shown::meter;
use crate::theme::{Theme, sizes};

fn restarted(at: Option<f64>, now: f64) -> bool {
    has_reset(at.map(|at| at as i64), now as i64)
}

/// A quota whose windows have restarted reads empty until fresh numbers arrive. Resets may be Unix seconds or milliseconds.
pub fn live_quota(quota: &Quota, now: f64) -> Quota {
    let mut live = quota.clone();
    if live.five_hour.is_some() && restarted(live.resets_at, now) {
        live.five_hour = Some(0.0);
    }
    for window in &mut live.windows {
        if restarted(window.resets_at, now) {
            window.utilization = 0.0;
        }
    }
    live
}

fn windows_of(reported: Option<&Quota>, now: f64) -> Vec<QuotaWindow> {
    let Some(reported) = reported else { return vec![] };
    let live = live_quota(reported, now);
    if !live.windows.is_empty() || live.five_hour.is_none() {
        live.windows
    } else {
        vec![QuotaWindow { name: "five_hour".into(), utilization: live.five_hour.unwrap_or(0.0), resets_at: live.resets_at }]
    }
}

fn percent(utilization: f64) -> u8 {
    if utilization.is_finite() { js::round(utilization.clamp(0.0, 1.0) * 100.0) as u8 } else { 0 }
}

/// One usage bar of an account's row: its label, its percent (none: a dash), or the text shown in its place. `second`: in
/// the colour of the bars after the first one of a row.
pub fn account_meter(key: &str, label: &str, value: Option<f64>, shown: Option<&str>, theme: &Theme) -> El {
    let shown = shown.map(str::to_owned).unwrap_or_else(|| value.map_or_else(|| "-".into(), |value| format!("{value} %")));
    let said = format!("{label} {shown}");
    let c = &theme.colors;
    let used = value.filter(|value| value.is_finite()).map_or(0.0, |value| value.clamp(0.0, 100.0));
    let color = if value.is_some_and(|value| value >= 90.0) {
        c.error
    } else if value.is_some_and(|value| value >= 70.0) {
        c.permission
    } else {
        c.accent
    };
    let part = el().key(format!("{key}-part")).h_full().w_frac(used as f32 / 100.0).radius(999.0).fill(color);
    let bar = el().key(format!("{key}-bar")).w_full().h(4.0).radius(999.0).clip_rounded(999.0).fill(c.border).child(part).a11y_hidden();
    let words = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(label.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0).help(label))
        .child(crate::kit::digits(text(shown).font(sizes::SMALL).color(c.text_muted)));
    let mut root = col().key(key.to_owned()).w_full().min_w(0.0).gap(4.0).role("meter").label(said).child(words).child(bar);
    if let Some(value) = value {
        root = root.range_value(value.clamp(0.0, 100.0), 0.0, 100.0);
    }
    root
}

fn ring_icon(progress: Option<u8>) -> OwnedIcon {
    let dash = progress.map_or_else(String::new, |percent| format!(" stroke-dasharray=\"{percent} 100\""));
    OwnedIcon::from_parts(
        "quota-ring",
        36.0,
        format!(
            "<circle cx=\"18\" cy=\"18\" r=\"15.5\" pathLength=\"100\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"3.5\" stroke-linecap=\"round\" transform=\"rotate(-90 18 18)\"{dash} />"
        ),
    )
}

fn ring(key: &str, name: &str, utilization: f64, title: Option<&str>, size: f32, digits: f32, theme: &Theme) -> El {
    let label = title.map(str::to_owned).unwrap_or_else(|| quota_window_name(name));
    let percent = percent(utilization);
    let said = format!("{label} {}", (t().common.percent)(f64::from(percent)));
    let c = &theme.colors;
    let color = match usage_level(utilization) {
        "high" => c.error,
        "rising" => c.permission,
        _ => c.working,
    };
    let track = icon(ring_icon(None), size).color(c.tint_3).absolute(0.0, 0.0).a11y_hidden();
    let progress = icon(ring_icon(Some(percent)), size).color(color).absolute(0.0, 0.0).a11y_hidden();
    let value = crate::kit::digits(text(percent.to_string()).font(TextStyle::new(digits, sizes::SEMIBOLD)).color(c.text));
    el().key(key.to_owned()).size(size, size).center().role("img").label(said).help(label).child(track).child(progress).child(value)
}

/// One usage window as a 28 point ring, its percentage in the middle and its name for assistive technology and hover.
pub fn quota_ring(key: &str, name: &str, utilization: f64, title: Option<&str>, theme: &Theme) -> El {
    ring(key, name, utilization, title, 28.0, sizes::TEXT_2XS, theme)
}

fn usage_row(key: &str, name: &str, utilization: f64, resets_at: Option<f64>, now: f64, reset: &dyn Fn(f64, f64) -> String, theme: &Theme) -> El {
    let words = &t().common.quota;
    let percent = percent(utilization);
    let c = &theme.colors;
    let reset = resets_at.filter(|at| *at != 0.0).map_or_else(|| words.reset_unknown.to_owned(), |at| (words.resets_at)(&reset(at, now)));
    col()
        .key(key.to_owned())
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_baseline()
                .child(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).grow(1.0).min_w(0.0))
                .child(crate::kit::digits(text((t().common.percent)(f64::from(percent))).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(21.0)).color(c.text))),
        )
        .child(meter(&format!("{key}-meter"), name, utilization as f32, theme).h(8.0).radius(4.0).clip_rounded(4.0))
        .child(text(reset).font(sizes::SMALL.lh(18.0)).color(c.text_muted).wrap())
}

fn heading(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0)).color(theme.colors.text_muted).role("heading")
}

/// How long the pointer may take from the rings to what they open.
const CROSSING: Duration = Duration::from_millis(150);

/// The usage in the rail: Claude's five hours and fullest longer window, then the shortest window of each agent in use.
/// `reset` formats a reset time and the present in the user's zone. Pointed at or reached with the keyboard, the rings
/// show every window: `toggle` says when that opens and closes.
#[allow(clippy::too_many_arguments)]
pub fn quota_meter<S: 'static>(
    key: &str,
    reported: Option<&Quota>,
    store: &Store,
    now: f64,
    open: bool,
    theme: &Theme,
    cx: &Cx<S>,
    layer: &mut Vec<El>,
    reset: impl Fn(f64, f64) -> String + 'static,
    toggle: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> Option<El> {
    let windows = windows_of(reported, now);
    let home = store.home(None);
    let fallback = Preferences::default();
    let preferences = store.preferences().unwrap_or(&fallback);
    let details = &home.worker_details;
    let agents = agents_with_limits(details);
    let limits_of = |cli: &str| live_limits(&details.get(cli).map_or_else(Vec::new, |details| details.limits.clone()), now);
    let used = agents_in_use(details, store.sessions().iter().map(|session| session.provider.as_deref()), preferences.default_provider.as_deref());
    let shortest: Vec<_> = used.into_iter().filter_map(|cli| shortest_limit(&limits_of(&cli)).cloned().map(|limit| (cli, limit))).collect();
    if windows.is_empty() && (if reported.is_none() { shortest.is_empty() } else { agents.is_empty() }) {
        return None;
    }
    let five = windows.iter().find(|window| window.name == "five_hour");
    let longer = windows
        .iter()
        .filter(|window| window.name != "five_hour")
        // the first of two as full, as in the page
        .rev()
        .max_by(|a, b| a.utilization.total_cmp(&b.utilization))
        .filter(|window| five.is_none() || window.utilization >= 0.8);
    let size = if cx.window_height() <= 544.0 { 26.0 } else { 32.0 };
    let mut rings: Vec<El> = [("five", five), ("longer", longer)]
        .into_iter()
        .filter_map(|(part, window)| window.map(|window| ring(&format!("{key}-{part}"), &window.name, window.utilization, None, size, 10.0, theme)))
        .collect();
    // a narrow window keeps Claude's rings, else the first agent's
    let room = match (cx.window_width() > 1088.0, rings.is_empty()) {
        (true, _) => usize::MAX,
        (false, true) => 1,
        (false, false) => 0,
    };
    rings.extend(shortest.iter().take(room).map(|(cli, limit)| {
        let name = limit_window_name(limit.window_minutes);
        let title = format!("{}, {name}", agent_name(cli, preferences));
        ring(&format!("{key}-agent-{cli}"), &name, limit.percent / 100.0, Some(&title), size, 10.0, theme)
    }));

    let c = &theme.colors;
    let (rings_key, card_key) = (format!("{key}-button"), hover_card_key(key));
    let toggle = Rc::new(toggle);
    // left by the pointer, it stays open for the keyboard, and for the pointer that went on what is open
    let left = |own: String, other: String| {
        let (toggle, rings_key) = (toggle.clone(), rings_key.clone());
        move |state: &mut S, inside: bool, tx: &mut Tx| {
            if inside || !(tx.is_hovered(&own) || tx.is_hovered(&other) || tx.focus_within(&rings_key)) {
                toggle(state, inside, tx);
            }
        }
    };
    let (focused, escaped) = (toggle.clone(), toggle.clone());
    let button = col()
        .key(rings_key.clone())
        .w(36.0)
        .min_h(if size < 32.0 { 30.0 } else { 36.0 })
        .py(2.0)
        .gap(2.0)
        .items_center()
        .justify_center()
        .radius(sizes::RADIUS_MD)
        .cursor(Cursor::Default)
        .hover_fill(c.panel_selected)
        .focus_ring(2.0, 2.0, c.focus)
        .role("button")
        .focusable(true)
        .on_hover_change(left(rings_key.clone(), card_key.clone()))
        .hover_delays(Duration::ZERO, CROSSING)
        .on_focus_change(move |state: &mut S, on, tx| {
            if on || !tx.is_hovered(&card_key) {
                focused(state, on, tx);
            }
        })
        // it goes no further: it would close or interrupt the open session
        .on_key(move |state: &mut S, key, tx| {
            let closes = open && key.key == Key::Escape;
            if closes {
                escaped(state, false, tx);
                tx.blur();
            }
            closes
        })
        .children(rings);
    let mut card = HoverCard::new(key).role("tooltip").label(t().common.quota.heading).described_by(true).trigger(button).open(open);
    card = card.floating(FloatingPlacement::new(Placement::RightEnd).gap(8.0).margin(8.0).flip_align(true).round(true));
    if open {
        let agents = agents.iter().map(|cli| (agent_title(cli, details.get(cli), preferences), limits_of(cli))).collect::<Vec<_>>();
        let panel = usage_details(key, &windows, &agents, now, &reset, theme);
        card = card.on_hover_tx(left(hover_card_key(key), rings_key.clone())).content(panel);
    }
    Some(card.build(layer))
}

/// Every window of the plan, then of each agent, and when each frees up.
fn usage_details(key: &str, windows: &[QuotaWindow], agents: &[(String, Vec<WorkerLimit>)], now: f64, reset: &dyn Fn(f64, f64) -> String, theme: &Theme) -> El {
    let words = &t().common.quota;
    let c = &theme.colors;
    let mut panel = col().key(format!("{key}-details")).w_full().gap(12.0).pt(12.0).px(16.0).pb(16.0);
    if !windows.is_empty() {
        let rows = windows
            .iter()
            .enumerate()
            .map(|(at, window)| usage_row(&format!("{key}-window-{at}"), &quota_window_name(&window.name), window.utilization, window.resets_at, now, reset, theme));
        panel = panel.child(heading(words.heading, theme)).children(rows);
        panel = panel.child(line(theme)).child(text(words.note).font(sizes::SMALL.lh(18.0)).color(c.text_muted).wrap());
    }
    for (at, (title, limits)) in agents.iter().enumerate() {
        if at > 0 || !windows.is_empty() {
            panel = panel.child(line(theme));
        }
        let rows = limits.iter().enumerate().map(|(index, limit)| {
            let resets_at = (limit.resets_at != 0.0).then_some(limit.resets_at);
            usage_row(&format!("{key}-agent-{at}-{index}"), &limit_window_name(limit.window_minutes), limit.percent / 100.0, resets_at, now, reset, theme)
        });
        panel = panel.child(col().w_full().gap(8.0).child(heading(title, theme)).child(col().w_full().gap(12.0).children(rows)));
    }
    let ground = col().w(288.0).radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    // what does not fit in the window scrolls
    theme.menu.iter().fold(ground, |ground, shadow| ground.box_shadow(*shadow)).child(col().w_full().min_h(0.0).scroll(ScrollSpec::default()).child(panel))
}
