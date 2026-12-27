use std::time::Duration;

use rune::{Cursor, Easing, El, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::words::t;

use super::logo_dots::{self, LogoPlace};
use super::look;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, sound};

/// When each part starts, in seconds, and how long the last takes.
const NAME: f64 = 2.3;
const TAGLINE: f64 = 2.8;
const LIFT: f64 = 4.5;
const LEAVES: f64 = 0.7;
/// Everything is in place: what a user who reduces motion is shown, and for how long.
const STILL: f64 = 5.5;
const STILL_FOR: f64 = 1.5;

const MARK: f32 = 168.0;
const MARK_SHARE: f32 = 0.26;
const NAME_HEIGHT: f32 = 56.0;
const LINE: f32 = 25.5;
const UNDER_MARK: f32 = 22.0;
const UNDER_NAME: f32 = 16.0;
const ABOVE: f32 = 18.0;
const LIFTS: f32 = 42.0;

const LIFTED: Easing = Easing::cubic(0.65, 0.0, 0.35, 1.0);
/// The `ease` of CSS.
const EASE: Easing = Easing::cubic(0.25, 0.1, 0.25, 1.0);

/// One showing of it.
pub struct Opening {
    /// when it began, on the window's clock; none before its first frame
    began: Option<f64>,
    now: f64,
    skipped: Option<f64>,
    still: bool,
}

impl Opening {
    pub fn new(still: bool) -> Self {
        Self { began: None, now: 0.0, skipped: None, still }
    }

    /// Moves it on. `Some(true)` once it is over, `Some(false)` when it is to be drawn again.
    pub fn play(&mut self, sound: bool, tx: &mut Tx) -> Option<bool> {
        let clock = tx.clock();
        let first = self.began.is_none();
        if first && !self.still {
            sound::intro(sound);
        }
        self.now = clock - *self.began.get_or_insert(clock);
        let leaves = self.leaves();
        if self.now >= leaves + LEAVES {
            return Some(true);
        }
        if self.still && self.now < leaves {
            tx.wake_after(Duration::from_secs_f64(leaves - self.now));
            return first.then_some(false);
        }
        // each frame is drawn for its own time: nothing moves by itself between two
        tx.instant();
        tx.wake_after(Duration::ZERO);
        Some(false)
    }

    /// When it starts to go.
    fn leaves(&self) -> f64 {
        self.skipped.unwrap_or(if self.still { STILL_FOR } else { LIFT })
    }

    pub fn skip(&mut self) {
        if self.skipped.is_none() && self.now < LIFT {
            self.skipped = Some(self.now);
            sound::skip_intro();
        }
    }

    fn left(&self) -> Option<f64> {
        let leaves = self.leaves();
        (self.now >= leaves).then_some(self.now - leaves)
    }

    /// `skip` is what a press on it does.
    pub fn draw(&self, skip: fn(&mut Snowkite, &mut Tx), theme: &Theme, window: (f32, f32)) -> El {
        let words = &t().onboarding.intro;
        let now = if self.still { STILL } else { self.now };
        // how far along what starts at `from` and lasts `seconds` is
        let part = |from: f64, seconds: f64, curve: &Easing| curve.eval(((now - from) / seconds).clamp(0.0, 1.0) as f32);
        let left = self.left();
        let leaving = |after: f64, seconds: f64, curve: &Easing| left.map_or(0.0, |left| curve.eval(((left - after) / seconds).clamp(0.0, 1.0) as f32));

        let letters = words.name.chars().enumerate().map(|(at, letter)| {
            let come = part(NAME + at as f64 * 0.045, 0.9, &sizes::EASING);
            let style = TextStyle::new(46.0, sizes::SEMIBOLD).lh(NAME_HEIGHT).tracking(46.0 * -0.035);
            text(letter.to_string()).key(format!("letter-{at}")).font(style).color(theme.colors.text).opacity(come).blur(10.0 * (1.0 - come)).offset(0.0, 10.0 * (1.0 - come))
        });
        let name = row().h(NAME_HEIGHT).role("heading").label(words.name).children(letters.map(El::a11y_hidden));
        let come = part(TAGLINE, 0.9, &sizes::EASING);
        let tagline =
            text(words.tagline).font(TextStyle::new(17.0, sizes::REGULAR).lh(LINE).tracking(-0.17)).color(theme.colors.text_muted).opacity(come).offset(0.0, 6.0 * (1.0 - come));
        let up = leaving(0.0, 1.1, &LIFTED);
        let fades = leaving(0.0, 0.7, &sizes::EASING);
        let mark = MARK.min(window.1 * MARK_SHARE);
        let height = mark + UNDER_MARK + NAME_HEIGHT + UNDER_NAME + LINE;
        let top = (window.1 - height) / 2.0 - ABOVE;
        let place = LogoPlace { x: f64::from(window.0) / 2.0, y: f64::from(top + mark / 2.0), height: f64::from(mark) };
        let full = || el().absolute(0.0, 0.0).w_full().h_full();
        let dots = full().shape(logo_dots::draw(now, f64::from(window.0), place)).inert().a11y_hidden();
        let words_under = col().absolute(0.0, top + mark + UNDER_MARK).w_full().items_center().gap(UNDER_NAME).child(name).child(col().h(LINE).child(tagline));
        let scene = full().child(dots).child(words_under).offset(0.0, -LIFTS * up).scale(1.0 - 0.04 * up).opacity(1.0 - fades).blur(8.0 * fades);

        let shown = if self.still { 1.0 } else { part(0.8, 0.6, &EASE) };
        let key = text("⏎").font(TextStyle::new(11.0, sizes::REGULAR).mono()).color(theme.colors.text_muted);
        let key = row().px(6.0).py(1.0).radius(5.0).fill(theme.colors.tint_2).border(1.0, theme.colors.tint_2).child(key).a11y_hidden();
        let hint = row().gap(8.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, look::RING.color());
        let hint = hint.child(text(words.skip).font(sizes::SMALL).color(theme.colors.text_faint).a11y_hidden()).child(key);
        let hint = headless::Button::new(hint.key("opening-skip")).label(words.skip).on_press(skip).build();

        el().key("opening")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .role("region")
            .label(words.name)
            .fill(look::NIGHT[2].color())
            .radial_gradient([0.5, 0.45], [window.0 * 1.2, window.1 * 0.9], [(0.0, look::NIGHT[0].color()), (0.6, look::NIGHT[1].color()), (1.0, look::NIGHT[2].color())])
            .on_press(skip)
            .focusable(false)
            .child(scene)
            .child(row().pin(None, None, Some(28.0), Some(24.0)).opacity(shown).child(hint))
            .opacity(1.0 - leaving(0.3, 0.9, &sizes::EASING))
    }
}
