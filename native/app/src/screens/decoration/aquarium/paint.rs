//! One image of the aquarium, from the back to the front, then the light of the hour over it.

use super::palette::{self as p, BUBBLES, CRAB, SNAIL, WATER};
use super::scene::{Anemone, Blade, Plant, ROWS, Rosette, Scene, Stem, facing, round};
use super::sprites::{self, Grid, dither};

/// Kept from one image to the next: nothing is made anew for one.
#[derive(Default)]
pub struct Canvas {
    w: i32,
    pixels: Vec<u32>,
    /// the light of the rays in each column of a row
    lit: Vec<f32>,
    pub rgba: Vec<u8>,
    crab: Vec<Grid>,
    snail: Vec<Grid>,
    bubbles: Vec<Grid>,
}

impl Canvas {
    pub fn new(w: i32) -> Self {
        let size = (w * ROWS) as usize;
        let drawn = |sprites: &[p::Sprite]| sprites.iter().map(sprites::sprite).collect();
        Self { w, pixels: vec![0; size], lit: vec![0.0; w as usize], rgba: vec![0; size * 4], crab: drawn(&CRAB), snail: drawn(&SNAIL), bubbles: drawn(&BUBBLES) }
    }

    fn put(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && x < self.w && (0..ROWS).contains(&y) {
            self.pixels[(y * self.w + x) as usize] = color;
        }
    }

    /// Over all that is drawn so far.
    fn lay(&mut self, layer: &Grid) {
        for (pixel, color) in self.pixels.iter_mut().zip(&layer.pixels).filter(|(_, color)| **color != 0) {
            *pixel = *color;
        }
    }

    /// A drawing around its middle, as wide as it is `facing`, the other way round below 0.
    fn blit(&mut self, grid: &Grid, x: f64, y: f64, facing: f64) {
        let w = round(f64::from(grid.w) * facing.abs()).max(1);
        let (left, top) = (round(x - f64::from(w) / 2.0), round(y - f64::from(grid.h) / 2.0));
        for dx in 0..w {
            let from = (((f64::from(dx) + 0.5) / f64::from(w) * f64::from(grid.w)) as i32).min(grid.w - 1);
            let from = if facing < 0.0 { grid.w - 1 - from } else { from };
            for dy in 0..grid.h {
                let color = grid.get(from, dy);
                if color != 0 {
                    self.put(left + dx, top + dy, color);
                }
            }
        }
    }

    /// `t` is in seconds since the first image.
    pub fn draw(&mut self, scene: &Scene, t: f64) {
        self.water(scene, t);
        for dust in &scene.dust {
            let glint = 0.5 + 0.5 * (t * 0.8 + dust.phase * 3.0).sin();
            if glint > 0.35 {
                self.put(dust.x as i32, dust.y as i32, WATER[if glint > 0.8 { 11 } else { 9 }]);
            }
        }
        for fish in &scene.far_fish {
            let (x, y, dir) = (round(fish.x), round(fish.y + 0.6 * (t * 0.7 + fish.phase).sin()), fish.dir as i32);
            self.put(x, y, WATER[4]);
            self.put(x + dir, y, WATER[5]);
            if fish.big {
                self.put(x - dir, y, WATER[4]);
                self.put(x, y - 1, WATER[4]);
            } else {
                self.put(x - dir, y - i32::from((t * 4.0 + fish.phase).sin() > 0.0), WATER[4]);
            }
        }
        for blade in &scene.back {
            self.blade(blade, t);
        }
        self.lay(&scene.ground);
        self.fish(scene, t, false);
        for plant in &scene.plants {
            match plant {
                Plant::Blade(blade) => self.blade(blade, t),
                Plant::Stem(stem) => self.stem(stem, t),
                Plant::Rosette(rosette) => self.rosette(rosette, t),
            }
        }
        for school in &scene.schools {
            for one in &school.members {
                self.blit(&school.frames[beat(one.tail)], one.x, f64::from(round(one.y)), facing(one.dir, one.turn, one.from));
            }
        }
        self.fish(scene, t, true);
        self.lay(&scene.front);
        for anemone in &scene.anemones {
            self.anemone(anemone, t);
        }
        for blade in &scene.tufts {
            self.blade(blade, t);
        }
        self.crawlers(scene);
        let bubbles = std::mem::take(&mut self.bubbles);
        for bubble in &scene.bubbles {
            self.blit(&bubbles[bubble.size], f64::from(round(bubble.x + bubble.sway * bubble.phase.sin())), f64::from(round(bubble.y)), 1.0);
        }
        self.bubbles = bubbles;
        self.shade(scene);
        let shown = round(scene.sparks.len() as f64 * scene.light.plankton) as usize;
        for spark in &scene.sparks[..shown] {
            let glint = (t * spark.pace + spark.phase).sin();
            if glint > 0.2 {
                let bright = usize::from(glint > 0.55) + usize::from(glint > 0.85);
                self.put(spark.x.floor() as i32, spark.y.floor() as i32, p::PLANKTON[bright]);
            }
        }
        for (bytes, pixel) in self.rgba.as_chunks_mut::<4>().0.iter_mut().zip(&self.pixels) {
            *bytes = pixel.to_le_bytes();
        }
    }

    fn water(&mut self, scene: &Scene, t: f64) {
        let (w, light) = (self.w, &scene.light);
        for y in 0..ROWS {
            self.lit.fill(0.0);
            let deep = f64::from(y);
            let fall = 1.0 - 0.8 * (deep / f64::from(ROWS));
            for ray in &scene.rays {
                let strength = ray.strength * light.rays * (0.55 + 0.45 * (t * ray.pace + ray.phase).sin()) * fall;
                let middle = ray.x + deep * ray.slant + 2.5 * (t * 0.05 + ray.drift).sin();
                let half = ray.w / 2.0;
                let (from, to) = (((middle - half - 2.0).floor() as i32).max(0), ((middle + half + 2.0).ceil() as i32).min(w - 1));
                for x in from..=to {
                    let edge = ((half + 2.0 - (f64::from(x) + 0.5 - middle).abs()) / 3.0).clamp(0.0, 1.0);
                    let lit = &mut self.lit[x as usize];
                    *lit = (f64::from(*lit) + strength * edge * edge) as f32;
                }
            }
            for x in 0..w {
                let at = (y * w + x) as usize;
                let (far, lit) = (f64::from(scene.far[at]), f64::from(self.lit[x as usize]));
                let level = light.depth + if far >= 0.0 { far + lit * 0.5 } else { f64::from(6.2_f32) + lit };
                let shade = level.floor();
                let next = i32::from((level - shade - 0.38) / 0.24 > dither(x, y));
                self.pixels[at] = WATER[(shade as i32 + next).clamp(0, WATER.len() as i32 - 1) as usize];
            }
        }
    }

    fn fish(&mut self, scene: &Scene, t: f64, near: bool) {
        for fish in scene.fish.iter().filter(|fish| fish.near == near) {
            let y = f64::from(round(fish.y + 0.45 * (t * 1.1 + fish.phase).sin()));
            self.blit(&fish.frames[beat(fish.tail)], fish.x, y, facing(fish.dir, fish.turn, fish.from));
        }
    }

    fn crawlers(&mut self, scene: &Scene) {
        let (snails, crabs) = (std::mem::take(&mut self.snail), std::mem::take(&mut self.crab));
        let mut crawl = |grid: &Grid, x: f64, facing: f64| {
            let x = round(x);
            let sand = f64::from(scene.sand[x.clamp(0, scene.w - 1) as usize]);
            self.blit(grid, f64::from(x), sand - f64::from(grid.h) / 2.0 + 1.0, facing);
        };
        for snail in &scene.snails {
            crawl(&snails[(snail.age * 0.9) as usize & 1], snail.x, snail.dir);
        }
        for crab in &scene.crabs {
            let step = if crab.pause > 0.0 { 0 } else { crab.step as usize & 1 };
            crawl(&crabs[if crab.snap > 0.0 { 2 } else { step }], crab.x, 1.0);
        }
        (self.snail, self.crab) = (snails, crabs);
    }

    fn blade(&mut self, blade: &Blade, t: f64) {
        let mut last: Option<i32> = None;
        for k in 0..blade.h {
            let up = f64::from(k) / f64::from(blade.h);
            let off = blade.lean * up * up * f64::from(blade.h) + blade.sway * up.powf(1.6) * (t * blade.pace + blade.phase - up * 2.2).sin();
            let (x, y) = (round(blade.x + off), blade.y - k);
            let foot = up < 0.3;
            let lit = blade.ramp[if k >= blade.h - 2 {
                3
            } else if foot {
                1
            } else {
                2
            }];
            let dark = blade.ramp[if foot { 0 } else { 1 }];
            if let Some(last) = last {
                for between in last.min(x) + 1..last.max(x) {
                    self.put(between, y, dark);
                }
            }
            self.put(x, y, lit);
            if blade.wide && up < 0.82 {
                self.put(x + 1, y, dark);
            }
            last = Some(x);
        }
    }

    fn stem(&mut self, stem: &Stem, t: f64) {
        let h = f64::from(stem.h);
        let at = |k: i32| {
            let up = f64::from(k) / h;
            round(stem.x + stem.sway * up.powf(1.5) * (t * stem.pace + stem.phase - up * 2.0).sin())
        };
        let leaf = stem.leaf;
        for k in (2..stem.h - 1).filter(|k| (k + stem.later) % stem.every == 0) {
            let side = if k / stem.every % 2 == 1 { 1 } else { -1 };
            let len = round(3.2 * (std::f64::consts::PI * (f64::from(k) / h) * 0.9 + 0.3).sin()).max(2);
            for i in 1..=len {
                let (x, y) = (at(k) + side * i, stem.y - k - i / 2);
                self.put(x, y, leaf[if i == len { 2 } else { 1 }]);
                if i < len {
                    self.put(x, y + 1, leaf[0]);
                }
            }
        }
        for k in 0..stem.h {
            self.put(at(k), stem.y - k, if k >= stem.h - 1 { leaf[3] } else { stem.stem });
        }
        let (x, y) = (at(stem.h - 1), stem.y - stem.h);
        self.put(x - 1, y + 1, leaf[1]);
        self.put(x + 1, y + 1, leaf[1]);
        self.put(x, y, leaf[3]);
    }

    fn rosette(&mut self, rosette: &Rosette, t: f64) {
        let sway = (t * rosette.pace + rosette.phase).sin();
        let (g, c) = (p::GREEN, p::RED_PLANT);
        let [dark, middle, light, tip] = if rosette.red { [c[1], c[2], c[3], c[4]] } else { [g[3], g[5], g[6], g[7]] };
        for leaf in &rosette.leaves {
            let (mut x, mut y) = (rosette.x, f64::from(rosette.y));
            for k in 0..leaf.len {
                let along = f64::from(k) / f64::from(leaf.len);
                let angle = leaf.angle * 0.45 + leaf.curl * along * along * 1.1 + sway * 0.2 * along;
                x += angle.sin();
                y -= angle.cos();
                let (px, py) = (round(x), round(y));
                if along > 0.15 && along < 0.8 {
                    self.put(px + if leaf.angle < 0.0 { -1 } else { 1 }, py + 1, dark);
                }
                let color = if k >= leaf.len - 1 {
                    tip
                } else if along < 0.15 {
                    dark
                } else if along > 0.55 {
                    light
                } else {
                    middle
                };
                self.put(px, py, color);
            }
        }
    }

    fn anemone(&mut self, anemone: &Anemone, t: f64) {
        let Anemone { y, w, .. } = *anemone;
        let ramp = if anemone.orange { p::ANEMONE_ORANGE } else { p::ANEMONE_PINK };
        let left = anemone.x - w / 2;
        for i in 0..w {
            let edge = i == 0 || i == w - 1;
            self.put(left + i, y, ramp[0]);
            self.put(left + i, y - 1, ramp[if edge { 0 } else { 1 }]);
            if !edge {
                self.put(left + i, y - 2, ramp[if 2 * i < w { 2 } else { 1 }]);
            }
        }
        for i in 0..w + 2 {
            let spread = (f64::from(i) - f64::from(w + 1) / 2.0) * 0.25;
            let h = anemone.h - i32::from(i == 0 || i == w + 1) - i % 2;
            for k in 0..h {
                let up = f64::from(k + 1) / f64::from(h);
                let x = round(f64::from(left - 1 + i) + spread * f64::from(k) + 1.1 * up * (t * 1.1 + anemone.phase + f64::from(i) * 0.45).sin());
                let shade = if k == h - 1 {
                    4
                } else if 2 * k > h {
                    3
                } else {
                    2
                };
                self.put(x, y - 3 - k, ramp[shade]);
            }
        }
    }

    /// The light of the hour, whose glow comes from the surface.
    fn shade(&mut self, scene: &Scene) {
        let (tint, glow) = (scene.light.tint, scene.light.glow);
        for (y, row) in self.pixels.chunks_exact_mut(self.w as usize).enumerate() {
            let near = 1.0 - 0.7 * y as f64 / f64::from(ROWS - 1);
            for pixel in row {
                let rgb = pixel.to_le_bytes();
                let [r, g, b] = std::array::from_fn(|c| (f64::from(rgb[c]) * tint[c] + glow[c] * near) as u8);
                *pixel = u32::from_le_bytes([r, g, b, 255]);
            }
        }
    }
}

/// Which of its two drawings a tail is at: narrow every other beat.
fn beat(tail: f64) -> usize {
    1 - (tail as usize & 1)
}
