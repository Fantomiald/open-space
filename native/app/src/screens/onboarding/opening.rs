//! The opening (`src/command/Intro.tsx`): threads come to the feet of the mark, it lights up, its name and its line
//! follow, and all of it leaves upwards. Drawn from the time it has played alone, so that it is the same at any pace.

use std::time::Duration;

use rune::{Cursor, Easing, El, Path, Shape, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::words::t;

use super::look;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, sound};

/// When each part starts, in seconds, and how long the last takes.
const DRAW: f64 = 1.48;
const BLOOM: f64 = 2.35;
const NAME: f64 = 2.65;
const TAGLINE: f64 = 3.25;
const LIFT: f64 = 5.6;
const LEAVES: f64 = 0.7;
/// Everything is in place: what a user who reduces motion is shown, and for how long.
const STILL: f64 = 5.5;
const STILL_FOR: f64 = 1.5;

const SAILS: [&str; 2] = [
    "M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982Z",
    "M18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z",
];
/// Where the feet of the mark are, of 64, and the side their threads come from.
const FEET: [(f32, f32); 2] = [(14.8, -1.0), (19.2, 1.0)];
const FOOT: f32 = 57.0;
const STRANDS: u8 = 5;
const MARK: f32 = 104.0;
const SCALE: f32 = MARK / 64.0;
/// The mark, its name, its line, and the spaces between them; how far over the middle they are.
const NAME_HEIGHT: f32 = 56.0;
const LINE: f32 = 25.5;
const HERO: f32 = MARK + 22.0 + NAME_HEIGHT + 16.0 + LINE;
const ABOVE: f32 = 18.0;

const DRAWN: Easing = Easing::cubic(0.55, 0.0, 0.25, 1.0);
const TRACED: Easing = Easing::cubic(0.3, 0.0, 0.2, 1.0);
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
        let hero = col()
            .items_center()
            .child(self.mark(theme, now))
            .child(name)
            .gap(22.0)
            .child(col().h(LINE).child(tagline).offset(0.0, -6.0))
            .offset(0.0, -ABOVE - (60.0 - ABOVE) * up)
            .scale(1.0 - 0.04 * up)
            .opacity(1.0 - fades)
            .blur(8.0 * fades);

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
            .child(threads(now, window))
            .child(col().absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().child(hero))
            .child(row().pin(None, None, Some(28.0), Some(24.0)).opacity(shown).child(hint))
            .opacity(1.0 - leaving(0.3, 0.9, &sizes::EASING))
    }

    fn mark(&self, theme: &Theme, now: f64) -> El {
        let part = |from: f64, seconds: f64| ((now - from) / seconds).clamp(0.0, 1.0) as f32;
        let traced = TRACED.eval(part(DRAW, 1.0));
        let filled = sizes::EASING.eval(part(DRAW + 0.85, 0.8));
        let mut shape = Shape::new();
        for sail in SAILS {
            let path = Path::from_svg(sail);
            shape = shape.fill_path(&scaled(&path), look::MARK.color().alpha(filled));
            if traced > 0.0 {
                let line = stretch(&path, 0.0, 160.0 * traced).into_iter().map(|[x, y]| [x * SCALE, y * SCALE]).collect::<Vec<_>>();
                shape = shape.stroke(line, 1.1 * SCALE, theme.colors.accent);
            }
        }
        // the glow grows, then all but goes
        let glow = part(DRAW, 2.4);
        let (blur, alpha) = if glow < 0.35 {
            let come = sizes::EASING.eval(glow / 0.35);
            (10.0 * come, 0.55 * come)
        } else {
            let go = sizes::EASING.eval((glow - 0.35) / 0.65);
            (10.0 - 8.0 * go, 0.55 - 0.4 * go)
        };
        let bloom = part(BLOOM, 2.4);
        let (light, size) = if bloom < 0.3 {
            let come = sizes::EASING.eval(bloom / 0.3);
            (come, 0.4 + 0.65 * come)
        } else {
            let go = sizes::EASING.eval((bloom - 0.3) / 0.7);
            (1.0 - 0.55 * go, 1.05 - 0.05 * go)
        };
        let halo = look::halo(520.0, look::BLOOM, 0.66).opacity(light).scale(size).absolute((MARK - 520.0) / 2.0, (MARK - 520.0) / 2.0);
        let mark = el().size(MARK, MARK).shape(shape).drop_shadow(0.0, 0.0, blur, look::GLOW.color().alpha(alpha));
        el().size(MARK, MARK).child(halo).child(mark).a11y_hidden()
    }
}

fn scaled(path: &Path) -> Path {
    // Rune scales no path: its outline, close enough to be smooth at any size
    Path::new().polygon(stretch(path, 0.0, path.length()).into_iter().map(|[x, y]| [x * SCALE, y * SCALE]).collect::<Vec<_>>())
}

/// The part of a path between two distances, as points a pixel or so apart.
fn stretch(path: &Path, from: f32, to: f32) -> Vec<[f32; 2]> {
    let sampler = path.transformed_sampler([0.0, 0.0], [1.0, 1.0]);
    let (from, to) = (from.max(0.0), to.min(sampler.length()));
    let step = (sampler.length() / 160.0).clamp(0.5, 8.0);
    let steps = ((to - from) / step).ceil().max(1.0) as u16;
    (0..=steps).filter_map(|at| sampler.sample_at(from + (to - from) * f32::from(at) / f32::from(steps))).map(|sample| sample.point).collect()
}

/// The threads that come from both sides to the feet of the mark, each with a light that runs along it.
fn threads(now: f64, (width, height): (f32, f32)) -> El {
    let gone = EASE.eval(((now - 2.5) / 1.6).clamp(0.0, 1.0) as f32);
    let (left, top) = ((width - MARK) / 2.0, (height - HERO) / 2.0 - ABOVE);
    let foot_y = top + FOOT * SCALE;
    let (mut lines, mut lights) = (Shape::new(), Shape::new());
    for (x, side) in FEET {
        let foot = left + x * SCALE;
        for strand in 0..STRANDS {
            let along = DRAWN.eval(((now - 0.25 - f64::from(strand) * 0.11) / 1.25).clamp(0.0, 1.0) as f32);
            if along <= 0.0 {
                continue;
            }
            let strand = f32::from(strand);
            let start = [if side < 0.0 { -20.0 } else { width + 20.0 }, foot_y + 70.0 + strand * 34.0];
            let bend = (foot - start[0]).abs();
            let path = Path::new().move_to(start).cubic_to([start[0] - side * bend * 0.45, start[1]], [foot + side * (bend * 0.38 + strand * 10.0), foot_y], [foot, foot_y]);
            let length = path.length();
            lines = lines.stroke(stretch(&path, 0.0, length * along), 1.0, look::STRAND.color().alpha(0.1 * (0.9 - strand * 0.14)));
            let head = -70.0 + along * (length + 66.0);
            let bright = (1.0 - strand * 0.15) * (along / 0.12).min((1.0 - along) / 0.1).clamp(0.0, 1.0);
            if bright > 0.0 && head + 70.0 > 0.0 {
                lights = lights.stroke(stretch(&path, head, head + 70.0), 1.4, look::PULSE.color().alpha(bright));
            }
        }
    }
    let layer = || el().absolute(0.0, 0.0).w_full().h_full();
    layer().opacity(1.0 - gone).child(layer().shape(lines)).child(layer().shape(lights).drop_shadow(0.0, 0.0, 3.0, look::GLOW.color().alpha(0.8))).inert().a11y_hidden()
}
