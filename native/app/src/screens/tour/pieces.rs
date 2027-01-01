//! The pieces the films are made of (`src/command/PieceFilm.tsx`), drawn from the time alone.

use rune::{Color, El, LineCap, Shape, TextStyle, canvas, el, row, text};
use snowkite_core::state::page_tour::climbed;
use snowkite_core::state::tour_films::Piece;
use snowkite_core::words::t;

use crate::icons;
use crate::icons::marks::{MarkSize, snowkite};
use crate::icons::tools::tool_mark;
use crate::kit::digits;
use crate::screens::pipelines::live;
use crate::screens::shared::marks::session_face;
use crate::theme::Theme;

/// The piece as it is at `now`, with what it holds; none while it is out of sight.
pub fn drawn(piece: &Piece, now: f64, key: &str, theme: &Theme) -> Option<El> {
    let pose = piece.pose(now);
    if pose.opacity <= 0.0 || pose.grown <= 0.0 {
        return None;
    }
    let ([mut x, mut y], mut w, mut h) = ([piece.x + pose.at[0], piece.y + pose.at[1]], piece.w, piece.h);
    match piece.grows.as_ref().map(|grows| grows.0.as_str()) {
        Some("across") => w *= pose.grown,
        Some(_) => {
            y += h * (1.0 - pose.grown);
            h *= pose.grown;
        }
        None => {}
    }
    if piece.hand {
        (x, y) = (x.round(), y.round());
    }
    let mut body = el().key(key.to_owned()).absolute(x, y).size(w, h).radius(piece.radius.min(h / 2.0)).opacity(pose.opacity);
    if let Some(fill) = &piece.fill {
        body = body.fill(filled(fill, theme));
    }
    if let Some(edge) = &piece.edge {
        body = body.border(1.0, edged(edge, theme));
    }
    if pose.scale != 1.0 {
        body = body.scale(pose.scale).scale_motion(rune::Anim::INSTANT);
    }
    if piece.clip {
        body = body.clip_soft(0.0);
    }
    let kids = piece.kids.iter().enumerate().filter_map(|(at, kid)| drawn(kid, now, &format!("{key}-{at}"), theme));
    // what a piece holds is placed from its corner, whatever its edge
    let inset = if piece.edge.is_some() { -1.0 } else { 0.0 };
    let held = el().absolute(inset, inset).size(w, h).children(inside(piece, now, [w, h], key, theme)).children(kids);
    Some(body.child(held))
}

fn inside(piece: &Piece, now: f64, [w, h]: [f32; 2], key: &str, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let ink = toned(piece.tone.as_deref(), theme);
    if let Some((from, to, at, over)) = piece.climb {
        let count = from as usize + climbed((to - from) as usize, at, over, now);
        return Some(words(piece, format!("{}{count}{}", piece.before, piece.after), w, ink));
    }
    let said = piece.text.as_deref().and_then(|key| t().tour.film.get(key)).or(piece.say.as_deref());
    if let Some(said) = said {
        let share = piece.typed.map_or(1.0, |(at, over)| ((now - at) / over).clamp(0.0, 1.0));
        let count = (said.chars().count() as f64 * share).ceil() as usize;
        return Some(words(piece, said.chars().take(count).collect(), w, ink));
    }
    if let Some(name) = &piece.icon {
        return Some(if name == "star" { star(w, ink) } else { icons::sized(icon(name), w).color(ink) });
    }
    if let Some(id) = &piece.logo {
        return Some(tool_mark(id, w, true, c.text));
    }
    if piece.brand {
        return Some(snowkite(w).color(c.text));
    }
    if piece.mark.is_some() {
        let face = session_face(&format!("{key}-face"), t().tour.film.triage, &["review"], MarkSize::Md, false, None, theme);
        return Some(face.size(w, h));
    }
    if piece.hand {
        return Some(hand(theme).size(w, h));
    }
    if let Some(values) = &piece.line {
        let step = w / (values.len() - 1) as f32;
        let line: Vec<[f32; 2]> = values.iter().enumerate().map(|(at, value)| [at as f32 * step, (1.0 - value) * h]).collect();
        let ground: Vec<[f32; 2]> = line.iter().copied().chain([[w, h], [0.0, h]]).collect();
        return Some(canvas(Shape::new().fill(ground, ink.alpha(0.14)).stroke_with(line, false, 1.75, LineCap::Round, ink)).size(w, h));
    }
    let curve = live::curve(piece.wire?);
    let still = canvas(Shape::new().stroke_with(curve.clone(), false, 1.5, LineCap::Butt, c.working.alpha(0.55))).absolute(0.0, 0.0).size(w, h);
    let sideways = (curve[0][0] - curve[curve.len() - 1][0]).abs() > (curve[0][1] - curve[curve.len() - 1][1]).abs();
    Some(el().size(w, h).child(still).children(live::light(&curve, live::beam(c.working, theme), sideways, false, false)))
}

fn words(piece: &Piece, said: String, w: f32, ink: Color) -> El {
    let size = piece.size.unwrap_or(13.0);
    let font = TextStyle::new(size, piece.weight.unwrap_or(400.0)).lh(size * 1.5);
    let line = row().w(w).child(digits(text(said).font(font).color(ink).truncate()));
    match piece.align.as_deref() {
        Some("middle") => line.justify_center(),
        Some(_) => line.justify_end(),
        None => line,
    }
}

fn star(size: f32, ink: Color) -> El {
    let points: Vec<[f32; 2]> = (0..10_u8)
        .map(|at| {
            let (turn, far) = (f32::from(at) * std::f32::consts::PI / 5.0, if at % 2 == 0 { size / 2.0 } else { size / 4.6 });
            [size / 2.0 + far * turn.sin(), size / 2.0 - far * turn.cos()]
        })
        .collect();
    canvas(Shape::new().fill(points, ink)).size(size, size)
}

/// The arrow of a mouse.
pub fn hand(theme: &Theme) -> El {
    const ARROW: [[f32; 2]; 5] = [[3.0, 2.0], [17.5, 8.0], [11.2, 10.2], [9.0, 16.8], [3.0, 2.0]];
    canvas(Shape::new().fill(ARROW[..4].to_vec(), theme.colors.text).stroke_with(ARROW.to_vec(), true, 1.25, LineCap::Round, theme.colors.floor)).size(20.0, 20.0)
}

fn icon(name: &str) -> El {
    match name {
        "clock" => icons::clock(),
        "webhook" => icons::webhook(),
        "check" => icons::check(),
        "ready" => icons::ready(),
        "question" => icons::question(),
        "pencil" => icons::pencil(),
        "sparkles" => icons::sparkles(),
        "send" => icons::send_up(),
        "server" => icons::machine(),
        "lock" => icons::lock(),
        "alert" => icons::alert(),
        "pull" => icons::pull_request(),
        "chart" => icons::chart(),
        "moon" => icons::rest(),
        "sun" => icons::wake(),
        "spinner" => icons::starting(),
        _ => icons::trend(),
    }
}

fn filled(name: &str, theme: &Theme) -> Color {
    let c = &theme.colors;
    match name {
        "floor" => c.floor,
        "block" => theme.block,
        "field" => c.field,
        "node" => c.node,
        "raised" => c.tab_raised,
        "tint1" => c.tint_1,
        "tint2" => c.tint_2,
        "tint3" => c.tint_3,
        "accent" => c.accent,
        "ok" => c.reply,
        "ask" => c.permission,
        "bad" => c.error,
        _ => c.working,
    }
}

fn edged(name: &str, theme: &Theme) -> Color {
    let c = &theme.colors;
    match name {
        "quiet" => c.tint_2,
        "line" => c.tint_3,
        "strong" => c.tint_4,
        "ok" => c.reply.alpha(0.65),
        "ask" => c.permission.alpha(0.6),
        "bad" => c.error.alpha(0.6),
        _ => c.working,
    }
}

fn toned(name: Option<&str>, theme: &Theme) -> Color {
    let c = &theme.colors;
    match name {
        Some("soft") => c.text_secondary,
        Some("muted") => c.text_muted,
        Some("faint") => c.text_faint,
        Some("ok") => c.reply,
        Some("ask") => c.permission,
        Some("bad") => c.error,
        Some("work") => c.working,
        Some("onAccent") => c.accent_text,
        Some("onOk") => c.floor,
        _ => c.text,
    }
}
