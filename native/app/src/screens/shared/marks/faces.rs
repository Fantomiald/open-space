//! Faces, titles, state marks, tags and search snippets.

use std::cell::RefCell;
use std::rc::Rc;

use atrium_core::protocol::{LibraryAgent, Preferences, Session, TeamMember};
use atrium_core::rules::js;
use atrium_core::rules::tags::room_tags;
use atrium_core::state::list::labels::{Tone, state_label, tone_of};
use atrium_core::state::list::queue::{AttentionKind, Seen, attention_kind, display_name};
use atrium_core::state::list::status::{Status, session_status};
use atrium_core::state::teams::agents::{MarkKind, mark_hue, mark_kind};
use atrium_core::words::t;
use rune::{Color, Cx, El, LoopSpec, Shadow, Span, TextStyle, Tx, col, el, rich, row, text};

use crate::icons;
use crate::icons::marks::{MarkSize, agent_mark, kind_icon};
use crate::kit::shown::scrolling_name;
use crate::theme::tags::session_hues;
use crate::theme::{Theme, sizes};

fn kind_name(kind: MarkKind) -> &'static str {
    match kind {
        MarkKind::Lead => "lead",
        MarkKind::Code => "code",
        MarkKind::Design => "design",
        MarkKind::Test => "test",
        MarkKind::Review => "review",
        MarkKind::Deploy => "deploy",
        MarkKind::Merge => "merge",
        MarkKind::Health => "health",
        MarkKind::Write => "write",
        MarkKind::Data => "data",
        MarkKind::Store => "store",
        MarkKind::Research => "research",
        MarkKind::Translate => "translate",
        MarkKind::Money => "money",
        MarkKind::Legal => "legal",
        MarkKind::Plan => "plan",
        MarkKind::Grow => "grow",
        MarkKind::Agent => "agent",
    }
}

/// The mark of an agent of a pipeline or of the crew, read from its name, job, role and command.
pub fn session_face(key: &str, name: &str, about: &[&str], size: MarkSize, script: bool, title: Option<&str>, theme: &Theme) -> El {
    let kind = mark_kind(std::iter::once(name).chain(about.iter().copied()));
    let icon = if script { icons::terminal() } else { kind_icon(kind_name(kind)) };
    agent_mark(icon, theme.tag_dot(mark_hue(name)), size, title).key(key.to_owned())
}

/// The face of one member of a pipeline, with the role of the library agent it uses.
#[allow(clippy::too_many_arguments)]
pub fn team_face(key: &str, name: &str, members: &[TeamMember], agents: &[LibraryAgent], agent: Option<&str>, size: MarkSize, title: Option<&str>, theme: &Theme) -> El {
    let member = members.iter().find(|member| member.name == name);
    let agent = agent.or_else(|| member.and_then(|member| member.agent.as_deref()));
    let role = agents.iter().find(|each| Some(each.agent.id.as_str()) == agent).map(|each| each.agent.role.as_str());
    let about = [member.map(|member| member.job.as_str()), role, member.map(|member| member.command.as_str())];
    let about: Vec<&str> = about.into_iter().flatten().collect();
    session_face(key, name, &about, size, member.is_some_and(|member| member.script.is_some()), title, theme)
}

fn status_words(status: Option<Status>, resting: bool) -> String {
    if resting {
        return t().composer.composer.resting.to_owned();
    }
    let words = &t().session.states;
    match status {
        None => words.wait,
        Some(Status::Working) => words.work,
        Some(Status::Compacting) => words.compacting.auto,
        Some(Status::Paused) => words.paused,
        Some(Status::Permission) => words.attention.permission,
        Some(Status::Question) => words.attention.question,
        Some(Status::Finished) => words.attention.finished,
        Some(Status::Error) => words.attention.error,
    }
    .to_owned()
}

fn status_color(status: Option<Status>, theme: &Theme) -> Color {
    let c = &theme.colors;
    match status {
        Some(Status::Working | Status::Compacting) => c.working,
        Some(Status::Permission | Status::Question) => c.permission,
        Some(Status::Finished) => c.reply,
        Some(Status::Error) => c.error,
        Some(Status::Paused) | None => c.text_muted,
    }
}

fn status_icon(status: Status) -> El {
    match status {
        Status::Working | Status::Compacting => icons::starting(),
        Status::Paused => icons::pause(),
        Status::Permission => icons::permission(),
        Status::Question => icons::question(),
        Status::Finished => icons::ready(),
        Status::Error => icons::failed(),
    }
}

/// A session's state as a dot, or as the 36 point tile of a list row. Its words are for assistive technology and the pointer.
pub fn status_pin(key: &str, status: Option<Status>, resting: bool, label: Option<&str>, tile: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let color = status_color(status, theme);
    let said = label.map(str::to_owned).unwrap_or_else(|| status_words(status, resting));
    let side = if tile { 36.0 } else { 20.0 };
    let mut pin = el().key(key.to_owned()).size(side, side).center().role("img").label(said.clone()).help(said);
    if tile {
        let ground = if status.is_none() { c.tint_1 } else { color.alpha(0.13) };
        pin = pin.radius(sizes::RADIUS_MD).fill(ground).border(1.0, if status.is_none() { c.tint_1 } else { color.alpha(0.16) });
        if let Some(status) = status {
            pin = pin.child(icons::sized(status_icon(status), sizes::ICON_MD).color(color));
            if matches!(status, Status::Working | Status::Compacting) {
                let stops = [
                    (0.0, color.alpha(0.0)),
                    (0.64, color.alpha(0.0)),
                    (0.76, color.alpha(0.3)),
                    (0.86, color.mix(c.text, 0.6)),
                    (0.94, color.alpha(0.0)),
                    (1.0, color.alpha(0.0)),
                ];
                pin = pin.child(icons::fibre::fibre(&stops, 1.0, sizes::RADIUS_MD, 2.4));
            }
        } else {
            pin = pin.child(el().size(7.0, 7.0).radius(3.5).border(1.25, color));
        }
    } else {
        let side = if status.is_none() { 7.0 } else { 8.0 };
        let mut dot = el().size(side, side).radius(side / 2.0);
        dot = if status.is_none() {
            dot.border(1.25, color)
        } else {
            dot.fill(color).box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.5, color: color.alpha(0.16), inset: false })
        };
        if matches!(status, Some(Status::Working | Status::Compacting)) {
            dot = dot.looping(LoopSpec::opacity(1.6, 0.0, 0.55, 1.0));
        }
        pin = pin.child(dot);
    }
    if resting {
        pin = pin.opacity(0.55);
    }
    pin
}

/// The state of one session, computed as the page computes it.
pub fn session_pin(key: &str, session: &Session, seen: &Seen, resting: bool, label: Option<&str>, tile: bool, theme: &Theme) -> El {
    let kind = attention_kind(session, seen);
    let status = if resting { None } else { session_status(session, seen) };
    let said = label.map(str::to_owned).unwrap_or_else(|| if resting { status_words(None, true) } else { state_label(session, kind).to_owned() });
    status_pin(key, status, resting, Some(&said), tile, theme)
}

/// A session's title, or its name until it has one. A long title fades and scrolls once when its row is pointed at.
/// It is as wide as its words: what stands at the end of its row is pushed there by an empty `row().grow(1.0)`, since a
/// title that grows is cut before the chips beside it.
pub fn session_title<S>(key: &str, session: &Session, font: TextStyle, color: Color, lit: bool, cx: &Cx<S>) -> El {
    let name = display_name(&session.name, session.title.as_deref());
    scrolling_name(key, name, font, color, lit, cx).w_fit().min_w(0.0).shrink_by(100.0).role("group").label(name).help(name)
}

/// The small state badge of a pipeline salon: a 6 point dot in a 14 point box, its label hidden as on the page.
pub fn state_badge(key: &str, session: &Session, kind: Option<AttentionKind>, theme: &Theme) -> El {
    let said = state_label(session, kind);
    let color = match tone_of(session, kind) {
        Tone::Ask => theme.colors.permission,
        Tone::Done => theme.colors.reply,
        Tone::Work => theme.colors.working,
        Tone::Error => theme.colors.error,
        Tone::Idle => theme.colors.idle,
    };
    let mut dot = el().size(6.0, 6.0).radius(3.0).fill(color);
    if tone_of(session, kind) == Tone::Work {
        dot = dot.looping(LoopSpec::opacity(1.4, 0.0, 0.55, 1.0));
    }
    el().key(key.to_owned()).size(14.0, 14.0).center().role("img").label(said).help(said).child(dot)
}

fn provider_color(cli: &str, theme: &Theme) -> Color {
    let c = &theme.colors;
    match cli {
        "codex" => c.codex,
        "gemini" => c.gemini,
        "kimi" => c.kimi,
        "opencode" => c.opencode,
        _ => c.custom_agent,
    }
}

/// The agent a session runs on instead of Claude: a tag whose dot alone has the agent's colour.
pub fn provider_chip(key: &str, session: &Session, preferences: Option<&Preferences>, theme: &Theme) -> Option<El> {
    let cli = session.provider.as_deref()?;
    let name = atrium_core::state::teams::agents::agent_name(cli, preferences);
    let said = (t().composer.composer.on_provider)(&name);
    let c = &theme.colors;
    let dot = el().size(6.0, 6.0).radius(3.0).fill(provider_color(cli, theme));
    let words = text(name.clone()).key(format!("{key}-name")).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_secondary).truncate().shrink().min_w(0.0);
    Some(
        row()
            .key(key.to_owned())
            .w_fit()
            .min_w(36.0)
            .max_w(144.0)
            .h(sizes::HEIGHT_TAG)
            .px(7.0)
            .gap(9.0)
            .items_center()
            .radius(sizes::RADIUS_SM)
            .border(1.0, c.tint_2)
            .shrink_by(100_000.0)
            .role("img")
            .label(said.clone())
            .help(said)
            .child(dot)
            .child(words),
    )
}

/// No tag of a list is wider: a longer one is cut, its whole name on hover.
const WIDEST: f32 = 128.0;

fn chip(key: &str) -> El {
    row().key(key.to_owned()).w_fit().h(sizes::HEIGHT_TAG).px(7.0).gap(5.0).items_center().radius(sizes::RADIUS_SM)
}

/// Laid out to know its size, never seen, heard nor clicked.
fn measured(chip: El) -> El {
    chip.absolute(0.0, 0.0).opacity(0.0).a11y_hidden().inert()
}

/// One tag, with the stable colour of its name on its dot.
pub fn tag_chip(key: &str, tag: &str, hue: usize, theme: &Theme) -> El {
    let c = &theme.colors;
    let dot = el().size(6.0, 6.0).radius(3.0).fill(theme.tag_dot(hue));
    let words = text(tag.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_secondary).truncate().shrink().min_w(0.0);
    chip(key).border(1.0, c.tint_2).child(dot).child(words)
}

/// "+N", its hidden names on hover. `set_apart`: on the grey ground it has at the end of a list's tags.
fn more_chip(key: &str, count: usize, names: String, set_apart: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let ink = if set_apart { c.text_secondary } else { c.text_muted };
    let words = crate::kit::digits(text(format!("+{count}")).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink));
    let chip = chip(key).role("img").label(names.clone()).help(names).child(words);
    if set_apart { chip.fill(ink.alpha(0.14)) } else { chip }
}

/// Tags on one line. `short` keeps the first two of a room name tag, then "+N" with all the hidden names on hover.
pub fn tag_chips(key: &str, tags: &[String], short: bool, theme: &Theme) -> El {
    let hues = session_hues(tags);
    let (shown, more) = if short { room_tags(tags) } else { (tags, 0) };
    let mut line = row().key(key.to_owned()).gap(4.0).items_center().role("group").label(tags.join(", "));
    for (at, tag) in shown.iter().enumerate() {
        line = line.child(tag_chip(&format!("{key}-{at}"), tag, hues[at], theme));
    }
    if more > 0 {
        line = line.child(more_chip(&format!("{key}-more"), more, tags[shown.len()..].join(", "), false, theme));
    }
    line
}

fn estimated_tag(tag: &str) -> f32 {
    js::len(tag) as f32 * 6.0 + 25.0
}

/// How many tags do not fit on one line of `room`, "+N" taking its own room once there is one: the first always shows,
/// and is cut when it is alone and still too long.
fn hidden_in(widths: &[f32], more: f32, room: f32) -> usize {
    let hidden = |room: f32| {
        let mut used = -4.0;
        let fits = widths.iter().take_while(|width| {
            used += width.min(WIDEST) + 4.0;
            used <= room
        });
        widths.len().saturating_sub(fits.count().max(1))
    };
    match hidden(room) {
        0 => 0,
        _ => hidden(room - more - 4.0),
    }
}

/// Tags that fit whole on one line, then "+N". The screen keeps `hidden` and `cut_short`; `measure` receives their next values.
pub fn fit_tags<S: 'static>(
    key: &str,
    tags: &[String],
    hidden: usize,
    cut_short: &[String],
    theme: &Theme,
    cx: &Cx<S>,
    measure: impl Fn(&mut S, usize, Vec<String>, &mut Tx) + 'static,
) -> El {
    let hues = session_hues(tags);
    let widths: Vec<f32> = tags.iter().enumerate().map(|(at, tag)| cx.layout_size(&format!("{key}-measure-{at}")).map_or_else(|| estimated_tag(tag), |size| size[0])).collect();
    let more_width = cx.layout_size(&format!("{key}-measure-more")).map_or(32.0, |size| size[0]);
    let shown = tags.len().saturating_sub(hidden);
    let mut line = row().key(format!("{key}-row")).w_full().min_w(0.0).gap(4.0).items_center().clip_x();
    for (at, tag) in tags.iter().take(shown).enumerate() {
        let mut chip = tag_chip(&format!("{key}-{at}"), tag, hues[at], theme).max_w(WIDEST);
        if at == 0 {
            chip = chip.shrink().min_w(0.0);
        }
        if cut_short.iter().any(|cut| cut == tag) {
            chip = chip.help(tag.clone());
        }
        line = line.child(chip);
    }
    if hidden > 0 {
        line = line.child(more_chip(&format!("{key}-more"), hidden, tags[shown..].join(", "), true, theme));
    }
    let mut root = col().key(key.to_owned()).w_full().min_w(0.0).shrink().role("group").label(tags.join(", ")).child(line);
    for (at, tag) in tags.iter().enumerate() {
        root = root.child(measured(tag_chip(&format!("{key}-measure-{at}"), tag, hues[at], theme)));
    }
    root = root.child(measured(more_chip(&format!("{key}-measure-more"), hidden.max(1), String::new(), true, theme)));
    let last = Rc::new(RefCell::new((hidden, cut_short.to_vec())));
    let previous = last.clone();
    let tags = tags.to_vec();
    root.on_layout_tx(move |state, rect, tx| {
        let hidden = hidden_in(&widths, more_width, rect[2]);
        let shown = tags.len() - hidden;
        let alone = rect[2] - if hidden > 0 { more_width + 4.0 } else { 0.0 };
        let is_cut = |width: f32| width > WIDEST + 0.5 || shown == 1 && width > alone + 0.5;
        let cut: Vec<String> = tags.iter().zip(&widths).take(shown).filter(|(_, width)| is_cut(**width)).map(|(tag, _)| tag.clone()).collect();
        let mut previous = previous.borrow_mut();
        if *previous != (hidden, cut.clone()) {
            *previous = (hidden, cut.clone());
            measure(state, hidden, cut, tx);
        }
    })
}

/// A snippet of found text with the UTF-16 range marked, as JavaScript slices it.
pub fn snippet(key: &str, source: &str, start: usize, length: usize, font: TextStyle, color: Color, theme: &Theme) -> El {
    let before = js::slice(source, 0, start).len();
    let found = before..before + js::slice(source, start, start.saturating_add(length)).len();
    let c = &theme.colors;
    let mark = Span::new(found.start, found.end).bg(c.mark, 1.0).color(c.mark_text);
    rich(source.to_owned(), vec![mark]).span_radius(3.0).key(key.to_owned()).font(font).color(color).wrap().w_full().min_w(0.0)
}
