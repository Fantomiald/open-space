//! An agent as points of light (`src/state/agent-light.ts`, `src/design/agent-light.css`): their shape says its role,
//! their colour and the side they are lit from its name.

use rune::{Color, El, Shadow, canvas_with, el};
use snowkite_core::state::teams::agents::{MarkKind, mark_hue, mark_side};

use crate::icons::marks::MarkSize;
use crate::theme::Theme;
use crate::theme::style::Rgb;

/// How many steps of light are told apart.
const LEVELS: usize = 6;
/// The square the points are laid out in, whatever the size of the mark.
const VIEW: f64 = 100.0;
/// Where the light comes from: the top, the right, the bottom, the left.
const SIDES: [[f64; 2]; 4] = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]];

fn bell(distance: f64, width: f64) -> f64 {
    (-(distance / width).powi(2)).exp()
}

fn spot(x: f64, y: f64, [center_x, center_y]: [f64; 2], width: f64) -> f64 {
    bell((x - center_x).hypot(y - center_y), width)
}

/// How lit a point is, from -1 to 1 both ways, before the side the light comes from.
fn light(kind: MarkKind, x: f64, y: f64) -> f64 {
    match kind {
        MarkKind::Lead if y > 0.0 => bell(x.abs() - 0.62, 0.27),
        MarkKind::Lead => bell(x.hypot(y) - 0.62, 0.27),
        MarkKind::Code => bell((x + y) * 0.71, 0.34),
        MarkKind::Review => bell(x.hypot(y) - 0.66, 0.25),
        MarkKind::Test => spot(x, y, [0.52, -0.52], 0.52).max(spot(x, y, [-0.52, 0.52], 0.52)),
        MarkKind::Write => bell(y - 0.5 * (x * 3.1).sin(), 0.3),
        MarkKind::Deploy => bell(y + 0.75 - x.abs() * 1.2, 0.32),
        MarkKind::Design => bell((0.75 - y).max(0.0), 0.75),
        MarkKind::Legal => bell(x.hypot(y) - 0.66, 0.3) * if x < 0.25 { 1.0 } else { 0.05 },
        MarkKind::Health => bell(x, 0.24).max(bell(y, 0.24)),
        MarkKind::Translate => bell(x.abs() - 0.62, 0.24),
        MarkKind::Merge if y < 0.0 => bell(x.abs() + y * 0.9, 0.3),
        MarkKind::Merge => bell(x, 0.26),
        MarkKind::Data => {
            if y > -x * 0.8 - 0.05 {
                1.0
            } else {
                0.02
            }
        }
        MarkKind::Store => bell(y.abs() - 0.62, 0.24),
        MarkKind::Research => {
            let handle = if x > 0.1 && y > 0.1 { bell(x - y, 0.24) } else { 0.0 };
            bell((x + 0.25).hypot(y + 0.25) - 0.5, 0.24).max(handle)
        }
        MarkKind::Money => bell(x.abs() + y.abs() - 0.85, 0.28),
        MarkKind::Plan => bell(x + 0.66, 0.24).max(bell(y - 0.66, 0.24)),
        MarkKind::Grow => bell((x + 1.0).hypot(y - 1.0) - 1.35, 0.32),
        MarkKind::Agent => spot(x, y, [0.0, 0.0], 0.8),
    }
}

/// A point of light, in a square of 100.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: f64,
    y: f64,
    radius: f64,
    /// from 0, the faintest, to `LEVELS` - 1
    level: usize,
}

/// The points of a mark, row after row: seven a side, five when it is `small`.
fn points(kind: MarkKind, side: usize, small: bool) -> Vec<Point> {
    let cells = if small { 5_u8 } else { 7 };
    let last = f64::from(cells - 1);
    let pitch = 80.0 / f64::from(cells);
    let start = VIEW / 2.0 - pitch * last / 2.0;
    let grid = || (0..cells).flat_map(|row| (0..cells).map(move |column| [f64::from(column), f64::from(row)]));
    let lights: Vec<f64> = grid()
        .map(|cell| {
            let [x, y] = cell.map(|at| (at / last - 0.5) * 2.0);
            light(kind, x, y) * (0.4 + 0.6 * spot(x, y, SIDES[side], 1.3))
        })
        .collect();
    let top = lights.iter().copied().fold(0.0, f64::max);
    grid()
        .zip(lights)
        .map(|([column, row], light)| {
            let lit = (light / top).powf(0.8);
            let radius = pitch * (0.1 + if small { 0.4 } else { 0.37 } * lit);
            Point { x: start + column * pitch, y: start + row * pitch, radius, level: ((lit * LEVELS as f64) as usize).min(LEVELS - 1) }
        })
        .collect()
}

/// The six hues of the marks.
const HUES: [u32; 6] = [0x8fb0f2, 0xb3a0ee, 0x86c6de, 0xd6a6c6, 0x9aa6c4, 0xd3d7e2];

/// The colour of each level: fainter than the hue, then nearer to the ink.
fn colors(hue: Rgb, ink: Rgb) -> [Color; LEVELS] {
    let paint = |color: Rgb| Color::srgb(color.packed());
    let whole = paint(hue);
    [whole.alpha(0.2), whole.alpha(0.36), whole.alpha(0.56), whole.alpha(0.76), paint(ink.mix(hue, 0.78)), paint(ink.mix(hue, 0.48))]
}

/// The mark of an agent, a sub-agent or an automation. With a `title`, it is a picture of that name, shown under the
/// pointer; without, a decoration. Given another size, its points follow.
pub fn agent_light(kind: MarkKind, name: &str, size: MarkSize, title: Option<&str>, theme: &Theme) -> El {
    let c = &theme.colors;
    let hue = Rgb::hex(HUES[mark_hue(name)]);
    let levels = colors(hue, Rgb::of(c.text));
    let points = points(kind, mark_side(name), matches!(size, MarkSize::Xs | MarkSize::Sm));
    let light = canvas_with(move |[width, _], _| {
        let scale = f64::from(width) / VIEW;
        points.iter().fold(rune::Shape::new(), |shape, point| {
            let [x, y, radius] = [point.x, point.y, point.radius].map(|value| (value * scale) as f32);
            shape.rounded_rect([x - radius, y - radius, 2.0 * radius, 2.0 * radius], radius, levels[point.level])
        })
    });
    let ground = |share: f64| Color::srgb(Rgb::of(c.node).mix(hue, share).packed());
    let side = size.points();
    let tile = el().size(side, side).radius(side * 0.3).linear_gradient(std::f32::consts::PI, [(0.0, ground(0.17)), (1.0, ground(0.05))]);
    let tile = tile.border(1.0, Color::srgb(hue.packed()).alpha(0.2)).box_shadow(Shadow { x: 0.0, y: 1.0, blur: 0.0, spread: 0.0, color: c.tint_1, inset: true });
    let tile = tile.child(light.w_full().h_full().inert().a11y_hidden());
    match title {
        Some(title) => tile.role("img").label(title).help(title),
        None => tile.a11y_hidden(),
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use serde_json::{Value, json};
    use snowkite_core::state::teams::agents::{mark_hue, mark_kind, mark_side};

    use super::{HUES, LEVELS, points};

    /// Every kind of mark, and names of one kind that are told apart by their light.
    const AGENTS: [[&str; 2]; 22] = [
        ["Lead", "Chef d’orchestre"],
        ["Pico", "Développeur"],
        ["Lulu", "Maquette le paywall"],
        ["QA-staging", "/qa"],
        ["Rex", "Relecteur de code"],
        ["Deploy back", "/release-deploy"],
        ["Nudge stale pull requests", ""],
        ["Santé", "/release-health"],
        ["Plume", "Rédacteur"],
        ["Zed", "Analytics"],
        ["Momo", "Référencement"],
        ["Iris", "Veille"],
        ["Yuki", "Traductrice"],
        ["Pricing", "Recherche les prix"],
        ["Lex", "Juridique"],
        ["Ada", "Découpe les tickets"],
        ["Bouba", "Marketing"],
        ["Margot", ""],
        ["Docs link check", ""],
        ["Nightly end-to-end tests", ""],
        ["  Zoé 🦊 ", ""],
        ["", ""],
    ];

    #[test]
    fn the_points_are_those_of_the_page() {
        let script = "const { lightDots } = await import('./src/state/agent-light.ts');
            const { markHue, markKind, markSide } = await import('./src/state/agent-mark.ts');
            console.log(JSON.stringify(JSON.parse(process.argv[1]).map((about) => {
              const [kind, side] = [markKind(...about), markSide(about[0])];
              return { hue: markHue(about[0]), side, kind, dots: [false, true].map((small) => lightDots(kind, side, small)) };
            })));";
        let done = Command::new("node")
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["--input-type=module", "-e", script, &json!(AGENTS).to_string()])
            .output()
            .expect("node");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        let theirs: Vec<Value> = serde_json::from_slice(&done.stdout).expect("JSON");
        let mut kinds = std::collections::BTreeSet::new();
        for (about, theirs) in AGENTS.iter().zip(&theirs) {
            let kind = mark_kind(about.iter().copied());
            assert_eq!(format!("{kind:?}").to_lowercase(), theirs["kind"], "{about:?}");
            assert_eq!(json!([mark_hue(about[0]), mark_side(about[0])]), json!([theirs["hue"], theirs["side"]]), "{about:?}");
            kinds.insert(format!("{kind:?}"));
            for (small, theirs) in [false, true].into_iter().zip(theirs["dots"].as_array().expect("two sizes")) {
                let ours = points(kind, mark_side(about[0]), small);
                let path = |level: usize| {
                    let circle = |point: &super::Point| {
                        let (left, y, r, across) = (point.x - point.radius, point.y, point.radius, point.radius * 2.0);
                        format!("M{left:.1} {y:.1}a{r:.1} {r:.1} 0 1 0 {across:.1} 0a{r:.1} {r:.1} 0 1 0 -{across:.1} 0")
                    };
                    ours.iter().filter(|point| point.level == level).map(circle).collect::<String>()
                };
                let ours: Vec<Value> = (0..LEVELS).map(|level| (level, path(level))).filter(|(_, d)| !d.is_empty()).map(|(level, d)| json!({ "d": d, "level": level })).collect();
                assert_eq!(json!(ours), *theirs, "{about:?} small: {small}");
            }
        }
        assert_eq!(kinds.len(), 18, "every kind of mark is there: {kinds:?}");
    }

    #[test]
    fn the_hues_and_the_steps_of_light_are_those_of_the_style_sheet() {
        let css = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/design/agent-light.css"));
        for (at, hue) in HUES.iter().enumerate() {
            // the last one is said for all, before the others
            let selector = if at == 5 { "[data-light] {".to_owned() } else { format!("[data-light='{at}'] {{") };
            assert!(css.contains(&format!("{selector} --mark: #{hue:06x};")), "{at}");
        }
        for (level, opacity) in ["0.2", "0.36", "0.56", "0.76"].iter().enumerate() {
            assert!(css.contains(&format!("[data-level='{level}'] {{ opacity: {opacity}; }}")));
        }
        for (level, share) in [(4, 78), (5, 48)] {
            assert!(css.contains(&format!("[data-level='{level}'] {{ fill: color-mix(in srgb, var(--mark) {share}%, rgb(var(--ink))); }}")));
        }
        assert!(css.contains("color-mix(in srgb, var(--mark) 17%, var(--float-node)), color-mix(in srgb, var(--mark) 5%, var(--float-node))"));
    }
}
