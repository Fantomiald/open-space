//! Faces, titles, state marks, tags and search snippets.

use rune::{Color, Cx, El, LoopSpec, Shadow, Span, TextStyle, el, rich, row, text};
use snowkite_core::protocol::{LibraryAgent, SavedTag, Session, TeamMember};
use snowkite_core::rules::js;
use snowkite_core::rules::tags::room_tags;
use snowkite_core::state::list::labels::state_label;
use snowkite_core::state::list::queue::{Seen, attention_kind, display_name};
use snowkite_core::state::list::status::{Status, session_status};
use snowkite_core::state::teams::agents::mark_kind;
use snowkite_core::words::t;

use crate::icons;
use crate::icons::marks::{MarkSize, agent_mark};
use crate::kit::shown::scrolling_name;
use crate::screens::decoration::agent_light::agent_light;
use crate::theme::tags::session_hues;
use crate::theme::{Theme, sizes};

/// The mark of an agent of a pipeline or of the crew, read from its name, job, role and command: points of light, or the
/// terminal for a script's step.
pub fn session_face(key: &str, name: &str, about: &[&str], size: MarkSize, script: bool, title: Option<&str>, theme: &Theme) -> El {
    let kind = mark_kind(std::iter::once(name).chain(about.iter().copied()));
    let mark = if script { agent_mark(icons::terminal(), theme.colors.text_secondary, size, title) } else { agent_light(kind, name, size, title, theme) };
    mark.key(key.to_owned())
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

/// A session's state as an icon alone, in its colour, for a tab or a menu. `label` is for assistive technology.
pub fn status_mark(key: &str, status: Status, label: &str, theme: &Theme) -> El {
    let icon = icons::sized(status_icon(status), sizes::ICON_SM).color(status_color(Some(status), theme));
    el().key(key.to_owned()).size(sizes::ICON_SM, sizes::ICON_SM).center().role("img").label(label.to_owned()).child(icon)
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

fn chip(key: &str) -> El {
    row().key(key.to_owned()).w_fit().h(sizes::HEIGHT_TAG).px(7.0).gap(5.0).items_center().radius(sizes::RADIUS_SM)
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
pub fn tag_chips(key: &str, tags: &[String], short: bool, saved: &[SavedTag], theme: &Theme) -> El {
    let hues = session_hues(tags, saved);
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

/// No more dots than this on a row of the list.
const DOTS_SHOWN: usize = 4;

/// The tags of a row of the list, a dot each, all their names on hover; the one suggested, when there is none, is a ring.
pub fn tag_dots(key: &str, tags: &[String], suggested: Option<&str>, saved: &[SavedTag], theme: &Theme) -> Option<El> {
    let (hues, said) = if tags.is_empty() {
        let tag = suggested.filter(|tag| !tag.is_empty())?;
        (session_hues(&[tag], saved), format!("{tag} ?"))
    } else {
        (session_hues(tags, saved), tags.join(", "))
    };
    let dot = |(at, hue): (usize, usize)| {
        let (dot, color) = (el().key(format!("{key}-{at}")).size(7.0, 7.0).radius(3.5), theme.tag_dot(hue));
        if tags.is_empty() { dot.border(1.5, color) } else { dot.fill(color) }
    };
    let dots = hues.into_iter().take(DOTS_SHOWN).enumerate().map(dot);
    Some(row().key(key.to_owned()).h(20.0).gap(3.0).items_center().role("img").label(said.clone()).help(said).children(dots))
}

/// A snippet of found text with the UTF-16 range marked, as JavaScript slices it.
pub fn snippet(key: &str, source: &str, start: usize, length: usize, font: TextStyle, color: Color, theme: &Theme) -> El {
    let before = js::slice(source, 0, start).len();
    let found = before..before + js::slice(source, start, start.saturating_add(length)).len();
    let c = &theme.colors;
    let mark = Span::new(found.start, found.end).bg(c.mark, 1.0).color(c.mark_text);
    rich(source.to_owned(), vec![mark]).span_radius(3.0).key(key.to_owned()).font(font).color(color).wrap().w_full().min_w(0.0)
}
