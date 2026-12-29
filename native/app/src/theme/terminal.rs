//! The colours of a terminal (`src/design/terminal-palette.ts`): the surface of code, and the sixteen ANSI colours
//! made for a dark ground or for a light one. On a dark one the tones of the style take over five of them.

use snowkite_core::state::workspace::terminal::Palette;

use super::Colors;
use super::style::Rgb;

/// Light: dark text reads better on it than light text (the luminance where both stand out alike).
pub fn is_light(ground: Rgb) -> bool {
    ground.luminance() > 0.179
}

/// The ANSI colours made for `ground`.
pub fn ansi_for(ground: Rgb) -> [u32; 16] {
    if is_light(ground) { Palette::LIGHT.ansi } else { Palette::DARK.ansi }
}

/// The terminal of a style, what is see-through laid over its ground.
pub(super) fn palette(colors: &Colors) -> Palette {
    let (ground, accent) = (Rgb::of(colors.canvas), Rgb::of(colors.accent));
    let mut ansi = ansi_for(ground);
    if !is_light(ground) {
        // red, green, yellow, blue, magenta
        ansi[1..6].copy_from_slice(&[colors.error, colors.reply, colors.permission, colors.working, colors.peer].map(|tone| Rgb::of(tone).packed()));
    }
    let soft = accent.over(f64::from(colors.accent_soft.a), ground).packed();
    Palette { ansi, foreground: Rgb::of(colors.text).packed(), background: ground.packed(), cursor: accent.packed(), selection: soft, found: soft, found_current: accent.packed() }
}
