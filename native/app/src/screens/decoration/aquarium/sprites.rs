//! What is drawn once and laid in the water after: the creatures from their letters, the rocks and the corals.

use super::palette::{GREEN, Species, Sprite, ink};
use super::scene::{Random, TURN, round};

/// The order in which the shades of a dithered area turn into the next ones.
const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

pub fn dither(x: i32, y: i32) -> f64 {
    (f64::from(BAYER[((y & 3) << 2 | (x & 3)) as usize]) + 0.5) / 16.0
}

/// 1 when the shade after `level` is taken at this pixel.
pub fn next_shade(level: f64, x: i32, y: i32) -> i32 {
    i32::from(level % 1.0 > dither(x, y))
}

/// Pixels, 0 where there is none.
pub struct Grid {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u32>,
}

impl Grid {
    pub fn new(w: i32, h: i32) -> Self {
        Self { w, h, pixels: vec![0; (w * h) as usize] }
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| (y * self.w + x) as usize)
    }

    pub fn get(&self, x: i32, y: i32) -> u32 {
        self.at(x, y).map_or(0, |at| self.pixels[at])
    }

    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        if let Some(at) = self.at(x, y) {
            self.pixels[at] = color;
        }
    }

    /// Lays `other` over this one, its corner at `left`, `top`.
    pub fn stamp(&mut self, other: &Grid, left: i32, top: i32) {
        for y in 0..other.h {
            for x in 0..other.w {
                let color = other.get(x, y);
                if color != 0 {
                    self.set(left + x, top + y, color);
                }
            }
        }
    }

    /// A line around what is drawn; `open` at the bottom for what stands on the sand.
    fn outline(&mut self, color: u32, open: bool) {
        let mut marks = vec![];
        for y in 0..self.h {
            for x in 0..self.w {
                let beside = || self.get(x - 1, y) | self.get(x + 1, y) | self.get(x, y - 1) | if open { 0 } else { self.get(x, y + 1) };
                if self.get(x, y) == 0 && beside() != 0 {
                    marks.push((x, y));
                }
            }
        }
        for (x, y) in marks {
            self.set(x, y, color);
        }
    }
}

fn color_of(colors: &[(char, u32)], letter: char) -> u32 {
    colors.iter().find(|(known, _)| *known == letter).map_or(0, |(_, rgb)| ink(*rgb))
}

pub fn sprite(sprite: &Sprite) -> Grid {
    let mut grid = Grid::new(sprite.rows[0].len() as i32, sprite.rows.len() as i32);
    for (y, row) in sprite.rows.iter().enumerate() {
        for (x, letter) in row.chars().enumerate() {
            grid.set(x as i32, y as i32, color_of(sprite.colors, letter));
        }
    }
    grid
}

/// A fish with its tail spread, then narrow.
pub fn fish(species: &Species) -> [Grid; 2] {
    let Sprite { rows, colors } = species.sprite;
    let in_tail = |x: usize| rows.iter().enumerate().filter(|(_, row)| row.as_bytes()[x] != b'.').map(|(y, _)| y).collect::<Vec<_>>();
    [false, true].map(|narrow| {
        let mut grid = Grid::new(rows[0].len() as i32 + 2, rows.len() as i32 + 4);
        for (y, row) in rows.iter().enumerate() {
            for (x, letter) in row.chars().enumerate().filter(|(_, letter)| *letter != '.') {
                let folded = narrow && x < species.wag;
                if folded {
                    let tail = in_tail(x);
                    if tail.len() > 2 && (tail.first() == Some(&y) || tail.last() == Some(&y)) {
                        continue;
                    }
                }
                grid.set(x as i32 + 1 + i32::from(folded), y as i32 + 2, color_of(colors, letter));
            }
        }
        grid.outline(ink(species.outline), false);
        grid
    })
}

pub fn rock(random: &mut Random, w: i32, h: i32, ramp: &[u32; 6], moss: bool) -> Grid {
    let mut grid = Grid::new(w + 2, h + 3);
    let (half, height) = (f64::from(w) / 2.0, f64::from(h));
    let (first, second) = (random.next() * TURN, random.next() * TURN);
    let (power, tilt) = (2.0 + random.next() * 0.9, (random.next() - 0.5) * 0.5);
    let mut mask = Grid::new(grid.w, grid.h);
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = ((f64::from(x) + 0.5 - half) / half, (height - (f64::from(y) + 0.5)) / height);
            let angle = ny.atan2(nx);
            let radius = 1.0 + 0.09 * (angle * 3.0 + first).sin() + 0.06 * (angle * 7.0 + second).sin();
            if (nx + tilt * ny).abs().powf(power) + ny.powf(power) <= radius {
                mask.set(x + 1, y + 1, 1);
            }
        }
    }
    let inside = |x: i32, y: i32| mask.get(x, y) != 0;
    let across = |x: i32| (f64::from(x) - 0.5 - half) / half;
    for y in 0..grid.h {
        for x in 0..grid.w {
            if !inside(x, y) {
                continue;
            }
            let (nx, ny) = (across(x), (height - (f64::from(y) - 0.5)) / height);
            let level = (0.3 + 0.65 * ny - 0.35 * nx).clamp(0.0, 0.999) * 4.0;
            let mut shade = (level as i32 + 1 + next_shade(level, x, y)).clamp(1, 4);
            if random.next() < 0.05 {
                shade = (shade - 1).max(1);
            }
            if !inside(x, y - 1) && ny > 0.25 && nx < 0.5 {
                shade = 5;
            } else if !inside(x + 1, y) || !inside(x, y + 1) {
                shade = 1;
            }
            grid.set(x, y, ramp[shade as usize]);
        }
    }
    if moss {
        for x in 0..grid.w {
            let Some(y) = (0..grid.h).find(|y| inside(x, *y)) else { continue };
            if across(x).abs() < 0.7 && random.next() < 0.5 {
                grid.set(x, y, if random.next() < 0.5 { GREEN[6] } else { GREEN[5] });
                if inside(x, y + 1) && random.next() < 0.6 {
                    grid.set(x, y + 1, GREEN[3]);
                }
                if random.next() < 0.12 && y > 0 {
                    grid.set(x, y - 1, if random.next() < 0.5 { GREEN[7] } else { GREEN[5] });
                }
            }
        }
    }
    grid.outline(ramp[0], true);
    grid
}

/// A sponge: tubes side by side, the middle ones taller.
pub fn tubes(random: &mut Random, h: i32, ramp: &[u32; 5]) -> Grid {
    let count = 3 + random.below(3.0);
    let mut grid = Grid::new(count * 5 + 4, h + 3);
    let mut order: Vec<i32> = (0..count).collect();
    random.shuffle(&mut order);
    for tube in order {
        let x = 1 + tube * 4;
        let middle = 1.0 - (f64::from(tube) - f64::from(count - 1) / 2.0).abs() / f64::from(count);
        let height = round(f64::from(h) * (0.45 + 0.55 * middle) * (0.75 + random.next() * 0.35)).max(3);
        let top = h + 2 - height;
        for y in top..h + 2 {
            let low = y > h - 1;
            grid.set(x, y, ramp[if low { 2 } else { 3 }]);
            grid.set(x + 1, y, ramp[if low { 1 } else { 2 }]);
            grid.set(x + 2, y, ramp[1]);
        }
        for (across, shade) in [(0, 4), (1, 0), (2, 3)] {
            grid.set(x + across, top, ramp[shade]);
        }
        grid.set(x + 1, top + 1, ramp[1]);
        if random.next() < 0.5 {
            grid.set(x, top + 2 + random.below(f64::from((height - 3).max(1))), ramp[4]);
        }
    }
    grid.outline(ramp[0], true);
    grid
}

pub fn brain_coral(random: &mut Random, w: i32, h: i32, ramp: &[u32; 5]) -> Grid {
    let mut grid = Grid::new(w + 2, h + 2);
    let (half, height) = (f64::from(w) / 2.0, f64::from(h));
    let (tight, phase) = (0.9 + random.next() * 0.5, random.next() * 6.0);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (f64::from(x), f64::from(y));
            let (nx, ny) = ((fx + 0.5 - half) / half, (height - (fy + 0.5)) / height);
            if nx * nx + ny * ny > 1.0 {
                continue;
            }
            let level = (0.35 + 0.6 * ny - 0.3 * nx).clamp(0.0, 0.999) * 3.0;
            let mut shade = (level as i32 + 1 + next_shade(level, x, y)).clamp(1, 4);
            if (fx * tight + (fy * 1.3 + phase).sin() * 1.8).sin() > 0.72 {
                shade = (shade - 2).max(1);
            }
            grid.set(x + 1, y + 1, ramp[shade as usize]);
        }
    }
    grid.outline(ramp[0], true);
    grid
}
