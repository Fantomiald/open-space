//! /context: what fills the context of a session, to scale; and its meter in the message box, which opens on the same.

use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Color, Cursor, Cx, El, HasPopup, OwnedIcon, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, Locale, dollars, home_relative};
use snowkite_core::protocol::{ClientMessage, ContextCategory, ContextFill, ContextKind, ContextUsage, InspectView, Inspection};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::state::accounts::windows::{limit_window_name, live_limits};
use snowkite_core::state::list::labels::{ContextLevel, context_level, locale};
use snowkite_core::words::t;

use super::{MINUTE, Meter, clock, heading, leave, note, refresh, session, silent, too_long};
use crate::Snowkite;
use crate::kit::{Button, Popover, Tone, digits};
use crate::screens::accounts::claude::reset_label;
use crate::theme::{Theme, sizes};

pub(super) fn usage(answer: &Inspection) -> Option<&ContextUsage> {
    match answer {
        Inspection::Context { usage } => Some(usage),
        _ => None,
    }
}

fn tokens(count: u64) -> String {
    format::tokens(locale(), count)
}

fn share(part: u64, whole: u64) -> f64 {
    if whole > 0 { part as f64 / whole as f64 } else { 0.0 }
}

/// A share in whole percents, with a decimal under one.
pub(super) fn percent_of(locale: Locale, part: u64, whole: u64) -> String {
    let share = share(part, whole);
    let steps = if share < 0.01 { 1000.0 } else { 100.0 };
    format::percent(locale, js::round(share * steps) / steps)
}

/// The colour of a category, by its place among those that count.
fn chart(at: usize, theme: &Theme) -> Color {
    let c = &theme.colors;
    [c.idle, c.working, c.peer, c.permission, c.reply, c.chart_6, c.error, c.compact][at % 8]
}

/// Sends a command that frees the context, and goes back to the conversation to see it work.
fn run(app: &mut Snowkite, id: &str, command: &str, tx: &mut Tx) {
    let message = ClientMessage::Send { session_id: id.to_owned(), text: command.to_owned(), images: None, files: None, when: None };
    if app.act(tx, |desk| desk.send(&message)) {
        leave(app, id, tx);
    }
}

/// The line that sums the context up, and what fills it.
pub(super) fn draw(app: &Snowkite, id: &str, usage: &ContextUsage) -> (String, El) {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.context;
    let summary = (words.summary)(&tokens(usage.used), &tokens(usage.max), &percent_of(locale(), usage.used, usage.max));
    let advice = match context_level(Some(&ContextFill { used: usage.used, max: usage.max })) {
        Some(ContextLevel::Rising) => Some((words.advice.rising, c.permission_soft)),
        Some(ContextLevel::High) => Some((words.advice.high, c.error_soft)),
        _ => None,
    };
    let advice = advice.map(|(advice, ground)| {
        let button = |end: &str, name: &str, command: &'static str| {
            let id = id.to_owned();
            Button::new(format!("context-{id}-{end}"), name).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| run(app, &id, command, tx))
        };
        let compact = button("compact", words.compact, words.compact_command).build(theme);
        let clear = button("clear", words.clear, "/clear").tone(Tone::Quiet).build(theme);
        let said = text(advice).font(sizes::BODY).color(c.text).wrap().w_full();
        let note = col().key(format!("context-{id}-advice")).w_full().padding(12.0).gap(8.0).radius(sizes::RADIUS_MD).fill(ground).role("note").label(advice);
        note.child(said).child(row().gap(8.0).child(compact).child(clear))
    });
    (summary, col().w_full().gap(12.0).children(advice).child(body(&format!("context-{id}"), usage, false, theme)))
}

/// What fills the context. `small`: in the panel of the meter.
fn body(key: &str, usage: &ContextUsage, small: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.context;
    let of = |kind: ContextKind| usage.categories.iter().filter(move |category| category.kind == kind && category.tokens > 0);
    let counted: Vec<&ContextCategory> = of(ContextKind::Used).collect();
    let deferred: Vec<&ContextCategory> = of(ContextKind::Deferred).collect();
    let buffer = usage.categories.iter().find(|category| category.kind == ContextKind::Buffer).filter(|category| category.tokens > 0);
    let label = |category: &ContextCategory| words.categories.get(&category.name).map_or_else(|| category.name.clone(), str::to_owned);
    let edge = if small { c.tint_2 } else { c.border };
    let font = if small { sizes::SMALL } else { sizes::BODY };

    // the whole window, to scale: what fills it from the left, the room kept for the automatic summary at its end
    let height = if small { 6.0 } else { 12.0 };
    let layer = || row().absolute(0.0, 0.0).w_full().h_full();
    // at least a sliver, so that a small category still shows
    let part = |at: usize, category: &ContextCategory| {
        el().key(format!("{key}-part-{at}")).h_full().w_frac(share(category.tokens, usage.max).clamp(0.002, 1.0) as f32).fill(chart(at, theme))
    };
    let kept = |category: &ContextCategory| el().key(format!("{key}-kept")).h_full().w_frac(share(category.tokens, usage.max).min(1.0) as f32).fill(c.line);
    let window = el().key(format!("{key}-window")).w_full().h(height).radius(height / 2.0).clip_rounded(height / 2.0).fill(if small { c.tint_2 } else { c.canvas });
    let window = window.role("img").label((words.window_label)(&percent_of(locale(), usage.used, usage.max)));
    let window = window.child(layer().children(counted.iter().enumerate().map(|(at, category)| part(at, category))));
    let window = window.children(buffer.map(|category| layer().child(el().grow(1.0)).child(kept(category))));

    let line = || if small { row().w_full().items_center().h(27.0) } else { row().w_full().items_center().py(4.0) };
    let lines = |rows: Vec<El>| rows.into_iter().flat_map(move |row| [row, el().w_full().h(1.0).fill(edge)]);
    let entry = |category: &ContextCategory, color: Color, muted: bool| {
        let (ink, second) = if muted { (c.text_muted, c.text_muted) } else { (c.text, if small { c.text_secondary } else { c.text }) };
        let side = if small { 8.0 } else { 10.0 };
        let swatch = el().size(side, side).radius(if small { 2.0 } else { 3.0 }).fill(color).a11y_hidden();
        let name = text(label(category)).font(font).color(ink).truncate().shrink();
        let name = row().grow(1.0).min_w(0.0).gap(8.0).items_center().role("rowheader").child(swatch).child(name);
        let figure = |words: String, ink: Color| row().min_w(if small { 56.0 } else { 0.0 }).pl(12.0).justify_end().role("cell").child(digits(text(words).font(font)).color(ink));
        line()
            .role("row")
            .child(name)
            .child(figure(tokens(category.tokens), second))
            .child(figure(percent_of(locale(), category.tokens, usage.max), c.text_muted).w_frac(if small { 0.0 } else { 0.14 }).min_w(56.0))
    };
    let mut rows: Vec<El> = counted.iter().enumerate().map(|(at, category)| entry(category, chart(at, theme), false)).collect();
    rows.extend(buffer.map(|category| entry(category, c.line, !small)));
    let table = col().w_full().role("table").label(words.label).children(lines(rows));

    let title = |words: &str| {
        if small {
            text(words.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM).lh(16.5)).color(c.text_muted).wrap().w_full().role("heading").pt(16.0).pb(4.0)
        } else {
            heading(words, theme).pt(12.0).pb(4.0)
        }
    };
    let said = |words: String| if small { text(words).font(sizes::CAPTION).color(c.text_muted).wrap().w_full().pt(8.0) } else { note(words, theme) };
    let figure = |count: u64| digits(text(tokens(count)).font(font)).color(if small { c.text_secondary } else { c.text });
    let plain = |words: El, count: u64| line().gap(12.0).role("listitem").child(words.truncate().grow(1.0).min_w(0.0)).child(figure(count));

    let on_demand = (!deferred.is_empty()).then(|| {
        let rows = deferred.iter().map(|category| plain(text(label(category)).font(font).color(c.text), category.tokens)).collect();
        let list = col().w_full().role("list").label(words.deferred).children(lines(rows));
        col().w_full().child(title(words.deferred)).child(list).child(said(words.deferred_note.to_owned()))
    });
    let memory = (!usage.memory_files.is_empty()).then(|| {
        let rows = usage.memory_files.iter().map(|file| {
            let path = text(home_relative(&file.path)).font(sizes::SMALL.mono()).color(c.text).help(file.path.clone());
            plain(path, file.tokens)
        });
        let rows = lines(rows.collect());
        col().w_full().child(title(words.memory)).child(col().w_full().role("list").label(words.memory).children(rows))
    });
    let all = col().w_full().child(window).child(el().h(if small { 12.0 } else { 0.0 })).child(table);
    let all = if small { all } else { all.gap(6.0) };
    let all = col().w_full().gap(if small { 0.0 } else { 12.0 }).child(all);
    all.children(usage.auto_compact_at.map(|at| said((words.auto_compact)(&tokens(at))))).children(on_demand).children(memory)
}

/// How full the context of a session is, in its message box.
pub fn meter(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    with_panel(app, id, cx, &mut vec![])
}

fn toggle(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let window = tx.window_key().map(str::to_owned);
    if app.claude_views.open.take().is_some_and(|open| open.session == id && open.window == window) {
        return;
    }
    app.claude_views.open = Some(Meter { session: id.to_owned(), window, due: clock() + MINUTE });
    refresh(app, id, InspectView::Context, tx);
    tx.wake_after(MINUTE);
}

/// `percent` of the ring, all of it for its track.
fn ring(percent: f64, size: f32) -> El {
    let circle = format!(
        "<circle cx=\"10\" cy=\"10\" r=\"7.5\" pathLength=\"100\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.25\" stroke-linecap=\"round\" transform=\"rotate(-90 10 10)\" stroke-dasharray=\"{percent} 100\" />"
    );
    icon(OwnedIcon::from_parts("context-ring", 20.0, circle), size).absolute((sizes::CONTROL - size) / 2.0, (sizes::CONTROL - size) / 2.0).a11y_hidden()
}

/// The button, and its panel in `layer` while it is open.
pub(super) fn with_panel(app: &Snowkite, id: &str, cx: &Cx<Snowkite>, layer: &mut Vec<El>) -> El {
    let Some(session) = session(app, id) else { return el() };
    let Some(context) = session.context.as_ref().filter(|context| context.max > 0) else { return el() };
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.context;
    let open = app.claude_views.open.as_ref().is_some_and(|open| open.session == id && open.window.as_deref() == cx.window_key());
    let percent = js::round(share(context.used, context.max) * 100.0).min(100.0);
    let said = (t().common.percent)(percent);
    let label = (words.chip)(&said);
    let ink = match context_level(Some(context)) {
        Some(ContextLevel::High) => c.error,
        Some(ContextLevel::Rising) => c.permission,
        _ => c.text_secondary,
    };
    let value = digits(text(percent.to_string()).font(TextStyle::new(9.0, sizes::SEMIBOLD).lh(9.0))).color(c.text_secondary).a11y_hidden();
    let face = el()
        .key(format!("context-{id}-meter"))
        .size(sizes::CONTROL, sizes::CONTROL)
        .center()
        .radius(sizes::RADIUS_MD)
        .cursor(Cursor::Pointer)
        .hover_fill(c.tint_2)
        .focus_ring(2.0, 2.0, c.focus);
    let face = face.help(label.clone()).child(ring(100.0, 26.0).color(c.text.alpha(0.14))).child(ring(percent.max(3.0), 26.0).color(ink)).child(value);
    let pressed = id.to_owned();
    let button = headless::Button::new(face).label(label).on_press(move |app: &mut Snowkite, tx: &mut Tx| toggle(app, &pressed, tx));
    let button = button.build().expanded(open).has_popup(HasPopup::Dialog);

    let content = || {
        let head = row().w_full().pb(10.0).gap(12.0).items_baseline().justify_between();
        let head = head.child(text(words.label).font(sizes::STRONG).color(c.text));
        let head = head.child(digits(text(format!("{}/{} ({said})", tokens(context.used), tokens(context.max))).font(sizes::SMALL)).color(c.text_muted));
        let panel = col().w(352.0_f32.min(cx.window_width() - 16.0)).max_h(480.0_f32.min(cx.window_height() * 0.7)).min_h(0.0).scroll(ScrollSpec::default());
        let panel = panel.child(col().w_full().pt(14.0).px(16.0).pb(16.0).child(head).children(known(app, id, words.asking)));
        panel.key(format!("context-{id}-open"))
    };
    Popover::new(&format!("context-{id}"), words.label, button, open)
        .padding(0.0)
        .on_close(|app: &mut Snowkite, _| app.claude_views.open = None)
        .content(content)
        .build(theme, layer)
}

/// What the panel of the meter says: what Claude Code answered or, of an agent, what Snowkite knows without asking.
fn known(app: &Snowkite, id: &str, asking: &str) -> Vec<El> {
    let theme = &app.look.theme;
    let words = &t().session.context;
    let said = |words: String| text(words).font(sizes::CAPTION).color(theme.colors.text_muted).wrap().w_full();
    let Some(session) = session(app, id) else { return vec![] };
    let provider = session.provider.as_deref();
    if provider_can(provider, Capability::Views) {
        let answered = super::answer(app, id, usage).map(|usage| body(&format!("context-{id}-small"), usage, true, theme));
        let late = silent(app, id, &InspectView::Context).then(|| said(too_long(locale()).to_owned()).pb(8.0).role("status"));
        let asking = (late.is_none() && answered.is_none()).then(|| said(asking.to_owned()).role("status"));
        return [late, asking, answered].into_iter().flatten().collect();
    }
    let spent = session.agent_cost_usd.filter(|spent| *spent > 0.0).map(|spent| said((words.agent_spent)(&dollars(locale(), spent, false))));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64);
    let details = provider.and_then(|provider| app.state.store.home(session.machine.as_deref()).worker_details.get(provider));
    let limits = details.map(|details| live_limits(&details.limits, now)).unwrap_or_default();
    let limits = limits.into_iter().map(|limit| {
        let percent = (t().common.percent)(js::round(limit.percent));
        said((words.agent_limit)(&limit_window_name(limit.window_minutes), &percent, &reset_label(limit.resets_at, now))).pt(8.0)
    });
    spent.into_iter().chain(limits).collect()
}
