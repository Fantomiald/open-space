//! The dots around the icon of a view that is empty, or that waits (`src/command/Halo.tsx`, `EmptyState halo`).

use rune::{Color, Cx, El, LiveRegion, el};

use super::{Seed, dots, field};
use crate::Snowkite;
use crate::kit::frames::{EMPTY_MARK, empty_mark, empty_under};

/// How wide a halo is, and how much of its top and its bottom goes over what is above and below.
const SIDE: f32 = 240.0;
const OVER: (f32, f32) = (24.0, 12.0);

/// Dots in a ring around an icon: grey at rest, in the colour of work while `busy`.
pub struct Halo<'a> {
    key: &'a str,
    around: f32,
    busy: bool,
    side: f32,
    over: (f32, f32),
    tone: Option<Color>,
}

impl<'a> Halo<'a> {
    /// `around`: how wide the icon is. `key` tells the halo from the others of the window.
    pub fn new(key: &'a str, around: f32, busy: bool) -> Self {
        Self { key, around, busy, side: SIDE, over: OVER, tone: None }
    }

    /// Another width, all of it its own.
    pub fn side(mut self, side: f32) -> Self {
        (self.side, self.over) = (side, (0.0, 0.0));
        self
    }

    /// The colour while busy, in place of the one of work: amber when it is the user who is waited for.
    pub fn tone(mut self, tone: Color) -> Self {
        self.tone = Some(tone);
        self
    }

    pub fn build(self, app: &Snowkite, icon: El, cx: &mut Cx<Snowkite>) -> El {
        let Self { key, around, side, over: (top, bottom), .. } = self;
        let c = &app.look.theme.colors;
        let glow = if self.busy { self.tone.unwrap_or(c.working) } else { c.text };
        let seed = Seed { offset: dots::offset(around as u64), around: Some(f64::from(around)) };
        let dots = field(app, &format!("{key}-dots"), seed, self.busy, dots::palette(c.text, glow), None, cx);
        let icon = el().key(format!("{key}-inside")).size(around, around).center().child(icon);
        let whole = el().absolute(0.0, -top).size(side, side).center().children(dots).child(icon);
        el().key(format!("{key}-halo")).size(side, side - top - bottom).child(whole)
    }
}

/// A view that is empty as a whole, or `busy` (it starts, it waits), with its icon in a halo: never a row, a box or a
/// search without a match, which are `kit::frames::empty`.
pub fn empty_in_halo(app: &Snowkite, key: &str, icon: El, title: &str, words: Option<&str>, busy: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let mark = Halo::new(key, EMPTY_MARK, busy).build(app, empty_mark(icon, theme), cx).a11y_hidden();
    let view = empty_under(mark, title, words, theme);
    if busy { view.role("status").live_region(LiveRegion::Polite) } else { view }
}
