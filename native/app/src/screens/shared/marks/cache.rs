//! The prompt cache's dot and expandable band.

use atrium_core::help::format;
use atrium_core::protocol::{CacheCostStyle, Preferences, Session, SessionCache};
use atrium_core::rules::cache::hit_rate;
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, provider_can};
use atrium_core::state::list::labels;
use atrium_core::state::thread::cache::{CachePhase, CachePrefs, CacheView, cache_cost_text, cache_view};
use atrium_core::words::t;
use rune::{Color, Cursor, El, Tx, col, el, row, text};
use rune_kit::headless;

use crate::icons;
use crate::kit::frames::{Column, table};
use crate::theme::{Theme, sizes};

fn percent(share: f64) -> String {
    (t().common.percent)(js::round(share * 100.0))
}

fn tokens(count: u64) -> String {
    format::tokens(labels::locale(), count)
}

/// The list's cache dot: green while the cache lasts, amber once writing it again is costly, nothing otherwise.
pub fn cache_dot(key: &str, session: &Session, now: f64, preferences: Option<&Preferences>, theme: &Theme) -> Option<El> {
    if preferences.and_then(|preferences| preferences.cache_timer) != Some(true) || !provider_can(session.provider.as_deref(), Capability::CacheTimer) {
        return None;
    }
    let prefs = CachePrefs::of(preferences);
    let view = cache_view(session.cache.as_ref(), now, &prefs)?;
    if view.phase == CachePhase::Expired && !view.costly {
        return None;
    }
    let words = &t().session.cache;
    let expired = view.phase == CachePhase::Expired;
    let label = if expired {
        (words.dot_expired)(&cache_cost_text(view.cold, view.warm, &prefs.cost_style))
    } else {
        (words.dot_live)(&format::duration(&labels::Words, view.remaining_ms as i64))
    };
    let color = if expired { theme.colors.permission } else { theme.colors.reply };
    Some(el().key(key.to_owned()).size(6.4, 6.4).radius(3.2).fill(color).role("img").label(label.clone()).help(label))
}

fn gauge(key: &str, view: &CacheView, theme: &Theme) -> El {
    let color = match view.phase {
        CachePhase::Live => theme.colors.reply,
        CachePhase::Soon => theme.colors.permission,
        CachePhase::Late => theme.colors.error,
        CachePhase::Expired => theme.colors.working,
    };
    let part = el().key(format!("{key}-part")).h_full().w_frac(view.left as f32).radius(3.0).fill(color);
    el().key(key.to_owned()).w(48.0).h(6.0).radius(3.0).clip_rounded(3.0).fill(theme.colors.canvas).child(part).a11y_hidden()
}

fn cell(words: String, color: Color) -> El {
    crate::kit::digits(text(words).font(sizes::CAPTION).color(color))
}

fn details<'a>(key: &str, cache: &'a SessionCache, view: &CacheView<'a>, prefs: &CachePrefs, clock: &dyn Fn(f64) -> String, theme: &Theme) -> El {
    let words = &t().session.cache;
    let cost = |usd: f64| cache_cost_text(usd, view.warm, &prefs.cost_style);
    let columns = vec![
        Column::of(words.columns.at, 64.0),
        Column::of(words.columns.read, 64.0),
        Column::of(words.columns.write, 64.0),
        Column::of(words.columns.uncached, 72.0),
        Column::of(words.columns.hit, 48.0),
        Column::of(words.columns.rebuild, 128.0),
    ];
    let rows = cache
        .requests
        .iter()
        .rev()
        .map(|request| {
            let rebuild = request.rebuild.as_ref().map(|cause| {
                let cause = words.causes.get(cause.as_str()).unwrap_or_default();
                format!("{cause} +{}", cost(request.rebuild_usd.unwrap_or(0.0)))
            });
            vec![
                cell(clock(request.at), theme.colors.text_muted),
                cell(tokens(request.read), theme.colors.text),
                cell(tokens(request.write), theme.colors.text),
                cell(tokens(request.uncached), theme.colors.text),
                cell(percent(hit_rate(request.read, request.write, request.uncached)), theme.colors.text),
                cell(rebuild.unwrap_or_default(), if request.rebuild.is_some() { theme.colors.permission } else { theme.colors.text }),
            ]
        })
        .collect();
    let table = table(&format!("{key}-table"), words.recent, &columns, rows, theme);
    let totals = &cache.totals;
    let summary =
        [(words.requests)(totals.requests as f64), (words.read)(&percent(view.total_hit)), (words.rebuilds)(totals.rebuilds as f64, &cost(totals.rebuild_usd))].join(" · ");
    col()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .padding(8.0)
        .radius(sizes::RADIUS_MD)
        .fill(theme.colors.canvas)
        .role("region")
        .label(words.recent)
        .child(text(words.recent).font(sizes::CAPTION).color(theme.colors.text_muted).role("heading"))
        .child(row().w_full().scroll_x().child(table))
        .child(text((words.session)(&summary)).font(sizes::CAPTION).color(theme.colors.text_muted).wrap())
}

/// The band above the message field: the time and cost of the prompt cache, and on click its last requests and totals.
/// `clock` formats a request's epoch milliseconds in the user's zone and time format.
#[allow(clippy::too_many_arguments)]
pub fn cache_band<S: 'static>(
    key: &str,
    session: &Session,
    now: f64,
    preferences: Option<&Preferences>,
    open: bool,
    theme: &Theme,
    clock: impl Fn(f64) -> String,
    toggle: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> Option<El> {
    if preferences.and_then(|preferences| preferences.cache_timer) != Some(true) {
        return None;
    }
    let cache = session.cache.as_ref()?;
    if cache.requests.is_empty() {
        return None;
    }
    let prefs = CachePrefs::of(preferences);
    let view = cache_view(Some(cache), now, &prefs)?;
    let words = &t().session.cache;
    let cost = |usd: f64| cache_cost_text(usd, view.warm, &prefs.cost_style);
    let expired = view.phase == CachePhase::Expired;
    let warn = expired && view.costly;
    let next = if prefs.cost_style == CacheCostStyle::Times {
        (words.cold_times)(&cost(view.cold))
    } else if expired {
        (words.next)(&cost(view.cold))
    } else {
        format!("{} {}", (words.next)(&cost(view.warm)), (words.cold)(&cost(view.cold)))
    };
    let line = if warn {
        (words.rewrite)(&tokens(view.context), &cost(view.cold))
    } else {
        let mut parts = vec![if expired { words.expired.to_owned() } else { (words.left)(&format::countdown(view.remaining_ms as i64)) }];
        if !expired {
            parts.push((words.read)(&percent(view.hit)));
        }
        parts.push((words.context)(&tokens(view.context)));
        parts.push(next);
        parts.join(" · ")
    };
    let c = &theme.colors;
    let ink = if warn { c.permission } else { c.text_muted };
    let icon = if warn { icons::alert() } else { icons::cache() };
    let chevron = if open { icons::chevron_up() } else { icons::chevron_down() };
    let mut visual = row()
        .key(format!("{key}-line"))
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(2.0)
        .gap(8.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, c.focus)
        .child(icons::sized(icon, sizes::ICON_SM).color(ink))
        .child(gauge(&format!("{key}-meter"), &view, theme))
        .child(text(line).key(format!("{key}-text")).font(sizes::CAPTION).color(if warn { c.text } else { c.text_muted }).wrap().grow(1.0).min_w(0.0));
    if warn {
        visual = visual.fill(c.permission_soft);
    } else {
        visual = visual.hover_fill(c.field);
    }
    if view.assumed {
        visual = visual.child(text(words.assumed).font(sizes::CAPTION).color(c.text_muted).help(words.assumed_title));
    }
    visual = visual.child(icons::sized(chevron, sizes::ICON_XS).color(c.text_muted));
    let button = headless::Button::new(visual.help(words.details))
        .description(words.details)
        .expanded(open)
        .controls(format!("{key}-details"))
        .on_press(move |state: &mut S, tx: &mut Tx| toggle(state, !open, tx))
        .build();
    let mut band = col().key(key.to_owned()).w_full().gap(4.0).child(button);
    if open {
        band = band.child(details(&format!("{key}-details"), cache, &view, &prefs, &clock, theme));
    }
    Some(band)
}
