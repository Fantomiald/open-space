//! The dots that shimmer in the frame of a picture while an agent draws it (`src/command/PictureField.tsx`), and the
//! light of the hour, which the aquarium is lit by. The same dots make the halo around the icon of a view that is empty or
//! waits (`src/command/Halo.tsx`).

pub mod daylight;
mod dots;
mod halo;

pub use halo::{Halo, empty_in_halo};

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use rune::{Color, Cx, El, ElementShader, Live, LiveRev, Pixels, ShaderSpec, Tx, canvas_with_live};

use crate::{Place, Snowkite};
use dots::{LEVELS, Moment};

/// Seconds between two images, while waiting then while the picture comes.
const WAITING: f64 = 1.0 / 30.0;
const REVEALING: f64 = 1.0 / 60.0;
/// how many seconds the picture takes to come
const REVEAL: f64 = 1.3;
/// how strong the light is until the agent draws
const CALM: f64 = 0.55;
/// the instant shown when nothing may move
const POSED: Moment = Moment { seconds: 3.0, energy: 1.0, progress: 0.0 };

/// The fields shown. One lives as long as the element that draws it.
#[derive(Default)]
pub struct Ground {
    fields: RefCell<Vec<Weak<Field>>>,
    clock: f64,
}

struct Field {
    key: String,
    /// the window it is shown in
    window: Option<String>,
    offset: f64,
    /// how wide what they are around is: a halo
    around: Option<f64>,
    /// what makes the dots drawn again, and nothing else
    rev: LiveRev,
    /// how much of the picture shows on the dots
    picture: Live<f32>,
    state: RefCell<State>,
}

struct State {
    palette: [Color; LEVELS],
    moment: Moment,
    drawing: bool,
    still: bool,
    /// on the screen, not scrolled out of it
    shown: bool,
    /// its window has the keyboard
    awake: bool,
    /// when the last image was, while it moves
    last: Option<f64>,
    reveal: Reveal,
}

#[derive(Clone, Copy, PartialEq)]
enum Reveal {
    Waiting,
    /// the picture is there since the last image
    Asked,
    Since(f64),
    Done,
}

impl State {
    /// The next image, if it is time for one. True when the picture has just taken the place of the dots.
    fn step(&mut self, now: f64, window_visible: bool, field: &Field, tx: &mut Tx) -> bool {
        let revealing = matches!(self.reveal, Reveal::Asked | Reveal::Since(_));
        // nobody would see it come
        if revealing && (self.still || !self.shown || !window_visible) {
            self.reveal = Reveal::Done;
            return true;
        }
        if self.reveal == Reveal::Done || !revealing && (self.still || !self.shown || !self.awake || !window_visible) {
            self.last = None;
            return false;
        }
        if self.reveal == Reveal::Asked {
            self.reveal = Reveal::Since(now);
        }
        let pace = if revealing { REVEALING } else { WAITING };
        let last = self.last.unwrap_or(now);
        // a frame a little early is taken: the next one would be late
        if self.last.is_some() && now - last < pace - 0.002 {
            tx.wake_at(last + pace);
            return false;
        }
        self.last = Some(now);
        let wanted = if self.drawing { 1.0 } else { CALM };
        self.moment.energy += (wanted - self.moment.energy) * ((now - last) / 0.6).min(1.0);
        self.moment.seconds = now;
        if let Reveal::Since(since) = self.reveal {
            self.moment.progress = ((now - since) / REVEAL).min(1.0);
            let shown = (self.moment.progress * 2.6).min(1.0);
            field.picture.set((shown * shown * (3.0 - 2.0 * shown)) as f32);
            if self.moment.progress >= 1.0 {
                self.reveal = Reveal::Done;
                return true;
            }
        }
        field.rev.bump();
        tx.wake_at(now + pace);
        false
    }
}

impl Place for Ground {
    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        app.ground.clock = now;
        let fields = app.ground.fields.get_mut();
        fields.retain(|field| field.strong_count() > 0);
        let (window, visible) = (tx.window_key().map(str::to_owned), tx.window_visible());
        let mut revealed = false;
        for field in fields.iter().filter_map(Weak::upgrade).filter(|field| field.window == window) {
            revealed |= field.state.borrow_mut().step(now, visible, &field, tx);
        }
        revealed
    }
}

/// The dots keep their alpha and take the colours of the picture, more and more.
static PICTURE_ON_DOTS: LazyLock<ShaderSpec> = LazyLock::new(|| {
    ShaderSpec::new(
        "@fragment fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
            let dots = rune_sample_srgb(in.uv);
            let picture = rune_tex0_srgb(in.uv);
            return rune_from_srgb(vec4<f32>(mix(dots.rgb, picture.rgb, picture.a * rune_param(0u)), dots.a));
        }",
    )
});

/// The dots of a picture being drawn, over the whole of its frame, whose corners must clip them. `key` tells the frame
/// from the others of the window, `seed` its movement. The light is calmer until the agent is `drawing`.
///
/// Give the `picture` once it is there and decoded: it comes through the dots, then the answer is `None` and the frame
/// shows it by itself. `None` at once when the picture was there first. What is under the dots must not show the
/// picture before that. If it cannot be read, stop calling this.
pub fn picture_field(app: &Snowkite, key: &str, seed: u64, drawing: bool, picture: Option<&Pixels>, cx: &mut Cx<Snowkite>) -> Option<El> {
    let colors = &app.look.theme.colors;
    let palette = dots::palette(colors.text, colors.working);
    field(app, key, Seed { offset: dots::offset(seed), around: None }, drawing, palette, picture, cx)
}

/// What sets a field apart as long as it lives.
struct Seed {
    offset: f64,
    around: Option<f64>,
}

fn field(app: &Snowkite, key: &str, seed: Seed, drawing: bool, palette: [Color; LEVELS], picture: Option<&Pixels>, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (still, awake) = (cx.is_reduced_motion(), cx.window_focused());
    let mut fields = app.ground.fields.borrow_mut();
    let known = fields.iter().filter_map(Weak::upgrade).find(|field| field.key == key && field.window.as_deref() == cx.window_key());
    let field = match known {
        Some(field) => field,
        None if picture.is_some() => return None,
        None => {
            let energy = if drawing { 1.0 } else { CALM };
            let moment = Moment { seconds: app.ground.clock, energy, progress: 0.0 };
            let state = State { palette, moment, drawing, still, shown: false, awake, last: None, reveal: Reveal::Waiting };
            let window = cx.window_key().map(str::to_owned);
            let field = Field { key: key.to_owned(), window, offset: seed.offset, around: seed.around, rev: LiveRev::new(), picture: Live::new(0.0), state: RefCell::new(state) };
            let field = Rc::new(field);
            fields.push(Rc::downgrade(&field));
            field
        }
    };
    {
        let mut state = field.state.borrow_mut();
        if state.reveal == Reveal::Done {
            return None;
        }
        let arrived = picture.is_some() && state.reveal == Reveal::Waiting;
        if arrived {
            state.reveal = Reveal::Asked;
        }
        // the clock is asked for by `poll`, which has run for this frame
        if (arrived || awake != state.awake || still != state.still)
            && let Some(wake) = &app.waker
        {
            wake();
        }
        (state.palette, state.drawing, state.still, state.awake) = (palette, drawing, still, awake);
    }
    let (drawn, seen) = (field.clone(), field.clone());
    let canvas = canvas_with_live(&field.rev, move |size, _, shape| {
        let state = drawn.state.borrow();
        let moment = if state.still { POSED } else { state.moment };
        let size = size.map(f64::from);
        let dots = match drawn.around {
            Some(around) => dots::halo_dots(size, drawn.offset, moment, around),
            None => dots::dots(size, drawn.offset, moment),
        };
        dots::draw(shape, dots, moment.progress, &state.palette)
    });
    let canvas = canvas.key(key.to_owned()).absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden().on_visible_any(move |on, tx| {
        seen.state.borrow_mut().shown = on;
        tx.live_only();
        tx.wake_at(tx.clock());
    });
    Some(match picture {
        Some(picture) => canvas.shader(ElementShader::new(&*PICTURE_ON_DOTS).texture(picture).live_f32(&field.picture)),
        None => canvas,
    })
}
