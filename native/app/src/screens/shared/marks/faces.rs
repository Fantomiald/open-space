//! Faces, titles, state marks, tags and search snippets.

use rune::{Color, Cx, El, Span, TextStyle, el, rich, row, text};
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

/// How a state is shown everywhere: a dot in its colour, a circle that turns at work, a small grey dot when nothing is
/// going on.
pub fn state_dot(status: Option<Status>, theme: &Theme) -> El {
    let c = &theme.colors;
    let color = status_color(status, theme);
    let round = |size: f32| el().size(size, size).shrink_by(0.0).radius(size / 2.0);
    match status {
        Some(Status::Working | Status::Compacting) => {
            let track = color.alpha(0.28);
            let stops = [(0.0, track), (0.02, color), (0.3, color), (0.32, track), (1.0, track)];
            round(12.0).child(icons::fibre::fibre(&stops, 1.5, 6.0, 0.9))
        }
        Some(Status::Paused) => round(8.0).border(1.5, color),
        Some(_) => round(8.0).fill(color),
        None => round(6.0).fill(c.tint_4),
    }
}

/// A session's state in the room of a small icon, for a tab or a menu. `label` is for assistive technology.
pub fn status_mark(key: &str, status: Option<Status>, label: &str, theme: &Theme) -> El {
    el().key(key.to_owned()).size(sizes::ICON_SM, sizes::ICON_SM).shrink_by(0.0).center().role("img").label(label.to_owned()).child(state_dot(status, theme))
}

/// A session's state before its name. Its words are for assistive technology and the pointer.
pub fn status_pin(key: &str, status: Option<Status>, resting: bool, label: Option<&str>, theme: &Theme) -> El {
    let said = label.map(str::to_owned).unwrap_or_else(|| status_words(status, resting));
    let pin = el().key(key.to_owned()).size(sizes::ICON_MD, 20.0).shrink_by(0.0).center().role("img").label(said.clone()).help(said).child(state_dot(status, theme));
    if resting { pin.opacity(0.55) } else { pin }
}

/// A session's state at the start of its row in the list: a tile in its colour with its icon, light running around it at
/// work, and a small circle when nothing is going on.
pub fn status_tile(key: &str, status: Option<Status>, label: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let color = status_color(status, theme);
    let side = sizes::HEIGHT_LARGE;
    let tile = el().key(key.to_owned()).size(side, side).shrink_by(0.0).center().radius(sizes::RADIUS_MD).role("img").label(label.to_owned()).help(label.to_owned());
    let icon = match status {
        None => return tile.fill(c.tint_1).border(1.0, c.tint_2).child(el().size(7.0, 7.0).radius(3.5).border(1.25, color)),
        Some(Status::Working | Status::Compacting) => icons::starting(),
        Some(Status::Paused) => icons::pause(),
        Some(Status::Permission) => icons::permission(),
        Some(Status::Question) => icons::question(),
        Some(Status::Finished) => icons::ready(),
        Some(Status::Error) => icons::failed(),
    };
    let tile = tile.fill(color.alpha(0.13)).border(1.0, color.alpha(0.16)).child(icons::sized(icon, sizes::ICON_MD).color(color));
    if !matches!(status, Some(Status::Working | Status::Compacting)) {
        return tile;
    }
    let none = color.alpha(0.0);
    let light = [(0.0, none), (0.64, none), (0.76, color.alpha(0.3)), (0.86, color.mix(c.text, 0.6)), (0.94, none), (1.0, none)];
    tile.child(icons::fibre::fibre(&light, 1.0, sizes::RADIUS_MD, 2.4))
}

/// The state of one session, computed as the page computes it.
pub fn session_pin(key: &str, session: &Session, seen: &Seen, resting: bool, label: Option<&str>, theme: &Theme) -> El {
    let kind = attention_kind(session, seen);
    let status = if resting { None } else { session_status(session, seen) };
    let said = label.map(str::to_owned).unwrap_or_else(|| if resting { status_words(None, true) } else { state_label(session, kind).to_owned() });
    status_pin(key, status, resting, Some(&said), theme)
}

/// A session's title, or its name until it has one. A long title fades and scrolls once when its row is pointed at.
/// It is as wide as its words: what stands at the end of its row is pushed there by an empty `row().grow(1.0)`, since a
/// title that grows is cut before the chips beside it.
pub fn session_title<S>(key: &str, session: &Session, font: TextStyle, color: Color, lit: bool, cx: &Cx<S>) -> El {
    let name = display_name(&session.name, session.title.as_deref());
    scrolling_name(key, name, font, color, lit, cx).w_fit().min_w(0.0).shrink_by(100.0).role("group").label(name)
}

fn chip(key: &str) -> El {
    row().key(key.to_owned()).w_fit().h(sizes::HEIGHT_TAG).px(6.0).items_center().radius(sizes::RADIUS_SM)
}

/// One tag, outlined in its colour.
pub fn tag_chip(key: &str, tag: &str, hue: usize, theme: &Theme) -> El {
    let (ink, edge) = theme.tag_ink(hue);
    let words = text(tag.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink).truncate().shrink().min_w(0.0);
    chip(key).border(1.0, edge).child(words)
}

/// "+N", its hidden names on hover.
fn more_chip(key: &str, count: usize, names: String, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = crate::kit::digits(text(format!("+{count}")).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted));
    chip(key).shrink_by(0.0).border(1.0, c.tint_2).role("img").label(names.clone()).help(names).child(words)
}

/// Tags on one line. `short` keeps the first two of a room name tag, then "+N" with all the hidden names on hover.
pub fn tag_chips(key: &str, tags: &[String], short: bool, saved: &[SavedTag], theme: &Theme) -> El {
    let (shown, more) = if short { room_tags(tags) } else { (tags, 0) };
    let mut line = row().key(key.to_owned()).gap(5.0).items_center().role("group").label(tags.join(", "));
    let hues = session_hues(tags, saved);
    for (at, tag) in shown.iter().enumerate() {
        line = line.child(tag_chip(&format!("{key}-{at}"), tag, hues[at], theme));
    }
    if more > 0 {
        line = line.child(more_chip(&format!("{key}-more"), more, tags[shown.len()..].join(", "), theme));
    }
    line
}

/// The tag proposed for a session that has none.
pub fn suggested_chip(key: &str, tag: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = format!("{tag} ?");
    let words = text(said.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted).truncate().shrink().min_w(0.0);
    chip(key).min_w(0.0).border(1.0, c.tint_2).role("img").label(said).child(words)
}

/// A snippet of found text with the UTF-16 range marked, as JavaScript slices it.
pub fn snippet(key: &str, source: &str, start: usize, length: usize, font: TextStyle, color: Color, theme: &Theme) -> El {
    let before = js::slice(source, 0, start).len();
    let found = before..before + js::slice(source, start, start.saturating_add(length)).len();
    let c = &theme.colors;
    let mark = Span::new(found.start, found.end).bg(c.mark, 1.0).color(c.mark_text);
    rich(source.to_owned(), vec![mark]).span_radius(3.0).key(key.to_owned()).font(font).color(color).wrap().w_full().min_w(0.0)
}
