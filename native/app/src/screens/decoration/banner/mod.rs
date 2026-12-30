mod grid;
mod kite;
#[cfg(test)]
mod tests;
mod train;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use rune::time::LocalTime;
use rune::{Cursor, Cx, Drag, El, ImageFilter, Key, KeyEvent, Phase, Pixels, PointerEvent, Tx, el, row};
use snowkite_core::protocol::{Banner as Kind, BannerPlace, Mod};
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::words::t;

use super::aquarium::Aquarium;
use super::ground::daylight::hour_of;
use crate::screens::mods::windows::page;
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite};
use grid::Grid;
use kite::Kite;

pub const HEIGHT: f32 = 40.0;
const SLOW: f64 = 1.0 / 24.0;
const RELIGHT: f64 = 60.0;
const IDLE: f64 = 30.0;
const SEED: u32 = 7;
const KEY: &str = "banner";
const BEST: &str = "kiteBest";

#[derive(Clone, Copy)]
pub struct Moment {
    pub hour: f64,
    pub month: u32,
}

impl Moment {
    fn at(unix_ms: i64) -> Self {
        let now = LocalTime::at(unix_ms);
        Self { hour: hour_of(now), month: now.month }
    }
}

trait Scene {
    fn pixel(&self) -> i32;
    fn grid(&self) -> &Grid;
    fn resize(&mut self, width: i32);
    fn set_moment(&mut self, moment: Moment);
    fn set_light(&mut self, _: bool) {}
    fn press(&mut self, x: f64, y: f64);
    fn frame(&mut self, step: f64);
    fn game(&mut self) -> Option<&mut Kite> {
        None
    }
}

fn scene_of(kind: &Kind, best: i32) -> Option<Box<dyn Scene>> {
    Some(match kind {
        Kind::Train => Box::new(train::Train::new(SEED)),
        Kind::Kite => Box::new(Kite::new(SEED, best)),
        Kind::Aquarium | Kind::Other(_) => return None,
    })
}

#[derive(Default)]
pub struct Banner {
    strip: RefCell<Weak<RefCell<Strip>>>,
    touched: f64,
    thumbs: RefCell<Vec<(Kind, Pixels, f32, f32)>>,
}

struct Strip {
    kind: Kind,
    scene: Box<dyn Scene>,
    pixels: Pixels,
    last: Option<f64>,
    relight_at: f64,
    light: bool,
    still: bool,
    focused: bool,
}

impl Strip {
    fn draw(&mut self, step: f64) {
        self.scene.frame(step);
        self.show();
    }

    fn show(&mut self) {
        let grid = self.scene.grid();
        self.pixels.replace(grid.width as u32, grid.height as u32, grid.data.clone());
    }

    fn playing(&mut self) -> bool {
        self.scene.game().is_some_and(|game| game.state == kite::State::Run)
    }

    fn step(&mut self, now: f64, unix_ms: i64, visible: bool, idle: bool) -> Option<f64> {
        if !visible {
            self.last = None;
            return None;
        }
        if now >= self.relight_at {
            self.relight_at = now + RELIGHT;
            self.scene.set_moment(Moment::at(unix_ms));
            if self.last.is_none() {
                self.draw(0.0);
            }
        }
        if self.still || !self.focused || idle {
            self.last = None;
            if let Some(game) = self.scene.game() {
                game.pause();
            }
            return Some(self.relight_at);
        }
        let pace = if self.playing() { 0.0 } else { SLOW };
        let last = *self.last.get_or_insert(now);
        if now - last < pace - 0.002 {
            return Some(last + pace);
        }
        self.last = Some(now);
        self.draw((now - last).min(0.1));
        Some(now + if pace > 0.0 { pace } else { 1.0 / 120.0 })
    }
}

fn best_of(app: &Snowkite) -> i32 {
    app.state.desk.kept(BEST).and_then(serde_json::Value::as_i64).and_then(|best| best.try_into().ok()).unwrap_or(0)
}

pub fn shown(app: &Snowkite) -> Option<(Kind, BannerPlace)> {
    let preferences = app.state.store.preferences()?;
    let AppPreferences { banner, banner_place, .. } = AppPreferences::of(preferences);
    preferences.aquarium.unwrap_or(false).then_some((banner, banner_place))
}

/// The mod shown in the banner: none while it is being written, nor once it is deleted.
pub fn mod_shown(app: &Snowkite) -> Option<&Mod> {
    let id = app.state.store.preferences()?.banner_mod.as_deref()?;
    app.state.mods().iter().find(|each| each.id == id && !each.draft)
}

fn mod_strip(app: &Snowkite, of: &Mod, cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let inside = row().w_full().h(HEIGHT - 2.0 * sizes::BORDER).clip_rounded(sizes::RADIUS_LG - sizes::BORDER).child(page(app, KEY, &of.id, true, cx));
    el().key(KEY).w_full().h(HEIGHT).radius(sizes::RADIUS_LG).fill(c.nav).border(sizes::BORDER, c.border).role("group").label(of.name.clone()).child(inside)
}

impl Banner {
    pub fn thumb(&self, kind: &Kind) -> El {
        let mut thumbs = self.thumbs.borrow_mut();
        if !thumbs.iter().any(|(known, ..)| known == kind) {
            let made = match scene_of(kind, 0) {
                Some(mut scene) => {
                    let pixel = scene.pixel();
                    scene.set_moment(Moment { hour: 11.0, month: 4 });
                    scene.resize(320 / pixel);
                    for _ in 0..48 {
                        scene.frame(SLOW);
                    }
                    let grid = scene.grid();
                    let pixels = Pixels::new();
                    pixels.replace(grid.width as u32, grid.height as u32, grid.data.clone());
                    (kind.clone(), pixels, (grid.width * pixel) as f32, (grid.height * pixel) as f32)
                }
                None => {
                    let (pixels, width, height) = super::aquarium::thumb(160);
                    (kind.clone(), pixels, width, height)
                }
            };
            thumbs.push(made);
        }
        let (_, pixels, width, height) = thumbs.iter().find(|(known, ..)| known == kind).expect("made above");
        el().size(*width, *height).pixels(pixels).image_filter(ImageFilter::Nearest)
    }

    fn strip_of(&self, kind: &Kind, best: i32, light: bool, unix_ms: i64) -> Option<Rc<RefCell<Strip>>> {
        if let Some(strip) = self.strip.borrow().upgrade().filter(|strip| strip.borrow().kind == *kind) {
            return Some(strip);
        }
        let mut scene = scene_of(kind, best)?;
        scene.set_moment(Moment::at(unix_ms));
        scene.set_light(light);
        let strip = Strip { kind: kind.clone(), scene, pixels: Pixels::new(), last: None, relight_at: 0.0, light, still: false, focused: false };
        let strip = Rc::new(RefCell::new(strip));
        *self.strip.borrow_mut() = Rc::downgrade(&strip);
        Some(strip)
    }
}

impl Place for Banner {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let Some((kind, _)) = shown(app) else { return el() };
        if let Some(of) = mod_shown(app) {
            return mod_strip(app, of, cx);
        }
        let (colors, light) = (&app.look.theme.colors, app.look.theme.light);
        let Some(strip) = app.banner.strip_of(&kind, best_of(app), light, cx.unix_ms()) else { return Aquarium::view(app, cx) };
        let room = cx.window_width() - 2.0 * (sizes::GAP + sizes::BORDER);
        let (pixels, pixel) = {
            let mut strip = strip.borrow_mut();
            let pixel = strip.scene.pixel();
            let width = (room / pixel as f32).ceil().max(1.0) as i32;
            let resized = strip.scene.grid().width != width;
            if resized {
                strip.scene.resize(width);
            }
            if resized || strip.light != light {
                strip.light = light;
                strip.scene.set_light(light);
                strip.draw(0.0);
            }
            let (still, focused) = (cx.is_reduced_motion(), cx.window_focused());
            if (still, focused) != (strip.still, strip.focused)
                && let Some(wake) = &app.waker
            {
                wake();
            }
            (strip.still, strip.focused) = (still, focused);
            (strip.pixels.clone(), pixel as f32)
        };
        let (wide, high) = {
            let strip = strip.borrow();
            let grid = strip.scene.grid();
            (grid.width as f32 * pixel, grid.height as f32 * pixel)
        };
        let scene = el().size(wide, high).pixels(&pixels).image_filter(ImageFilter::Nearest);
        let inside = el().absolute(sizes::BORDER, sizes::BORDER).size(room, HEIGHT - 2.0 * sizes::BORDER).clip_rounded(sizes::RADIUS_LG - sizes::BORDER).child(scene);
        let body = el().key(KEY).w_full().h(HEIGHT).radius(sizes::RADIUS_LG).fill(colors.nav).border(sizes::BORDER, colors.border).cursor(Cursor::Pointer).child(inside);
        let body = if kind == Kind::Kite { played(body, &strip, app) } else { body.a11y_hidden() };
        let body = body.on_drag(move |_: &mut Snowkite, press: &mut Drag, tx: &mut Tx| {
            tx.live_only();
            let mut strip = strip.borrow_mut();
            if press.phase == Phase::Down && !strip.still {
                strip.scene.press(f64::from((press.x - sizes::BORDER) / pixel), f64::from((press.y - sizes::BORDER) / pixel));
                if strip.kind == Kind::Kite {
                    tx.focus(KEY, false);
                }
                tx.request_poll();
            }
        });
        body.on_pointer_move_local(|_: &mut Snowkite, _: PointerEvent, tx: &mut Tx| {
            tx.live_only();
            tx.request_poll();
        })
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        let Some(strip) = app.banner.strip.get_mut().upgrade() else { return false };
        let mut strip = strip.borrow_mut();
        if tx.input_waiting() || !strip.focused || strip.playing() {
            app.banner.touched = now;
        }
        let idle = now - app.banner.touched >= IDLE;
        if let Some(at) = strip.step(now, tx.unix_ms(), tx.window_visible(), idle) {
            tx.wake_at(at);
        }
        let best = strip.scene.game().map_or(0, |game| game.best);
        drop(strip);
        if best > best_of(app) {
            app.act(tx, |desk| desk.keep(BEST, best.into()));
        }
        false
    }
}

fn played(body: El, strip: &Rc<RefCell<Strip>>, app: &Snowkite) -> El {
    let name = t().settings.prefs.rows.aquarium.options.kite;
    let (typed, left) = (strip.clone(), strip.clone());
    let body = body.role("group").label(name).focusable(true).focus_ring(1.0, 0.0, app.look.theme.colors.text_muted);
    let body = body.on_key(move |_: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let mut strip = typed.borrow_mut();
        let Some(game) = strip.scene.game() else { return false };
        match &event.key {
            Key::Text(text) if text == " " => game.jump(),
            Key::Up => game.jump(),
            Key::Down => game.duck(),
            Key::Escape => tx.blur(),
            _ => return false,
        }
        tx.request_poll();
        true
    });
    body.on_focus_change(move |_: &mut Snowkite, focused: bool, tx: &mut Tx| {
        if !focused && let Some(game) = left.borrow_mut().scene.game() {
            game.pause();
            tx.request_poll();
        }
    })
}
