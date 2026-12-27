//! The colours the page's first start has of its own (`src/design/onboarding.css`): it is a night scene, whatever the
//! style, and the tokens have none of them.

use std::sync::LazyLock;

use rune::{Color, El, el};

use crate::theme::Theme;

/// The theme of the first start and of the opening, whatever the one chosen.
pub fn classic() -> &'static Theme {
    static CLASSIC: LazyLock<Theme> = LazyLock::new(Theme::default);
    &CLASSIC
}

/// A colour of that file, and how much of it.
#[derive(Clone, Copy)]
pub struct Ink(u32, f32);

impl Ink {
    pub fn color(self) -> Color {
        Color::srgb(self.0).alpha(self.1)
    }

    pub fn mix(self, other: Self, at: f32) -> Color {
        let [_, from @ ..] = self.0.to_be_bytes();
        let [_, to @ ..] = other.0.to_be_bytes();
        let [r, g, b] = std::array::from_fn(|channel| (f32::from(from[channel]) + (f32::from(to[channel]) - f32::from(from[channel])) * at).round() as u8);
        Color::srgb_u8(r, g, b)
    }
}

/// The ground of the opening, from its middle.
pub const NIGHT: [Ink; 3] = [Ink(0x0e1015, 1.0), Ink(0x07080a, 1.0), Ink(0x040405, 1.0)];
pub const DOT: [Ink; 2] = [Ink(0xeceef2, 1.0), Ink(0x8cc2ff, 1.0)];
pub const MARK: Ink = Ink(0xececef, 1.0);
/// Round what has the keyboard.
pub const RING: Ink = Ink(0xdce6ff, 0.6);

/// The card of the steps, from top to bottom, and the light at its top.
pub const STAGE: [Ink; 2] = [Ink(0x0f1116, 1.0), Ink(0x0c0d11, 1.0)];
pub const DAWN: Ink = Ink(0xaabeff, 0.06);
pub const ORB: [Ink; 2] = [Ink(0x1c1f26, 1.0), Ink(0x121419, 1.0)];
pub const ORB_LIGHT: Ink = Ink(0xaabeff, 0.12);
pub const ORB_SHADOW: Ink = Ink(0x96aaff, 0.25);
/// The light that runs round what is being looked at: its tail and its head.
pub const FIBRE: [Ink; 2] = [Ink(0xbecdff, 0.15), Ink(0xebf0ff, 0.95)];

/// The screen a notification comes in on.
pub const DESK: [Ink; 2] = [Ink(0x1b2232, 1.0), Ink(0x0f1218, 1.0)];
pub const NOTE: Ink = Ink(0x282c36, 0.82);
pub const NOTE_ICON: [Ink; 2] = [Ink(0x24262c, 1.0), Ink(0x121317, 1.0)];
pub const NOTE_TEXT: Ink = Ink(0xffffff, 0.75);
pub const NOTE_WHEN: Ink = Ink(0xffffff, 0.5);

/// A round light, `size` points across, that ends at `end` of its half.
pub fn halo(size: f32, light: [Ink; 2], end: f32) -> El {
    let stops = [(0.0, light[0].color()), (0.38, light[1].color()), (end, light[1].color().alpha(0.0))];
    el().size(size, size).radius(size / 2.0).radial_gradient([0.5, 0.5], size / 2.0, stops).inert()
}
