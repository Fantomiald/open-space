//! The prompt cache's dot and expandable band.

use rune::{Cursor, El, OwnedIcon, TextDecoration, Tx, col, el, icon, row, text};
use rune_kit::headless;
use snowkite_core::help::format;
use snowkite_core::protocol::{Preferences, Session};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::list::labels;
use snowkite_core::state::thread::cache::{CachePhase, CachePrefs, cache_cost_text, cache_view};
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

fn arc(share: f64) -> El {
    let circle = format!(
        "<circle cx=\"8\" cy=\"8\" r=\"6\" pathLength=\"100\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" transform=\"rotate(-90 8 8)\" stroke-dasharray=\"{} 100\" />",
        share * 100.0
    );
    icon(OwnedIcon::from_parts("cache-ring", 16.0, circle), sizes::ICON_SM).absolute(0.0, 0.0).a11y_hidden()
}

/// The band above the message field: how long the prompt cache lasts and what the next message costs, and on click why.
pub fn cache_band<S: 'static>(
    key: &str,
    session: &Session,
    now: f64,
    preferences: Option<&Preferences>,
    open: bool,
    theme: &Theme,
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
    let c = &theme.colors;
    let [warm, cold] = [view.warm, view.cold].map(|usd| cache_cost_text(usd, view.warm, &prefs.cost_style));
    let expired = view.phase == CachePhase::Expired;
    let warns = if expired { view.costly } else { view.phase != CachePhase::Live };
    let left = if expired { words.expired.to_owned() } else { (words.left)(&format::duration(&labels::Words, view.remaining_ms as i64)) };
    let muted = |said: String| crate::kit::digits(text(said).font(sizes::SMALL).color(c.text_muted).nowrap());
    let price = |said: &str| crate::kit::digits(text(said.to_owned()).font(sizes::LABEL).color(c.text).nowrap());
    let (cost, said) = if warns && !expired {
        (row().child(price(&warm)).child(muted(format!(", {}\u{a0}", words.later))).child(price(&cold)), format!("{warm}, {} {cold}", words.later))
    } else {
        let next = if expired { &cold } else { &warm };
        (row().child(muted(format!("{}\u{a0}", words.next))).child(price(next)), format!("{} {next}", words.next))
    };
    let ring = el().size(sizes::ICON_SM, sizes::ICON_SM).child(arc(1.0).color(c.text.alpha(0.14)));
    let ring = if expired { ring } else { ring.child(arc(view.left).color(if warns { c.permission } else { c.reply })) };
    let ink = if warns { c.permission } else { c.text_muted };
    let mut visual = row()
        .key(format!("{key}-line"))
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(6.0)
        .gap(8.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .cursor(Cursor::Pointer)
        .hover_fill(c.tint_2)
        .focus_ring(2.0, 2.0, c.focus)
        .child(ring)
        .child(crate::kit::digits(text(left.clone()).font(sizes::SMALL).color(ink).truncate().shrink().min_w(0.0)));
    if view.assumed {
        let dotted = TextDecoration::underline(0..words.assumed.len()).dotted();
        visual = visual.child(text(words.assumed).text_decoration(dotted).font(sizes::SMALL).color(c.text_muted).help(words.assumed_title));
    }
    let chevron = if open { icons::chevron_up() } else { icons::chevron_down() };
    let visual = visual.child(el().grow(1.0)).child(cost).child(icons::sized(chevron, sizes::ICON_SM).color(c.text_muted));
    let button = headless::Button::new(visual.help(words.details))
        .label(format!("{left}, {said}"))
        .description(words.details)
        .expanded(open)
        .controls(format!("{key}-details"))
        .on_press(move |state: &mut S, tx: &mut Tx| toggle(state, !open, tx))
        .build();
    let band = col().key(key.to_owned()).w_full().gap(2.0).pt(8.0).px(8.0).child(button);
    if !open {
        return Some(band);
    }
    let facts = &words.facts;
    let lines = [(facts.hit, percent(view.hit)), (facts.size, (words.tokens)(&tokens(view.context))), (facts.before, warm), (facts.after, cold)];
    let lines = lines.map(|(name, value)| row().w_full().py(3.0).gap(12.0).justify_between().child(muted(name.to_owned())).child(price(&value)));
    let details = col().key(format!("{key}-details")).w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.shade_2);
    Some(band.child(details.role("region").label(words.details).children(lines)))
}
