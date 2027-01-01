//! The colours of tags (`src/design/tag-colors.ts`): a tag has its own from its name alone, the same for everyone,
//! unless one was chosen for it among the saved tags.

use snowkite_core::protocol::SavedTag;
use snowkite_core::rules::tags::fold_tag;

use super::style::Rgb;

pub const COLORS: [Rgb; 12] = [
    Rgb::hex(0xff8f8a),
    Rgb::hex(0xffb866),
    Rgb::hex(0xf2d45c),
    Rgb::hex(0xa9d95f),
    Rgb::hex(0x6fdc9b),
    Rgb::hex(0x5fd9c8),
    Rgb::hex(0x6fcfff),
    Rgb::hex(0x8cb4ff),
    Rgb::hex(0xb5a3ff),
    Rgb::hex(0xdc9bf0),
    Rgb::hex(0xf29bd2),
    Rgb::hex(0xd8b894),
];

/// Where a tag falls in the colours from its name alone (FNV-1a), whatever its case.
pub fn name_hue(tag: &str) -> usize {
    let hash = tag.trim().to_lowercase().chars().fold(0x811c_9dc5_u32, |hash, letter| (hash ^ u32::from(letter)).wrapping_mul(0x0100_0193));
    hash as usize % COLORS.len()
}

fn chosen_hue(tag: &str, saved: &[SavedTag]) -> Option<usize> {
    let wanted = fold_tag(tag);
    saved.iter().find(|each| fold_tag(&each.name) == wanted)?.hue.map(usize::from).filter(|hue| *hue < COLORS.len())
}

/// The colour chosen for a saved tag, else the one of its name.
pub fn hue(tag: &str, saved: &[SavedTag]) -> usize {
    chosen_hue(tag, saved).unwrap_or_else(|| name_hue(tag))
}

pub fn color(tag: &str) -> Rgb {
    COLORS[name_hue(tag)]
}

/// Where the tags of one session fall, in their order: the colour chosen for it, else each its own, or the next one
/// free when another tag has it.
pub fn session_hues(tags: &[impl AsRef<str>], saved: &[SavedTag]) -> Vec<usize> {
    let mut taken = [false; COLORS.len()];
    for tag in tags {
        if let Some(chosen) = chosen_hue(tag.as_ref(), saved) {
            taken[chosen] = true;
        }
    }
    tags.iter()
        .map(|tag| {
            if let Some(chosen) = chosen_hue(tag.as_ref(), saved) {
                return chosen;
            }
            let own = name_hue(tag.as_ref());
            let free = (0..COLORS.len()).map(|step| (own + step) % COLORS.len()).find(|hue| !taken[*hue]).unwrap_or(own);
            taken[free] = true;
            free
        })
        .collect()
}

/// `color` darkened just enough for white text on it to read, its hue and saturation kept.
pub fn dark_enough_for_white(color: Rgb) -> Rgb {
    let [r, g, b] = color.0.map(|part| f64::from(part) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (lightness, delta) = (f64::midpoint(max, min), max - min);
    let saturation = if delta > 0.0 { delta / (1.0 - (2.0 * lightness - 1.0).abs()) } else { 0.0 };
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta + 6.0) % 6.0
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    let at = |lightness: f64| {
        let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
        let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
        let sixth = [[chroma, second, 0.0], [second, chroma, 0.0], [0.0, chroma, second], [0.0, second, chroma], [second, 0.0, chroma], [chroma, 0.0, second]][hue as usize % 6];
        Rgb(sixth.map(|part| ((part + lightness - chroma / 2.0) * 255.0).round() as u8))
    };
    let mut lightness = lightness;
    while lightness > 0.0 && at(lightness).contrast(Rgb::WHITE) < 4.5 {
        lightness -= 0.005;
    }
    at(lightness.max(0.0))
}
