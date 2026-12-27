//! The prompt cache's dot and expandable band.

use rune::{Color, Cursor, El, TextDecoration, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format;
use snowkite_core::protocol::{CacheCostStyle, Preferences, Session, SessionCache};
use snowkite_core::rules::cache::hit_rate;
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::list::labels;
use snowkite_core::state::thread::cache::{CachePhase, CachePrefs, CacheView, cache_cost_text, cache_view};
use snowkite_core::words::t;

use crate::icons;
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
    el().key(key.to_owned()).w(48.0).h(6.0).radius(3.0).clip_rounded(3.0).fill(theme.colors.shade_2).child(part).a11y_hidden()
}

/// The columns of the last requests: what each asks for at least, and its share of the room left.
const COLUMNS: [f32; 6] = [68.0, 60.0, 60.0, 76.0, 56.0, 132.0];

/// A line of the table: the time on the left, the numbers on the right. `ink` is the colour of each cell.
fn line(key: &str, cell: &str, role: &'static str, cells: [String; 6], ink: impl Fn(usize) -> Color) -> El {
    let cells = cells.into_iter().enumerate().map(|(at, words)| {
        let font = if role == "cell" { sizes::SMALL } else { sizes::LABEL };
        let words = crate::kit::digits(text(words).key(format!("{cell}-{at}")).font(font).color(ink(at)).nowrap());
        let cell = row().grow(COLUMNS[at]).flex_basis(COLUMNS[at]).min_w(COLUMNS[at]).pr(8.0).role(role).child(words);
        if at == 0 { cell } else { cell.justify_end() }
    });
    row().key(key.to_owned()).w_full().h(22.0).items_center().role("row").children(cells)
}

fn details(key: &str, cache: &SessionCache, view: &CacheView<'_>, prefs: &CachePrefs, clock: &dyn Fn(f64) -> String, theme: &Theme) -> El {
    let words = &t().session.cache;
    let c = &theme.colors;
    let cost = |usd: f64| cache_cost_text(usd, view.warm, &prefs.cost_style);
    let columns = &words.columns;
    let titles = [columns.at, columns.read, columns.write, columns.uncached, columns.hit, columns.rebuild].map(str::to_owned);
    let requests = cache.requests.iter().rev().enumerate().map(|(at, request)| {
        let rebuild = request.rebuild.as_ref().map(|cause| {
            let cause = words.causes.get(cause.as_str()).unwrap_or_default();
            format!("{cause} +{}", cost(request.rebuild_usd.unwrap_or(0.0)))
        });
        let cells = [
            clock(request.at),
            tokens(request.read),
            tokens(request.write),
            tokens(request.uncached),
            percent(hit_rate(request.read, request.write, request.uncached)),
            rebuild.unwrap_or_default(),
        ];
        line(&format!("{key}-row-{at}"), &format!("{key}-cell-{at}"), "cell", cells, |at| if at == 5 { c.permission } else { c.text })
    });
    let table = col()
        .key(format!("{key}-table"))
        .grow(1.0)
        .min_w(COLUMNS.iter().sum())
        .role("table")
        .label(words.recent)
        .child(line(&format!("{key}-titles"), &format!("{key}-title"), "columnheader", titles, |_| c.text_muted))
        .children(requests);
    let totals = &cache.totals;
    let summary =
        [(words.requests)(totals.requests as f64), (words.read)(&percent(view.total_hit)), (words.rebuilds)(totals.rebuilds as f64, &cost(totals.rebuild_usd))].join(" · ");
    col()
        .key(format!("{key}-details"))
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(8.0)
        .radius(sizes::RADIUS_MD)
        .fill(c.shade_2)
        .role("region")
        .label(words.recent)
        .child(text(words.recent).font(sizes::LABEL).color(c.text_muted).role("heading"))
        .child(row().w_full().scroll_x().child(table))
        .child(text((words.session)(&summary)).font(sizes::SMALL).color(c.text_muted).wrap())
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
        .py(if warn { 4.0 } else { 2.0 })
        .gap(8.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .cursor(Cursor::Pointer)
        .focus_ring(2.0, 2.0, c.focus)
        .child(icons::sized(icon, sizes::ICON_SM).color(ink))
        .child(gauge(&format!("{key}-meter"), &view, theme))
        .child(crate::kit::digits(text(line)).key(format!("{key}-text")).font(sizes::SMALL).color(if warn { c.text } else { c.text_muted }).wrap().grow(1.0).min_w(0.0));
    if warn {
        visual = visual.fill(c.permission_soft);
    } else {
        visual = visual.hover_fill(c.field);
    }
    if view.assumed {
        visual =
            visual.child(text(words.assumed).text_decoration(TextDecoration::underline(0..words.assumed.len()).dotted()).font(sizes::SMALL).color(ink).help(words.assumed_title));
    }
    visual = visual.child(icons::sized(chevron, sizes::ICON_SM).color(ink));
    let button = headless::Button::new(visual.help(words.details))
        .description(words.details)
        .expanded(open)
        .controls(format!("{key}-details"))
        .on_press(move |state: &mut S, tx: &mut Tx| toggle(state, !open, tx))
        .build();
    let mut band = col().key(key.to_owned()).w_full().gap(4.0).child(button);
    if open {
        band = band.child(details(key, cache, &view, &prefs, &clock, theme));
    }
    Some(band)
}
