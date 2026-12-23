//! Where the dots are, how large and how lit: `src/command/dot-field.ts`. Three hills of light wander over a grid; a
//! dot grows and brightens under them. When the picture comes, the dots grow from the middle until they cover it all.

use rune::theme::srgb_encode;
use rune::{Color, Shape};

const SPACING: f64 = 14.0;
const SMALLEST: f64 = 0.75;
const LARGEST: f64 = 3.0;
/// wide enough for the dots to touch and hide what is behind
const COVERING: f64 = SPACING * 1.45;
/// How many steps of light are told apart.
pub const LEVELS: usize = 14;
/// how much later than the middle the corners start to grow
const SPREAD: f64 = 0.55;

/// What the dots look like at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub seconds: f64,
    /// how strong the light is, from 0 to 1
    pub energy: f64,
    /// how far the picture has come, from 0 to 1
    pub progress: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    /// from 0 (at rest) to `LEVELS` - 1 (the crest)
    pub level: usize,
}

/// 0 below 0, 1 above 1, and eased in between.
fn smooth(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn between(from: f64, to: f64, at: f64) -> f64 {
    from + (to - from) * at
}

fn hill(point: [f64; 2], center: [f64; 2], width: f64) -> f64 {
    let distance = ((point[0] - center[0]).powi(2) + (point[1] - center[1]).powi(2)) / (width * width);
    if distance > 4.0 { 0.0 } else { (-distance).exp() }
}

/// Two fields side by side do not move together: each has its `seed`.
pub fn offset(seed: u64) -> f64 {
    (seed % 97) as f64 * 1.7
}

/// The dots of an area, row after row. None where it is too small for one.
pub fn dots([width, height]: [f64; 2], offset: f64, moment: Moment) -> Vec<Dot> {
    let Moment { seconds, energy, progress } = moment;
    let (columns, rows) = ((width / SPACING).floor(), (height / SPACING).floor());
    if columns < 1.0 || rows < 1.0 {
        return vec![];
    }
    let time = seconds + offset;
    let wide = width / height;
    let reach = wide.sqrt().max(1.0);
    let (left, top) = ((width - (columns - 1.0) * SPACING) / 2.0, (height - (rows - 1.0) * SPACING) / 2.0);
    let first = [(0.5 + 0.32 * (time * 0.53).sin()) * wide, 0.52 + 0.24 * (time * 0.41).cos()];
    let second = [(0.5 + 0.34 * (time * 0.43 + 3.6).sin()) * wide, 0.5 + 0.28 * (time * 0.49 + 0.6).sin()];
    let third = [(0.5 + 0.26 * (time * 0.29 + 4.1).sin()) * wide, 0.46 + 0.32 * (time * 0.61 + 2.4).cos()];
    let dot = |column: u32, row: u32| {
        let (x, y) = (left + f64::from(column) * SPACING, top + f64::from(row) * SPACING);
        let point = [x / width * wide, y / height];
        let hills = [hill(point, first, 0.23 * reach), 0.92 * hill(point, second, 0.19 * reach), 0.78 * hill(point, third, 0.16 * reach)];
        let light = 0.8 * hills.into_iter().fold(0.0, f64::max) + 0.2 * hills.iter().sum::<f64>();
        let ripple = 0.1 * ((point[0] + point[1]) * 7.0 - time * 1.7).sin();
        let edge = smooth(x.min(width - x).min(y).min(height - y) / (SPACING * 3.2));
        let lit = smooth((light * (1.0 + ripple) - 0.04) * energy * between(0.25, 1.0, edge));
        let mut radius = between(SMALLEST, LARGEST, lit);
        if progress > 0.0 {
            let away = (point[0] / wide - 0.5).hypot(point[1] - 0.5) / 0.7072;
            radius = between(radius, COVERING, smooth(progress * (1.0 + SPREAD) - away * SPREAD).powf(1.6));
        }
        Dot { x, y, radius, level: ((lit * LEVELS as f64) as usize).min(LEVELS - 1) }
    };
    (0..rows as u32).flat_map(|row| (0..columns as u32).map(move |column| (column, row))).map(|(column, row)| dot(column, row)).collect()
}

/// The colour of each level, from the ink at rest to `glow`, its crests mixed with ink again.
pub fn palette(ink: Color, glow: Color) -> [Color; LEVELS] {
    let channels = |color: Color| [color.r, color.g, color.b].map(srgb_encode);
    let mix = |from: Color, to: Color, percent: f64| {
        let (from, to) = (channels(from), channels(to));
        let [r, g, b] = std::array::from_fn(|c| between(f64::from(from[c]), f64::from(to[c]), percent.round() / 100.0) * 255.0).map(|channel: f64| channel.round() as u8);
        Color::srgb_u8(r, g, b)
    };
    std::array::from_fn(|level| {
        let at = level as f64 / (LEVELS - 1) as f64;
        let color = if at < 0.3 { mix(ink, glow, at / 0.3 * 100.0) } else { mix(glow, ink, ((at - 0.6) / 0.4).clamp(0.0, 1.0) * 45.0) };
        color.alpha(between(0.2, 1.0, at.powf(0.8)) as f32)
    })
}

/// Draws the dots into `shape`, the brightest last. They turn opaque as the picture comes.
pub fn draw(mut shape: Shape, size: [f32; 2], offset: f64, moment: Moment, palette: &[Color; LEVELS]) -> Shape {
    let opaque = (moment.progress * 2.2).min(1.0) as f32;
    let mut dots = dots(size.map(f64::from), offset, moment);
    dots.sort_by_key(|dot| dot.level);
    for dot in dots {
        let color = palette[dot.level];
        let [x, y, radius] = [dot.x, dot.y, dot.radius].map(|value| value as f32);
        shape = shape.rounded_rect([x - radius, y - radius, 2.0 * radius, 2.0 * radius], radius, color.alpha(color.a + (1.0 - color.a) * opaque));
    }
    shape
}
