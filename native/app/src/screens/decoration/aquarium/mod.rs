//! The aquarium (`src/command/Aquarium.tsx`): a strip of water at the bottom of the main window, lit by the hour. Only
//! there to be looked at: its fish stand for nothing, and it says nothing in the accessibility tree.

mod paint;
mod palette;
mod scene;
mod sprites;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use rune::time::LocalTime;
use rune::{Color, Cursor, Cx, Drag, El, ImageFilter, Phase, Pixels, PointerEvent, Tx, el};

use super::ground::daylight::{Daylight, daylight, hour_of};
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite};
use scene::{ROWS, Scene};

const HEIGHT: f32 = 40.0;
/// How large one of its pixels is.
const PIXEL: f32 = 2.0;
/// Seconds between two images, and between two looks at the hour.
const PACE: f64 = 1.0 / 24.0;
const RELIGHT: f64 = 60.0;
/// It rests once the user did nothing for this long.
const IDLE: f64 = 30.0;

/// One tank lives as long as the strip that shows it.
#[derive(Default)]
pub struct Aquarium {
    tank: RefCell<Weak<RefCell<Tank>>>,
    /// when the user last did something
    touched: f64,
}

struct Tank {
    scene: Scene,
    pixels: Pixels,
    /// the buffer of the image before, for the next one
    spare: Vec<u8>,
    /// how long it has moved
    clock: f64,
    /// when the last image was, while it moves
    last: Option<f64>,
    /// when the hour is looked at next
    relight_at: f64,
    light_style: bool,
    still: bool,
    /// its window has the keyboard
    focused: bool,
}

impl Tank {
    fn new(width: i32, light_style: bool, light: Daylight) -> Self {
        let mut tank =
            Self { scene: Scene::new(width, light), pixels: Pixels::new(), spare: vec![], clock: 0.0, last: None, relight_at: 0.0, light_style, still: false, focused: false };
        tank.draw(0.0);
        tank
    }

    fn draw(&mut self, step: f64) {
        self.clock += step;
        self.scene.frame(self.clock, step);
        self.spare.clear();
        self.spare.extend_from_slice(self.scene.rgba());
        self.spare = self.pixels.replace(self.scene.w as u32, ROWS as u32, std::mem::take(&mut self.spare));
    }

    fn relight(&mut self, light: Daylight) {
        self.scene.set_light(light);
        if self.last.is_none() {
            self.draw(0.0);
        }
    }

    /// The next image, if it is time for one, and when to come back. Never while nobody can see it.
    fn step(&mut self, now: f64, unix_ms: i64, visible: bool, idle: bool) -> Option<f64> {
        if !visible {
            self.last = None;
            return None;
        }
        if now >= self.relight_at {
            self.relight_at = now + RELIGHT;
            self.relight(light_at(unix_ms, self.light_style));
        }
        if self.still || !self.focused || idle {
            self.last = None;
            return Some(self.relight_at);
        }
        let last = *self.last.get_or_insert(now);
        // a frame a little early is taken: the next one would be late
        if now - last < PACE - 0.002 {
            return Some(last + PACE);
        }
        self.last = Some(now);
        self.draw((now - last).min(0.1));
        Some(now + PACE)
    }
}

pub fn thumb(width: i32) -> (Pixels, f32, f32) {
    let tank = Tank::new(width, false, daylight(13.0, false));
    (tank.pixels.clone(), width as f32 * PIXEL, ROWS as f32 * PIXEL)
}

fn light_at(unix_ms: i64, light_style: bool) -> Daylight {
    daylight(hour_of(LocalTime::at(unix_ms)), light_style)
}

impl Place for Aquarium {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let colors = &app.look.theme.colors;
        let room = cx.window_width() - 2.0 * (sizes::GAP + sizes::BORDER);
        let width = (room / PIXEL).ceil().max(1.0) as i32;
        let (light_style, now) = (app.look.theme.light, cx.unix_ms());
        let tank = app.aquarium.tank.borrow().upgrade().unwrap_or_else(|| Rc::new(RefCell::new(Tank::new(width, light_style, light_at(now, light_style)))));
        *app.aquarium.tank.borrow_mut() = Rc::downgrade(&tank);
        let pixels = {
            let mut tank = tank.borrow_mut();
            if tank.scene.w != width {
                tank.scene = Scene::new(width, tank.scene.light);
                tank.draw(0.0);
            }
            if tank.light_style != light_style {
                tank.light_style = light_style;
                tank.relight(light_at(now, light_style));
            }
            let (still, focused) = (cx.is_reduced_motion(), cx.window_focused());
            // `poll` ran before this frame
            if (still, focused) != (tank.still, tank.focused)
                && let Some(wake) = &app.waker
            {
                wake();
            }
            (tank.still, tank.focused) = (still, focused);
            tank.pixels.clone()
        };
        let water = el().size(width as f32 * PIXEL, ROWS as f32 * PIXEL).pixels(&pixels).image_filter(ImageFilter::Nearest);
        let inside = el().absolute(sizes::BORDER, sizes::BORDER).size(room, HEIGHT - 2.0 * sizes::BORDER).clip_rounded(sizes::RADIUS_LG - sizes::BORDER).child(water);
        let strip = el().key("aquarium").w_full().h(HEIGHT).radius(sizes::RADIUS_LG).fill(Color::srgb(palette::BEHIND)).border(sizes::BORDER, colors.border);
        let strip = strip.cursor(Cursor::Pointer).a11y_hidden().child(inside).on_drag(move |_: &mut Snowkite, press: &mut Drag, tx: &mut Tx| {
            tx.live_only();
            let mut tank = tank.borrow_mut();
            if press.phase == Phase::Down && !tank.still {
                tank.scene.poke(f64::from((press.x - sizes::BORDER) / PIXEL), f64::from((press.y - sizes::BORDER) / PIXEL));
            }
        });
        // seen by `poll` as someone doing something, as a key, a click, the wheel and what lights up under the pointer are
        strip.on_pointer_move_local(|_: &mut Snowkite, _: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            tx.request_poll();
        })
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        let Some(tank) = app.aquarium.tank.get_mut().upgrade() else { return false };
        let mut tank = tank.borrow_mut();
        // coming back to the window is doing something
        if tx.input_waiting() || !tank.focused {
            app.aquarium.touched = now;
        }
        let idle = now - app.aquarium.touched >= IDLE;
        if let Some(at) = tank.step(now, tx.unix_ms(), tx.window_visible(), idle) {
            tx.wake_at(at);
        }
        false
    }
}
