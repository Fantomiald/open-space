//! The water, what grows and what swims in it, one image after the other: `src/command/aquarium.ts`, down to the order
//! in which chance is asked, so that both show the same aquarium.
//!
//! The page's code can draw one of any height, with a surface that fades. Only the strip is ever shown: this draws it alone.

use std::f64::consts::PI;
use std::rc::Rc;

use super::super::ground::daylight::Daylight;
use super::paint;
use super::palette::{self as p, Species};
use super::sprites::{self, Grid, next_shade};

/// Its height, in pixels of its own.
pub const ROWS: i32 = 19;
const H: f64 = ROWS as f64;
/// where the sand starts, a wave more or less
const SAND_AT: i32 = 16;
/// how high the water is
const WATER: f64 = SAND_AT as f64;
/// The sizes of the page's code are those of an aquarium of 40 rows.
const K: f64 = H / 40.0;
const SEED: u32 = 7;
/// A whole turn as the page writes it, two decimals and no more: another one moves every plant.
#[allow(clippy::approx_constant)]
pub const TURN: f64 = 6.28;

/// Half up, as JavaScript rounds.
pub fn round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

/// The same chances in the same order as the page.
pub struct Random(u32);

impl Random {
    /// From 0 to 1, 1 never reached.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    pub fn below(&mut self, count: f64) -> i32 {
        (self.next() * count) as i32
    }

    fn flip(&mut self) -> bool {
        self.next() < 0.5
    }

    /// -1 or 1.
    fn side(&mut self) -> f64 {
        if self.flip() { -1.0 } else { 1.0 }
    }

    /// `list.sort(() => R() - 0.5)`, as V8 sorts a short list: the run it starts with, then each one put in its place.
    pub fn shuffle<T>(&mut self, list: &mut [T]) {
        if list.len() < 2 {
            return;
        }
        let before = |random: &mut Self| random.next() - 0.5 < 0.0;
        let falling = before(self);
        let mut run = 2;
        while run < list.len() && before(self) == falling {
            run += 1;
        }
        if falling {
            list[..run].reverse();
        }
        for at in run..list.len() {
            let (mut low, mut high) = (0, at);
            while low < high {
                let middle = low + (high - low) / 2;
                if before(self) {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
            list[low..=at].rotate_right(1);
        }
    }
}

pub struct Ray {
    pub x: f64,
    pub w: f64,
    pub strength: f64,
    pub slant: f64,
    pub pace: f64,
    pub phase: f64,
    pub drift: f64,
}

pub struct Blade {
    pub x: f64,
    pub y: i32,
    pub h: i32,
    pub ramp: [u32; 4],
    pub wide: bool,
    pub lean: f64,
    pub sway: f64,
    pub pace: f64,
    pub phase: f64,
}

pub struct Stem {
    pub x: f64,
    pub y: i32,
    pub h: i32,
    pub stem: u32,
    pub leaf: [u32; 4],
    pub sway: f64,
    pub pace: f64,
    pub phase: f64,
    /// a leaf every so many pixels, the first one a pixel later or not
    pub every: i32,
    pub later: i32,
}

pub struct Leaf {
    pub angle: f64,
    pub curl: f64,
    pub len: i32,
}

pub struct Rosette {
    pub x: f64,
    pub y: i32,
    pub leaves: Vec<Leaf>,
    pub pace: f64,
    pub phase: f64,
    pub red: bool,
}

pub enum Plant {
    Blade(Blade),
    Stem(Stem),
    Rosette(Rosette),
}

#[derive(Clone, Copy)]
pub struct Anemone {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub phase: f64,
    pub orange: bool,
}

/// Where bubbles come from.
struct Source {
    x: f64,
    y: f64,
    next: f64,
    burst: i32,
}

pub struct Fish {
    pub frames: [Grid; 2],
    w: f64,
    pub x: f64,
    pub y: f64,
    pub dir: f64,
    speed: f64,
    /// how far it is in its turn, from 0 to 1, and which way it looked
    pub turn: Option<f64>,
    pub from: f64,
    pub near: bool,
    pub tail: f64,
    pub phase: f64,
    /// the depth it goes to, and for how long
    goal: f64,
    goal_for: f64,
    top: f64,
    bottom: f64,
    /// seconds of fright left
    fright: f64,
    /// where its anemone is
    home: Option<f64>,
}

impl Fish {
    fn turn_back(&mut self) {
        self.turn = Some(0.0);
        self.from = self.dir;
        self.dir = -self.dir;
    }
}

/// What a school follows, never drawn.
struct Lead {
    x: f64,
    y: f64,
    dir: f64,
    speed: f64,
    goal: f64,
    goal_for: f64,
    top: f64,
    bottom: f64,
    phase: f64,
    fright: f64,
}

pub struct Member {
    beside: [f64; 2],
    pub x: f64,
    pub y: f64,
    speed: f64,
    pub dir: f64,
    pub turn: Option<f64>,
    pub from: f64,
    pub tail: f64,
    eager: f64,
    phase: f64,
}

pub struct School {
    pub frames: Rc<[Grid; 2]>,
    lead: Lead,
    pub members: Vec<Member>,
}

pub struct FarFish {
    pub x: f64,
    pub y: f64,
    pub dir: f64,
    speed: f64,
    pub phase: f64,
    pub big: bool,
}

pub struct Crab {
    pub x: f64,
    dir: f64,
    walk: f64,
    pub pause: f64,
    pub step: f64,
    pub snap: f64,
    fright: f64,
}

pub struct Snail {
    pub x: f64,
    pub dir: f64,
    pub age: f64,
}

pub struct Bubble {
    pub x: f64,
    pub y: f64,
    pub size: usize,
    speed: f64,
    pub phase: f64,
    pub sway: f64,
}

pub struct Dust {
    pub x: f64,
    pub y: f64,
    speed: [f64; 2],
    pub phase: f64,
}

pub struct Spark {
    pub x: f64,
    pub y: f64,
    pub phase: f64,
    pub pace: f64,
}

pub struct Scene {
    pub w: i32,
    random: Random,
    pub light: Daylight,
    /// the height of the sand in each column
    pub sand: Vec<i32>,
    /// how lit the hills and the kelp at the back are, below 0 where there are none
    pub far: Vec<f32>,
    pub rays: Vec<Ray>,
    pub ground: Grid,
    pub front: Grid,
    pub back: Vec<Blade>,
    pub plants: Vec<Plant>,
    pub tufts: Vec<Blade>,
    pub anemones: Vec<Anemone>,
    sources: Vec<Source>,
    /// between two rocks
    openings: Vec<[f64; 2]>,
    pub fish: Vec<Fish>,
    pub schools: Vec<School>,
    pub far_fish: Vec<FarFish>,
    pub crabs: Vec<Crab>,
    pub snails: Vec<Snail>,
    pub bubbles: Vec<Bubble>,
    pub dust: Vec<Dust>,
    pub sparks: Vec<Spark>,
    canvas: paint::Canvas,
}

/// The seconds a click frightens for, and how fast the frightened swim.
const FRIGHT: f64 = 2.2;
const DART: f64 = 42.0;

/// Which way leads away from a click.
fn away(from: f64, at: f64) -> f64 {
    if from >= at { 1.0 } else { -1.0 }
}

/// How frightened, from 0 to 1. The page lets it end a little below 0, and its fish never quite swim as before.
fn panic(fright: f64) -> f64 {
    fright.clamp(0.0, 1.0)
}

/// Something every so many pixels, at least one.
fn one_in(w: f64, every: f64) -> i32 {
    round(w / every).max(1)
}

impl Scene {
    /// An aquarium `w` pixels of its own wide, already alive for two seconds.
    pub fn new(w: i32, light: Daylight) -> Self {
        let mut scene = Self {
            w,
            random: Random(SEED),
            light,
            sand: vec![],
            far: vec![-1.0; (w * ROWS) as usize],
            rays: vec![],
            ground: Grid::new(w, ROWS),
            front: Grid::new(w, ROWS),
            back: vec![],
            plants: vec![],
            tufts: vec![],
            anemones: vec![],
            sources: vec![],
            openings: vec![],
            fish: vec![],
            schools: vec![],
            far_fish: vec![],
            crabs: vec![],
            snails: vec![],
            bubbles: vec![],
            dust: vec![],
            sparks: vec![],
            canvas: paint::Canvas::new(w),
        };
        scene.lay_the_land();
        scene.lay_the_sand();
        scene.plant();
        scene.fill_with_life();
        for i in 0..60 {
            scene.live(f64::from(i) / 30.0, 1.0 / 30.0);
        }
        scene
    }

    pub fn set_light(&mut self, light: Daylight) {
        self.light = light;
    }

    /// The image `step` seconds after the last one, `clock` seconds after the first.
    pub fn frame(&mut self, clock: f64, step: f64) {
        self.live(clock, step);
        let mut canvas = std::mem::take(&mut self.canvas);
        canvas.draw(self, clock);
        self.canvas = canvas;
    }

    /// The last image: red, green, blue and opaque, row after row.
    pub fn rgba(&self) -> &[u8] {
        &self.canvas.rgba
    }

    fn column(&self, x: f64) -> i32 {
        self.sand[round(x).clamp(0, self.w - 1) as usize]
    }

    fn lay_the_land(&mut self) {
        let (w, width) = (self.w, f64::from(self.w));
        let r = &mut self.random;
        let [a, b, c] = [r.next() * 6.0, r.next() * 6.0, r.next() * 6.0];
        self.sand = (0..w).map(f64::from).map(|x| SAND_AT + round(0.9 * (x * 0.045 + a).sin() + 0.6 * (x * 0.12 + b).sin() + 0.5 * (x * 0.021 + c).sin())).collect();
        let (d, e) = (r.next() * 6.0, r.next() * 6.0);
        let hills: Vec<i32> = (0..w)
            .map(f64::from)
            .map(|x| {
                let height = (0.5 + 0.5 * (x * 0.017 + d).sin()) * (0.55 + 0.45 * (x * 0.049 + e).sin());
                round(WATER - H * 0.06 - H * 0.2 * height)
            })
            .collect();
        for (x, top) in (0..w).zip(&hills) {
            for y in *top..ROWS {
                self.far[(y * w + x) as usize] = (4.6 - (f64::from(y - top) * 0.25).min(1.0)) as f32;
            }
        }
        for _ in 0..round(width / 16.0) {
            let foot = r.below(width);
            let h = round(H * 0.25 + r.next() * (WATER - H * 0.25));
            let phase = r.next() * 6.0;
            let wide = r.next() < 0.4;
            for k in 0..h {
                let up = f64::from(k) / f64::from(h);
                let x = round(f64::from(foot) + 1.6 * (f64::from(k) * 0.17 + phase).sin() * up);
                let y = hills[foot as usize] - k + 2;
                if y < 0 || x < 0 || x >= w {
                    continue;
                }
                let level = 4.1 + 0.4 * up;
                self.far[(y * w + x) as usize] = level as f32;
                if wide && k < h - 2 && x + 1 < w {
                    self.far[(y * w + x + 1) as usize] = (level - 0.3) as f32;
                }
                if k > 3 && k % 4 == 0 {
                    let side = if k / 4 % 2 == 1 { 1 } else { -1 };
                    let leaf = x + side * if wide && side > 0 { 2 } else { 1 };
                    if y > 0 && leaf >= 0 && leaf < w {
                        self.far[((y - 1) * w + leaf) as usize] = level as f32;
                    }
                }
            }
        }
        let rays = round(width / 60.0).max(3);
        for i in 0..rays {
            self.rays.push(Ray {
                x: (f64::from(i) + r.next() * 0.8) * (width + H) / f64::from(rays) - H * 0.5,
                w: 4.0 + r.next() * 12.0,
                strength: 1.8 + r.next() * 2.0,
                slant: 0.42 + r.next() * 0.1,
                pace: 0.12 + r.next() * 0.22,
                phase: r.next() * TURN,
                drift: r.next() * TURN,
            });
        }
    }

    fn lay_the_sand(&mut self) {
        let width = f64::from(self.w);
        let r = &mut self.random;
        for (x, top) in (0..self.w).zip(&self.sand) {
            for y in *top..ROWS {
                let shade = match y - top {
                    0 if r.next() < 0.05 => 6,
                    0 => 5,
                    1 if (x + y) % 2 == 1 && r.flip() => 5,
                    1 => 4,
                    deep => {
                        let level = (4.2 - f64::from(deep - 1) * 0.75).clamp(0.0, 6.0);
                        let shade = (level as i32 + next_shade(level, x, y)).clamp(0, 6);
                        match r.next() {
                            grain if grain < 0.08 => (shade - 1).max(0),
                            grain if grain > 0.95 => (shade + 1).min(6),
                            _ => shade,
                        }
                    }
                };
                self.ground.set(x, y, p::SAND[shade as usize]);
            }
        }
        for _ in 0..round(width / 10.0) {
            let x = r.below(width);
            let ramp = [p::SLATE, p::STONE, p::STONE, p::PEBBLE][r.below(4.0) as usize];
            let y = self.sand[x as usize] + 1 + r.below(H - WATER);
            let big = r.next() < 0.4;
            let (lit, middle, dark) = (ramp[if big { 5 } else { 4 }], ramp[3], ramp[1]);
            let pixels = if big {
                vec![0, lit, middle, 0, lit, middle, middle, dark, 0, dark, dark, 0]
            } else if r.flip() {
                vec![lit, middle, middle, dark]
            } else {
                vec![lit, middle, dark]
            };
            let (w, h) = match pixels.len() {
                12 => (4, 3),
                4 => (2, 2),
                _ => (3, 1),
            };
            self.ground.stamp(&Grid { w, h, pixels }, x, y);
        }
        let shell = sprites::sprite(&p::SHELL);
        for _ in 0..one_in(width, 160.0) {
            let x = r.below(width - 4.0);
            self.ground.stamp(&shell, x, self.sand[x as usize] - 1);
        }
    }

    fn blade(&mut self, x: f64, h: i32, ramp: [u32; 4], wide: bool) -> Blade {
        let y = self.column(x) + 1;
        let r = &mut self.random;
        Blade { x, y, h, ramp, wide, lean: (r.next() - 0.5) * 0.25, sway: 0.8 + r.next() * 1.6, pace: 0.7 + r.next() * 0.5, phase: r.next() * TURN }
    }

    fn stem(&mut self, x: f64, h: i32, red: bool) {
        let y = self.column(x) + 1;
        let (g, c) = (p::GREEN, p::RED_PLANT);
        let (stem, leaf) = if red { (c[1], [c[2], c[3], c[3], c[4]]) } else { (g[2], [g[4], g[5], g[6], g[7]]) };
        let r = &mut self.random;
        self.plants.push(Plant::Stem(Stem {
            x,
            y,
            h,
            stem,
            leaf,
            sway: 0.6 + r.next() * 1.2,
            pace: 0.6 + r.next() * 0.4,
            phase: r.next() * TURN,
            every: if r.flip() { 2 } else { 3 },
            later: i32::from(!r.flip()),
        }));
    }

    fn rosette(&mut self, x: f64) {
        let y = self.column(x) + 1;
        let r = &mut self.random;
        let count = 4 + r.below(3.0);
        let mut leaves: Vec<Leaf> = (0..count)
            .map(|i| {
                let angle = (f64::from(i) / f64::from(count - 1) - 0.5) * 1.9 + (r.next() - 0.5) * 0.25;
                let curl = angle.signum() * (0.5 + r.next() * 0.5);
                Leaf { angle, curl, len: round(WATER * (0.4 + r.next() * 0.2) * (1.0 - angle.abs() * 0.3)) }
            })
            .collect();
        leaves.sort_by(|one, other| other.angle.abs().total_cmp(&one.angle.abs()));
        self.plants.push(Plant::Rosette(Rosette { x, y, leaves, pace: 0.6 + r.next() * 0.3, phase: r.next() * TURN, red: r.next() < 0.15 }));
    }

    fn tuft(&mut self, x: f64) {
        let count = 3 + self.random.below(4.0);
        let tallest = f64::from(round((3.0 + self.random.next() * 4.0) * K).max(3));
        for i in 0..count {
            let off = f64::from(i) - f64::from(count - 1) / 2.0;
            let y = self.column(x + off) + 1;
            let r = &mut self.random;
            self.tufts.push(Blade {
                x: x + off,
                y,
                h: round(tallest * (1.0 - off.abs() / f64::from(count)) + r.next()).max(2),
                ramp: [p::GREEN[3], p::GREEN[4], p::GREEN[6], p::GREEN[7]],
                wide: false,
                lean: off * 0.18,
                sway: 0.4 + r.next() * 0.4,
                pace: 0.9 + r.next() * 0.4,
                phase: r.next() * TURN,
            });
        }
    }

    /// Rocks from one side to the other, each with what grows around it, then grass on the sand between them.
    fn plant(&mut self) {
        let width = f64::from(self.w);
        let mut x = 14.0 + self.random.next() * 26.0;
        let mut last = 0.0;
        while x < width - 6.0 {
            self.openings.push([last, x - 16.0]);
            last = self.garden(x);
            x += 60.0 + self.random.next() * 70.0;
        }
        self.openings.push([last, width]);
        for [from, to] in self.openings.clone() {
            let mut x = from + 6.0;
            while x < to - 6.0 {
                if self.random.next() < 0.55 {
                    self.tuft(x);
                }
                x += 10.0 + self.random.next() * 22.0;
            }
        }
    }

    /// A rock and what grows around it. Where the sand starts again.
    fn garden(&mut self, x: f64) -> f64 {
        macro_rules! r {
            () => {
                self.random.next()
            };
        }
        let kind = r!();
        for _ in 0..3 + self.random.below(5.0) {
            let (at, h, wide) = (x - 14.0 + r!() * 28.0, round(WATER * (0.45 + r!() * 0.35)), self.random.flip());
            let blade = self.blade(at, h, p::DEEP_GREEN, wide);
            self.back.push(blade);
        }
        let (w, h) = (round((14.0 + r!() * 16.0) * K.sqrt()), round((6.0 + r!() * 5.0) * K));
        let half = f64::from(w) / 2.0;
        let middle = round(x + (r!() - 0.5) * 10.0);
        let ramp = if r!() < 0.6 { p::SLATE } else { p::STONE };
        let moss = r!() < 0.6;
        let rock = sprites::rock(&mut self.random, w, h, &ramp, moss);
        let top = self.column(f64::from(middle)) - rock.h + 3;
        self.ground.stamp(&rock, middle - rock.w / 2, top);
        if r!() < 0.45 {
            let x = middle + round((r!() - 0.5) * f64::from(w) * 0.4);
            self.sources.push(Source { x: f64::from(x), y: f64::from(top + 1), next: r!() * 2.0, burst: 0 });
        }
        for _ in 0..1 + self.random.below(3.0) {
            let at = x + self.random.side() * (half + 2.0 + r!() * 8.0);
            let (h, red) = (round(WATER * (0.35 + r!() * 0.35)), r!() < 0.25);
            self.stem(at, h, red);
        }
        if r!() < 0.55 {
            let at = x + self.random.side() * (half + 4.0 + r!() * 10.0);
            self.rosette(at);
        }
        if self.random.flip() {
            // the page asks chance again how many before each
            let mut i = 0;
            while i < 2 + self.random.below(3.0) {
                let (at, h) = (x + (r!() - 0.5) * 24.0, round(WATER * (0.4 + r!() * 0.3)));
                let blade = self.blade(at, h, [p::GREEN[2], p::GREEN[3], p::GREEN[5], p::GREEN[6]], true);
                self.plants.push(Plant::Blade(blade));
                i += 1;
            }
        }
        if kind < 0.2 {
            let h = round((6.0 + r!() * 4.0) * K);
            let ramp = if self.random.flip() {
                p::SPONGE_PURPLE
            } else if self.random.flip() {
                p::CORAL_SUN
            } else {
                p::CORAL_RED
            };
            let coral = sprites::tubes(&mut self.random, h, &ramp);
            let at = round(x + self.random.side() * (half + r!() * 6.0));
            self.stand(&coral, at, 2);
        } else if kind < 0.6 {
            let at = round(x + self.random.side() * (half + 3.0 + r!() * 6.0));
            let y = self.column(f64::from(at)) + 1;
            self.anemones.push(Anemone { x: at, y, w: 6 + self.random.below(3.0), h: round((4.0 + r!() * 2.0) * K), phase: r!() * 6.0, orange: r!() < 0.4 });
        } else if kind < 0.8 {
            let (w, h) = (round(7.0 + r!() * 5.0), round((3.0 + r!() * 2.0) * K));
            let brain = sprites::brain_coral(&mut self.random, w, h, &p::BRAIN);
            let at = round(x + self.random.side() * (half + r!() * 4.0));
            self.stand(&brain, at, 2);
        }
        if self.random.flip() {
            let (small_w, small_h) = (round(5.0 + r!() * 5.0), round((2.0 + r!() * 3.0) * K));
            let ramp = if self.random.flip() { p::STONE } else { p::SLATE };
            let small = sprites::rock(&mut self.random, small_w, small_h, &ramp, false);
            let at = round(x + (r!() - 0.5) * f64::from(w + 10));
            self.stand(&small, at, 3);
        }
        let mut i = 0;
        while i < 1 + self.random.below(3.0) {
            let at = x + (r!() - 0.5) * f64::from(w + 16);
            self.tuft(at);
            i += 1;
        }
        x + half + 12.0
    }

    /// Puts something in front, its foot `sunk` in the sand.
    fn stand(&mut self, what: &Grid, x: i32, sunk: i32) {
        let top = self.column(f64::from(x)) - what.h + sunk;
        self.front.stamp(what, x - what.w / 2, top);
    }

    fn fill_with_life(&mut self) {
        let width = f64::from(self.w);
        let scale = width / 720.0;
        for (species, count) in [(&p::CLOWN, 1.0), (&p::TANG, 1.0), (&p::GOLD, 1.0), (&p::BARB, 2.0)] {
            for _ in 0..round(count * scale).max(1) {
                self.add_fish(species, None);
            }
        }
        if !self.anemones.is_empty() {
            let mut homes = self.anemones.clone();
            self.random.shuffle(&mut homes);
            for home in homes.iter().take(round(scale).max(1) as usize) {
                self.add_fish(&p::CLOWN, Some(home));
            }
        }
        for _ in 0..round(scale).max(1) {
            self.add_school();
        }
        let r = &mut self.random;
        for _ in 0..round(1.5 * scale).max(1) {
            let count = 4 + r.below(5.0);
            let (x, y) = (r.next() * width, 2.0 + r.next() * (WATER * 0.5));
            let (dir, speed) = (r.side(), 1.5 + r.next() * 1.5);
            for _ in 0..count {
                self.far_fish.push(FarFish { x: x + (r.next() - 0.5) * 30.0, y: y + (r.next() - 0.5) * 6.0, dir, speed, phase: r.next() * 6.0, big: r.next() < 0.4 });
            }
        }
        for _ in 0..one_in(width, 560.0) {
            let [from, to] = self.openings[r.below(self.openings.len() as f64) as usize];
            let x = (from + r.next() * (to - from).max(1.0)).clamp(8.0, width - 8.0);
            self.crabs.push(Crab { x, dir: r.side(), walk: 0.0, pause: 1.0 + r.next() * 3.0, step: 0.0, snap: 0.0, fright: 0.0 });
        }
        for _ in 0..one_in(width, 420.0) {
            self.snails.push(Snail { x: 10.0 + r.next() * (width - 20.0), dir: r.side(), age: r.next() * 5.0 });
        }
        for _ in 0..round(width / 24.0) {
            self.dust.push(Dust { x: r.next() * width, y: r.next() * WATER, speed: [(r.next() - 0.5) * 0.6, 0.2 + r.next() * 0.4], phase: r.next() * 6.0 });
        }
        for _ in 0..round(width / 12.0) {
            self.sparks.push(Spark { x: r.next() * width, y: 1.0 + r.next() * (WATER - 1.0), phase: r.next() * TURN, pace: 0.4 + r.next() * 0.8 });
        }
    }

    fn add_fish(&mut self, species: &Species, home: Option<&Anemone>) {
        let frames = sprites::fish(species);
        let half = f64::from(frames[0].h) / 2.0;
        let (mut top, mut bottom) = (half + 2.0, WATER - 3.0 - half);
        let r = &mut self.random;
        let mut fish = Fish {
            w: f64::from(frames[0].w),
            frames,
            x: home.map_or_else(|| r.next() * f64::from(self.w), |home| f64::from(home.x)),
            y: top + r.next() * (bottom - top),
            dir: r.side(),
            speed: species.speed * (0.8 + r.next() * 0.4),
            turn: None,
            from: 1.0,
            near: r.next() >= 0.45,
            tail: r.next() * 4.0,
            phase: r.next() * TURN,
            goal: 0.0,
            goal_for: 0.0,
            top,
            bottom,
            fright: 0.0,
            home: home.map(|home| f64::from(home.x)),
        };
        if let Some(home) = home {
            let above = f64::from(home.y - home.h);
            (top, bottom) = (top.max(above - 10.0), bottom.min(above - half));
            (fish.near, fish.speed, fish.top, fish.bottom, fish.y) = (true, 2.2, top, bottom, bottom);
        }
        fish.goal = fish.y;
        self.fish.push(fish);
    }

    fn add_school(&mut self) {
        let r = &mut self.random;
        let count = 6 + r.below(3.0);
        let (top, bottom) = (3.0, WATER - 8.0);
        let lead = Lead {
            x: r.next() * f64::from(self.w),
            y: top + r.next() * (bottom - top),
            dir: r.side(),
            speed: p::NEON.speed,
            goal: 0.0,
            goal_for: 0.0,
            top,
            bottom,
            phase: r.next() * 6.0,
            fright: 0.0,
        };
        let members = (0..count)
            .map(|i| {
                let (row, rank) = (i / 3, i % 3);
                Member {
                    beside: [
                        f64::from(-rank * 11) - r.next() * 5.0 - f64::from(row * 6),
                        f64::from((rank - 1) * 5) + (r.next() - 0.5) * 2.0 + if row % 2 == 1 { 2.0 } else { 0.0 },
                    ],
                    x: lead.x,
                    y: lead.y,
                    speed: 0.0,
                    dir: lead.dir,
                    turn: None,
                    from: lead.dir,
                    tail: r.next() * 4.0,
                    eager: 0.8 + r.next() * 0.8,
                    phase: r.next() * 6.0,
                }
            })
            .collect();
        self.schools.push(School { frames: Rc::new(sprites::fish(&p::NEON)), lead, members });
    }

    /// A click at this pixel: bubbles there, and everyone flees it.
    pub fn poke(&mut self, x: f64, y: f64) {
        let width = f64::from(self.w);
        let r = &mut self.random;
        let reach = |from: f64| (1.0 - (from - x).abs() / (width * 0.7)).clamp(0.4, 1.0);
        for fish in &mut self.fish {
            if fish.home.is_some() {
                (fish.goal, fish.goal_for, fish.fright) = (fish.bottom, 3.0, FRIGHT * 0.6);
                continue;
            }
            let side = away(fish.x, x);
            if fish.dir != side {
                if fish.turn.is_none() {
                    fish.turn_back();
                } else {
                    fish.dir = side;
                }
            }
            fish.fright = FRIGHT * reach(fish.x);
            fish.goal = (fish.y + away(fish.y, y) * (3.0 + r.next() * 4.0)).clamp(fish.top, fish.bottom);
            fish.goal_for = 2.5;
        }
        for School { lead, members, .. } in &mut self.schools {
            lead.dir = away(lead.x, x);
            lead.fright = FRIGHT * reach(lead.x);
            lead.goal = (lead.y + away(lead.y, y) * 5.0).clamp(lead.top, lead.bottom);
            lead.goal_for = 2.5;
            for member in members {
                member.speed += away(member.x, x) * (10.0 + r.next() * 10.0);
                member.y += away(member.y, y) * r.next() * 2.0;
            }
        }
        for crab in self.crabs.iter_mut().filter(|crab| (crab.x - x).abs() <= width * 0.3) {
            (crab.dir, crab.pause, crab.walk, crab.snap, crab.fright) = (away(crab.x, x), 0.0, 1.0 + r.next(), 0.0, 1.2);
        }
        for _ in 0..18 {
            let size = size_of(r.next(), [0.2, 0.45, 0.75]);
            self.bubbles.push(Bubble {
                x: x + (r.next() - 0.5) * 10.0,
                y: y + r.next() * 4.0,
                size,
                speed: 6.0 + r.next() * 14.0,
                phase: r.next() * 6.0,
                sway: 0.5 + r.next() * 1.2,
            });
        }
    }

    /// Everything moves for `dt` seconds.
    fn live(&mut self, t: f64, dt: f64) {
        let width = f64::from(self.w);
        let r = &mut self.random;
        let active = self.light.activity;
        let rest = 1.0 - active;
        for fish in &mut self.fish {
            let panic = panic(fish.fright);
            fish.fright -= dt;
            let speed = fish.speed * active * (0.6 + 0.4 * (t * 0.21 + fish.phase).sin()) * (1.0 - panic) + (DART + fish.speed * 2.0) * panic;
            fish.turn = fish.turn.map(|turn| turn + dt / if panic > 0.0 { 0.18 } else { 0.55 }).filter(|turn| *turn < 1.0);
            fish.x += fish.dir * speed * if fish.turn.is_some() { 0.3 } else { 1.0 } * dt;
            fish.tail += dt * (1.6 + speed * 0.45);
            if fish.turn.is_none() {
                let ahead = |left: f64, right: f64| if fish.dir > 0.0 { fish.x > right } else { fish.x < left };
                let turns = if let Some(home) = fish.home {
                    ahead(home - 9.0, home + 9.0)
                } else if panic > 0.0 {
                    ahead(-fish.w, width + fish.w)
                } else {
                    ahead(-fish.w, width + fish.w) || ahead(fish.w, width - fish.w) && r.next() < dt * 0.6 || r.next() < dt / 28.0
                };
                if turns {
                    fish.turn_back();
                }
            }
            fish.goal_for -= dt;
            if fish.goal_for <= 0.0 {
                fish.goal = fish.top + (rest * 0.6 + r.next() * (1.0 - rest * 0.6)) * (fish.bottom - fish.top);
                fish.goal_for = 4.0 + r.next() * 9.0;
            }
            fish.y += (fish.goal - fish.y).clamp(-1.0, 1.0) * 0.9 * (0.5 + 0.5 * active + 4.0 * panic) * dt;
        }
        for School { lead, members, .. } in &mut self.schools {
            let panic = panic(lead.fright);
            lead.fright -= dt;
            lead.x += lead.dir * (lead.speed * active * (0.75 + 0.25 * (t * 0.3 + lead.phase).sin()) * (1.0 - panic) + DART * panic) * dt;
            let out = if lead.dir > 0.0 { lead.x > width + 14.0 } else { lead.x < -14.0 };
            if out || panic <= 0.0 && r.next() < dt / 22.0 {
                lead.dir = -lead.dir;
            }
            lead.goal_for -= dt;
            if lead.goal_for <= 0.0 {
                lead.goal = lead.top + r.next() * (lead.bottom - lead.top);
                lead.goal_for = 3.0 + r.next() * 6.0;
            }
            lead.y += (lead.goal - lead.y).clamp(-1.0, 1.0) * 2.0 * dt;
            for member in members {
                let x = lead.x + member.beside[0] * lead.dir;
                let y = lead.y + member.beside[1] + 0.8 * (t * 0.9 + member.phase).sin();
                let fastest = 11.0 + 30.0 * panic;
                let speed = ((x - member.x) * member.eager).clamp(-fastest, fastest);
                member.speed += (speed - member.speed) * (dt * 2.5).min(1.0);
                member.x += member.speed * dt;
                member.y += ((y - member.y) * 1.2).clamp(-3.0, 3.0) * dt;
                member.tail += dt * (2.5 + member.speed.abs() * 0.4);
                if let Some(turn) = member.turn {
                    member.turn = Some(turn + dt / 0.4).filter(|turn| *turn < 1.0);
                } else if member.speed.abs() > 1.2 && member.speed.signum() != member.dir {
                    (member.turn, member.from, member.dir) = (Some(0.0), member.dir, -member.dir);
                }
            }
        }
        for fish in &mut self.far_fish {
            fish.x += fish.dir * fish.speed * active * dt;
            if fish.x > width + 20.0 {
                fish.x = -20.0;
            }
            if fish.x < -20.0 {
                fish.x = width + 20.0;
            }
        }
        for crab in &mut self.crabs {
            crab.live(dt, rest, width, r);
        }
        for snail in &mut self.snails {
            snail.age += dt;
            snail.x += snail.dir * 0.45 * dt;
            if snail.x < 6.0 || snail.x > width - 6.0 || r.next() < dt / 90.0 {
                snail.dir = -snail.dir;
            }
        }
        for source in &mut self.sources {
            source.next -= dt;
            if source.next <= 0.0 {
                let size = size_of(r.next(), [0.4, 0.75, 0.95]);
                self.bubbles.push(Bubble {
                    x: source.x + (r.next() - 0.5) * 2.0,
                    y: source.y,
                    size,
                    speed: 7.0 + r.next() * 5.0,
                    phase: r.next() * 6.0,
                    sway: 0.4 + r.next() * 0.6,
                });
                if source.burst > 0 {
                    source.burst -= 1;
                    source.next = 0.18 + r.next() * 0.2;
                } else {
                    source.next = 1.2 + r.next() * 3.5;
                    if r.next() < 0.3 {
                        source.burst = 2 + r.below(4.0);
                    }
                }
            }
        }
        for bubble in &mut self.bubbles {
            bubble.y -= bubble.speed * dt * (1.0 + bubble.size as f64 * 0.12);
            bubble.phase += dt * 3.0;
        }
        self.bubbles.retain(|bubble| bubble.y > 0.0);
        for dust in &mut self.dust {
            dust.x += (dust.speed[0] + 0.3 * (t * 0.4 + dust.phase).sin()) * dt;
            dust.y += dust.speed[1] * dt;
            if dust.y > WATER {
                (dust.y, dust.x) = (0.0, r.next() * width);
            }
            dust.x = dust.x.rem_euclid(width);
        }
        for spark in &mut self.sparks {
            spark.x += 0.3 * (t * 0.2 + spark.phase).sin() * dt;
            spark.y += 0.25 * (t * 0.13 + spark.phase * 2.0).sin() * dt;
        }
    }
}

/// Which of the four bubbles.
fn size_of(chance: f64, steps: [f64; 3]) -> usize {
    steps.iter().take_while(|step| chance >= **step).count()
}

impl Crab {
    fn live(&mut self, dt: f64, rest: f64, width: f64, r: &mut Random) {
        if self.pause > 0.0 {
            self.pause -= dt * (1.0 + rest);
            if self.snap > 0.0 {
                self.snap -= dt;
            } else if r.next() < dt * 0.25 {
                self.snap = 0.35;
            }
            if self.pause <= 0.0 {
                self.walk = 1.0 + r.next() * 2.5;
                if r.flip() {
                    self.dir = -self.dir;
                }
            }
            return;
        }
        self.walk -= dt;
        self.fright -= dt;
        let rush = if self.fright > 0.0 { 3.0 } else { 1.0 };
        self.x += self.dir * 4.0 * rush * dt;
        self.step += dt * 6.0 * rush;
        if self.x < 8.0 || self.x > width - 8.0 {
            self.dir = -self.dir;
            self.x = self.x.clamp(8.0, width - 8.0);
        }
        if self.walk <= 0.0 {
            self.pause = 2.0 + r.next() * 5.0;
        }
    }
}

/// How wide a creature shows, from its whole width to none and back the other way round, as it turns.
pub fn facing(dir: f64, turn: Option<f64>, from: f64) -> f64 {
    turn.map_or(dir, |turn| from * (PI * turn).cos())
}
