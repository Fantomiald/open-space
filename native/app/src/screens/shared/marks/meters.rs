//! Account usage bars and the quota rings in the header.

use std::rc::Rc;

use atrium_core::help::format::{has_reset, usage_level};
use atrium_core::protocol::{Preferences, Quota, QuotaWindow, WorkerLimit};
use atrium_core::rules::js;
use atrium_core::state::accounts::agents::agent_name;
use atrium_core::state::accounts::windows::{
    agent_title, agents_in_use, agents_with_limits, limit_window_name, limit_window_short, live_limits, quota_window_name, shortest_limit,
};
use atrium_core::state::store::Store;
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, OwnedIcon, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::headless;

use crate::kit::over::Popover;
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

/// One usage bar of an account's row: its label, its percent (none: a dash), or the text shown in its place.
pub fn account_meter(key: &str, label: &str, value: Option<f64>, shown: Option<&str>, theme: &Theme) -> El {
    let shown = shown.map(str::to_owned).unwrap_or_else(|| value.map_or_else(|| "-".into(), |value| format!("{value} %")));
    let said = format!("{label} {shown}");
    let c = &theme.colors;
    let used = value.filter(|value| value.is_finite()).map_or(0.0, |value| value.clamp(0.0, 100.0));
    let color = if value.is_some_and(|value| value >= 90.0) { c.error } else { c.accent };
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

fn ring(key: &str, name: &str, utilization: f64, title: Option<&str>, size: f32, show_value: bool, theme: &Theme) -> El {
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
    let mut root = el().key(key.to_owned()).size(size, size).center().role("img").label(said).help(label).child(track).child(progress);
    if show_value {
        root = root.child(crate::kit::digits(text(percent.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD)).color(c.text)));
    }
    root
}

/// One usage window as a 28 point ring, its percentage in the middle and its name for assistive technology and hover.
pub fn quota_ring(key: &str, name: &str, utilization: f64, title: Option<&str>, theme: &Theme) -> El {
    ring(key, name, utilization, title, 28.0, true, theme)
}

struct AgentQuota {
    title: String,
    limits: Vec<WorkerLimit>,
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
                .child(text(name.to_owned()).font(sizes::BODY.lh(sizes::TEXT_SM * 1.4)).color(c.text).grow(1.0).min_w(0.0))
                .child(crate::kit::digits(text((t().common.percent)(f64::from(percent))).font(sizes::READING.lh(sizes::TEXT_MD * 1.4)).color(c.text))),
        )
        .child(meter(&format!("{key}-meter"), name, utilization as f32, theme))
        .child(text(reset).font(sizes::CAPTION).color(c.text_muted).wrap())
}

/// The usage in the header: Claude's five hours and fullest longer window, then the shortest window of each agent in use.
/// `reset` formats a reset time and the present in the user's zone. The details open from the trigger and close with Escape.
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
    let used = agents_in_use(details, store.sessions().iter().map(|session| session.provider.as_deref()), preferences.default_provider.as_deref());
    let mut agent_rings = vec![];
    for cli in used {
        let limits = live_limits(&details.get(&cli).map_or_else(Vec::new, |details| details.limits.clone()), now);
        let Some(limit) = shortest_limit(&limits).cloned() else { continue };
        let name = agent_name(&cli, preferences);
        let utilization = limit.percent / 100.0;
        let percent = percent(utilization);
        agent_rings.push((
            format!("{key}-agent-{cli}"),
            limit_window_name(limit.window_minutes),
            utilization,
            format!("{name}, {}", limit_window_name(limit.window_minutes)),
            (t().focus.quota_label)(&format!("{name} {}", limit_window_short(limit.window_minutes)), f64::from(percent)),
        ));
    }
    if windows.is_empty() && (if reported.is_none() { agent_rings.is_empty() } else { agents.is_empty() }) {
        return None;
    }
    let five = windows.iter().find(|window| window.name == "five_hour").cloned();
    let longer = windows
        .iter()
        .filter(|window| window.name != "five_hour")
        .max_by(|a, b| a.utilization.total_cmp(&b.utilization))
        .filter(|window| five.is_none() || window.utilization >= 0.8)
        .cloned();
    let has_claude = five.is_some() || longer.is_some();
    let wide = cx.window_width() > 1088.0;
    let c = &theme.colors;
    let mut visual = row()
        .key(format!("{key}-trigger"))
        .min_h(28.0)
        .px(if wide { 8.0 } else { 4.0 })
        .gap(4.0)
        .items_center()
        .radius(999.0)
        .border(1.0, Color::TRANSPARENT)
        .cursor(Cursor::Default)
        .hover_fill(c.work)
        .hover_border(c.border)
        .focus_ring(2.0, 2.0, c.focus)
        .described_by(format!("{key}-details"));
    let size = if wide { 17.6 } else { 28.0 };
    for (ring_key, window) in [("five", five), ("longer", longer)].into_iter().filter_map(|(key, window)| window.map(|window| (key, window))) {
        let name = window.name.clone();
        let utilization = window.utilization;
        let percent = percent(utilization);
        visual = visual.child(ring(&format!("{key}-{ring_key}"), &name, utilization, None, size, !wide, theme));
        if wide {
            let short = t().focus.quota_short.get(&name).map(str::to_owned).unwrap_or_else(|| quota_window_name(&name));
            visual = visual.child(text((t().focus.quota_label)(&short, f64::from(percent))).font(sizes::BODY).color(c.text_muted));
        }
    }
    for (at, (ring_key, name, utilization, title, label)) in agent_rings.into_iter().enumerate() {
        if !wide && (has_claude || at > 0) {
            continue;
        }
        visual = visual.child(ring(&ring_key, &name, utilization, Some(&title), size, !wide, theme));
        if wide {
            visual = visual.child(text(label).font(sizes::BODY).color(c.text_muted));
        }
    }
    let toggle = Rc::new(toggle);
    let press = toggle.clone();
    let button = headless::Button::new(visual).expanded(open).controls(format!("{key}-details")).on_press(move |state: &mut S, tx: &mut Tx| press(state, !open, tx)).build();
    let close = toggle.clone();
    let reset = Rc::new(reset);
    let content_key = key.to_owned();
    let agent_details: Vec<AgentQuota> = agents
        .iter()
        .map(|cli| AgentQuota {
            title: agent_title(cli, details.get(cli), preferences),
            limits: live_limits(&details.get(cli).map_or_else(Vec::new, |details| details.limits.clone()), now),
        })
        .collect();
    let content = move || {
        let words = &t().common.quota;
        let mut panel = col().key(format!("{content_key}-details")).w(288.0).max_w_full().gap(12.0).px(16.0).py(12.0).role("tooltip").label(words.heading);
        if !windows.is_empty() {
            panel = panel.child(text(words.heading).font(sizes::CAPTION.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).role("heading"));
            for (at, window) in windows.iter().enumerate() {
                panel = panel.child(usage_row(
                    &format!("{content_key}-window-{at}"),
                    &quota_window_name(&window.name),
                    window.utilization,
                    window.resets_at,
                    now,
                    reset.as_ref(),
                    theme,
                ));
            }
            panel = panel.child(text(words.note).font(sizes::CAPTION).color(c.text_muted).wrap());
        }
        for (at, agent) in agent_details.iter().enumerate() {
            let mut section = col().w_full().gap(8.0);
            if at > 0 {
                section = section.pt(12.0).child(crate::kit::frames::line(theme));
            }
            section = section.child(text(agent.title.clone()).font(sizes::CAPTION.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).role("heading"));
            for (index, limit) in agent.limits.iter().enumerate() {
                section = section.child(usage_row(
                    &format!("{content_key}-agent-{at}-{index}"),
                    &limit_window_name(limit.window_minutes),
                    limit.percent / 100.0,
                    (limit.resets_at != 0.0).then_some(limit.resets_at),
                    now,
                    reset.as_ref(),
                    theme,
                ));
            }
            panel = panel.child(section);
        }
        panel
    };
    Some(Popover::new(key, t().common.quota.heading, button, open).on_close(move |state: &mut S, tx: &mut Tx| close(state, false, tx)).content(content).build(theme, layer))
}
