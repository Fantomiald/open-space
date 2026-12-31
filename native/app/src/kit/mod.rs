//! The shared controls: buttons, fields, dialogs and the rest, each once, as `docs/DESIGN.md` says.
//!
//! The roles, the keys and the focus are those of Rune's kit (`rune_kit::headless`), which has no look of its own; the
//! look is the page's. A control takes the `Theme` it is drawn in and keeps nothing: what it needs from one frame to the
//! next (a text being typed, a menu open) is a field of the screen that draws it.

pub mod autosave;
pub mod buttons;
pub mod chart;
pub mod choices;
pub mod fields;
pub mod frames;
pub mod over;
pub mod qr;
pub mod sheet;
pub mod shown;
pub mod tiles;
pub mod undo;

#[cfg(test)]
mod tests;

pub use buttons::{Button, Create, Tone, icon_button, link};
pub use choices::{Choice, Slider, segmented, switch, tick};
pub use fields::{Field, NumberField, Typed, Typing, cut, typed_number};
pub use over::{Dialog, Opt, Popover, chosen, dress, over, select};
pub use shown::{Copied, corner_dot, dot};
pub use tiles::Tile;

use rune::{El, col};

use crate::theme::Theme;

/// The ring of what has the keyboard: 2 points, 2 outside.
pub(crate) fn ring(el: El, theme: &Theme) -> El {
    el.focus_ring(2.0, 2.0, theme.colors.focus)
}

/// The box of what is typed: its edge lights up while it has the keyboard, one line and no halo round it. `lit`: the accent,
/// or the colour of what is wrong.
pub(crate) fn field_focus(field: El, lit: rune::Color) -> El {
    field.focus_within_ring(1.0, -1.0, lit.alpha(0.6))
}

pub(crate) fn equal_cells(mut cells: impl Iterator<Item = El>, across: usize) -> Vec<El> {
    let cell = |inside: Option<El>| col().grow(1.0).flex_basis(0.0).min_w(0.0).children(inside.map(|inside| inside.w_full().grow(1.0)));
    (0..across).map(|_| cell(cells.next())).collect()
}

/// Figures that keep their width while they change.
pub(crate) fn digits(text: El) -> El {
    text.font_features([(*b"tnum", 1)])
}
