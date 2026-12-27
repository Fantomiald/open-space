use std::f64::consts::PI;

use super::grid::{Dice, Grid, hash, mix, round, wrap};
use super::{Moment, Scene};

const ROWS: i32 = 19;
const BASE: i32 = 14;
const SPAN: i32 = 62;
const CAR: i32 = 46;
const CARS: i32 = 3;
const NOSE: i32 = 24;
const CRUISE: f64 = 48.0;
const HURRY: f64 = 120.0;
const TOTAL: f64 = 9000.0;
const STATION: f64 = 3700.0;
const TUNNEL: f64 = 5650.0;
const BRIDGE: (f64, f64) = (4920.0, 5260.0);

type Tones = [u32; 3];

struct SeasonLook {
    leaf: Tones,
    pine: Tones,
    grass: Tones,
    flake: Option<u32>,
    hill: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    fn of(month: u32) -> Self {
        match month {
            3..=5 => Self::Spring,
            6..=8 => Self::Summer,
            9..=11 => Self::Autumn,
            _ => Self::Winter,
        }
    }

    fn look(self) -> SeasonLook {
        match self {
            Self::Spring => SeasonLook {
                leaf: [0xd77bba, 0xf4a6cf, 0xffd3e6],
                pine: [0x37946e, 0x4fae72, 0x99e550],
                grass: [0x37946e, 0x6abe30, 0x99e550],
                flake: Some(0xffc2dd),
                hill: 0x4b8f74,
            },
            Self::Summer => {
                SeasonLook { leaf: [0x37946e, 0x6abe30, 0x99e550], pine: [0x2b6b52, 0x37946e, 0x6abe30], grass: [0x37946e, 0x6abe30, 0x99e550], flake: None, hill: 0x3f7f6c }
            }
            Self::Autumn => SeasonLook {
                leaf: [0xac3232, 0xdf7126, 0xfbb236],
                pine: [0x4b692f, 0x6b8a3a, 0xa8a83e],
                grass: [0x8f7a3b, 0xb99a45, 0xdcc25c],
                flake: Some(0xf0883a),
                hill: 0x8a6a4a,
            },
            Self::Winter => SeasonLook {
                leaf: [0x9badb7, 0xcbdbfc, 0xffffff],
                pine: [0x3f6f73, 0x7fa3ad, 0xffffff],
                grass: [0xa9bfd4, 0xcbdbfc, 0xffffff],
                flake: Some(0xffffff),
                hill: 0x8fa9bd,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Land {
    Fields,
    Forest,
    Town,
    Mountain,
    Sea,
    City,
}

const LANDS: [(Land, f64); 6] = [(Land::Fields, 1500.0), (Land::Forest, 1300.0), (Land::Town, 1700.0), (Land::Mountain, 1500.0), (Land::Sea, 1500.0), (Land::City, 1500.0)];

fn land_at(place: f64) -> Land {
    let mut left = wrap(place, TOTAL);
    for (land, long) in LANDS {
        if left < long {
            return land;
        }
        left -= long;
    }
    Land::Fields
}

const SKIES: [(f64, u32, u32); 10] = [
    (0.0, 0x12142e, 0x222a55),
    (4.5, 0x1b1c42, 0x3f3f74),
    (6.0, 0x5b6ee1, 0xf0a07a),
    (8.0, 0x4fb7e0, 0xa9e4ee),
    (12.0, 0x5fcde4, 0x9fe3ee),
    (16.5, 0x5fb8e4, 0xcfe6e0),
    (18.3, 0x76428a, 0xf28a4b),
    (19.6, 0x2b2857, 0xa04d78),
    (21.0, 0x141633, 0x2a3060),
    (24.01, 0x12142e, 0x222a55),
];
const HUES: [u32; 6] = [0xd95763, 0x5b6ee1, 0xfbb236, 0x37946e, 0x76428a, 0xe8dcc8];
const HAIR: [u32; 4] = [0x222034, 0x663931, 0x8f563b, 0x595652];
const GOODS: [(i32, u32); 9] = [(2, 0xd95763), (4, 0x6abe30), (6, 0xfbb236), (8, 0x5b6ee1), (10, 0xd95763), (22, 0xfbb236), (24, 0xd95763), (27, 0x6abe30), (29, 0x5b6ee1)];

#[derive(Clone, Copy)]
struct Light {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    color: u32,
    alpha: f64,
}

struct Person {
    at: f64,
    wait: f64,
    hair: u32,
    coat: u32,
    bag: bool,
    gone: bool,
}

struct Bird {
    x: f64,
    y: f64,
    speed: f64,
    up: f64,
    beat: f64,
}

struct Flake {
    x: f64,
    y: f64,
    fall: f64,
    beat: f64,
}

struct Note {
    x: f64,
    y: f64,
    left: f64,
}

struct Roll(i32);

impl Roll {
    fn new(seed: i32) -> Self {
        Self(seed.wrapping_mul(31).wrapping_add(7))
    }

    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(1);
        hash(self.0 - 1)
    }

    fn upto(&mut self, count: i32) -> i32 {
        (self.next() * f64::from(count)) as i32
    }
}

#[derive(Clone, Copy)]
enum Layer {
    Shown,
    Behind,
    Before,
}

pub struct Train {
    layers: [Grid; 3],
    pen: Layer,
    dice: Dice,
    width: i32,
    clock: f64,
    hour: f64,
    season: Season,
    far: f64,
    speed: f64,
    boost: f64,
    stop: f64,
    served: f64,
    trip: i32,
    lights: Vec<Light>,
    people: Vec<Person>,
    birds: Vec<Bird>,
    flakes: Vec<Flake>,
    notes: Vec<Note>,
}

impl Scene for Train {
    fn pixel(&self) -> i32 {
        2
    }

    fn grid(&self) -> &Grid {
        &self.layers[0]
    }

    fn resize(&mut self, width: i32) {
        self.width = width;
        for layer in &mut self.layers {
            layer.resize(width);
        }
        self.flakes.clear();
    }

    fn set_moment(&mut self, moment: Moment) {
        self.hour = moment.hour;
        self.season = Season::of(moment.month);
    }

    fn press(&mut self, _: f64, _: f64) {
        if self.stop > 0.0 {
            return;
        }
        self.boost = 2.6;
        let x = self.front() - 12;
        for at in 0..3 {
            self.notes.push(Note { x: f64::from(x + at * 6), y: f64::from(4 - (at % 2) * 2), left: 1.0 + f64::from(at) * 0.25 });
        }
        for bird in &mut self.birds {
            bird.up = self.dice.span(5.0, 11.0);
            bird.speed = 34.0;
        }
    }

    fn frame(&mut self, step: f64) {
        self.clock += step;
        if step > 0.0 {
            self.advance(step);
        }
        let (hour, dark, front) = (self.hour, self.night(), self.front());
        let dusk = if hour > 16.8 && hour < 19.5 {
            1.0 - (hour - 18.2).abs() / 1.4
        } else if hour > 5.0 && hour < 7.5 {
            1.0 - (hour - 6.2).abs() / 1.3
        } else {
            0.0
        };
        self.sky(dark);
        self.pen = Layer::Behind;
        self.layers[1].clear();
        self.lights.clear();
        self.country(dark);
        self.track(dark);
        self.train(front, dark);
        self.shade(dusk, dark);
        self.pen = Layer::Shown;
        for at in 0..self.birds.len() {
            let Bird { x, y, beat, .. } = self.birds[at];
            let flap = ((self.clock * 6.0 + beat).floor() % 2.0).abs();
            self.dot(x, y, 1, 1, 0x222034);
            self.dot(x - 1.0, y - flap, 1, 1, 0x222034);
            self.dot(x + 1.0, y - flap, 1, 1, 0x222034);
        }
        let [shown, behind, _] = &mut self.layers;
        shown.lay(behind);
        self.shine();
        self.pen = Layer::Before;
        self.layers[2].clear();
        self.scenery(dark);
        self.shade(dusk, dark);
        self.pen = Layer::Shown;
        let [shown, _, before] = &mut self.layers;
        shown.lay(before);
        self.shine();
        if let Some(color) = self.season.look().flake {
            for at in 0..self.flakes.len() {
                let Flake { x, y, beat, .. } = self.flakes[at];
                self.dot(x + (self.clock * 2.0 + beat).sin() * 1.5, y, 1, 1, color);
            }
        }
        if self.boost > 0.4 {
            let width = f64::from(self.width);
            for at in 0..9 {
                self.tint(wrap(hash(at) * width - self.clock * 420.0, width), 2.0 + (hash(at + 20) * 13.0).floor(), 9, 1, 0xffffff, 0.35);
            }
        }
        for at in 0..self.notes.len() {
            let Note { x, y, left } = self.notes[at];
            let alpha = (left * 2.0).min(1.0);
            self.tint(x, y, 2, 2, 0xffffff, alpha);
            self.tint(x + 1.0, y - 3.0, 1, 3, 0xffffff, alpha);
            self.tint(x + 2.0, y - 3.0, 2, 1, 0xffffff, alpha);
        }
    }
}

impl Train {
    pub fn new(seed: u32) -> Self {
        let mut scene = Self {
            layers: [Grid::new(ROWS), Grid::new(ROWS), Grid::new(ROWS)],
            pen: Layer::Shown,
            dice: Dice::new(seed),
            width: 0,
            clock: 0.0,
            hour: 12.0,
            season: Season::Spring,
            far: 260.0,
            speed: CRUISE,
            boost: 0.0,
            stop: 0.0,
            served: -1.0,
            trip: 0,
            lights: vec![],
            people: vec![],
            birds: vec![],
            flakes: vec![],
            notes: vec![],
        };
        scene.crowd();
        scene
    }

    #[cfg(test)]
    pub fn go_to(&mut self, far: f64) {
        self.far = far;
    }

    fn dot(&mut self, x: impl Into<f64>, y: impl Into<f64>, w: impl Into<f64>, h: impl Into<f64>, color: u32) {
        self.layers[self.pen as usize].fill(x, y, w, h, color);
    }

    fn tint(&mut self, x: impl Into<f64>, y: impl Into<f64>, w: impl Into<f64>, h: impl Into<f64>, color: u32, alpha: f64) {
        self.layers[self.pen as usize].blend(x, y, w, h, color, alpha);
    }

    fn glow(&mut self, x: impl Into<f64>, y: impl Into<f64>, w: i32, h: i32, color: u32) {
        self.halo(x, y, w, h, color, 1.0);
    }

    fn halo(&mut self, x: impl Into<f64>, y: impl Into<f64>, w: i32, h: i32, color: u32, alpha: f64) {
        self.lights.push(Light { x: round(x.into()), y: round(y.into()), w: w.into(), h: h.into(), color, alpha });
    }

    fn shine(&mut self) {
        for Light { x, y, w, h, color, alpha } in std::mem::take(&mut self.lights) {
            self.tint(x, y, w, h, color, alpha);
        }
    }

    fn shade(&mut self, dusk: f64, dark: f64) {
        let layer = &mut self.layers[self.pen as usize];
        layer.wash(0xff6e3c, dusk * 0.2);
        layer.wash(0x101442, dark * 0.6);
    }

    fn night(&self) -> f64 {
        let hour = self.hour;
        if !(5.0..=20.5).contains(&hour) {
            1.0
        } else if hour < 7.5 {
            1.0 - (hour - 5.0) / 2.5
        } else if hour > 17.5 {
            (hour - 17.5) / 3.0
        } else {
            0.0
        }
    }

    fn front(&self) -> i32 {
        let width = f64::from(self.width);
        round(width * 0.56 + (self.clock * 0.11).sin() * (width * 0.05).min(40.0)) as i32
    }

    fn nearest(&self, place: f64) -> f64 {
        let travelled = round(self.far);
        place + round((travelled + f64::from(self.width) / 2.0 - place) / TOTAL) * TOTAL - travelled
    }

    fn crowd(&mut self) {
        let dice = &mut self.dice;
        self.people = (0..9)
            .map(|_| {
                let (at, wait) = (round(dice.span(-90.0, 85.0)), dice.span(0.9, 2.0));
                let (hair, coat) = (dice.pick(&HAIR), dice.pick(&HUES));
                Person { at, wait, hair, coat, bag: dice.next() < 0.3, gone: false }
            })
            .collect();
    }

    fn board(&mut self, step: f64) {
        let stop = self.stop;
        for one in &mut self.people {
            if stop <= one.wait || one.gone {
                continue;
            }
            let mut door = f64::INFINITY;
            for car in 0..CARS {
                for at in [CARS * CAR / 2 - car * (CAR + 1) - CAR + 4, CARS * CAR / 2 - car * (CAR + 1) - 5] {
                    if (f64::from(at) - one.at).abs() < (door - one.at).abs() {
                        door = f64::from(at);
                    }
                }
            }
            let walks = (door - one.at).abs() > 0.6;
            one.at += (door - one.at).clamp(-14.0 * step, 14.0 * step);
            if !walks && stop < 4.3 {
                one.gone = true;
            }
        }
    }

    fn advance(&mut self, step: f64) {
        self.boost = (self.boost - step).max(0.0);
        let middle = f64::from(self.front() - NOSE - CARS * CAR / 2);
        let lap = ((self.far + middle - STATION + 400.0) / TOTAL).floor();
        let gap = STATION + lap * TOTAL - (self.far + middle);
        let mut want = if self.boost > 0.0 { HURRY } else { CRUISE };
        if self.stop > 0.0 {
            self.stop += step;
            want = 0.0;
            self.board(step);
            if self.stop > 5.2 {
                self.stop = 0.0;
                self.served = lap;
                self.trip += 1;
            }
        } else if self.served != lap && gap > 0.0 && gap < 210.0 {
            want = (26.0 * gap).sqrt().max(3.0);
            if gap < 0.8 {
                self.stop = 0.01;
            }
            self.speed = self.speed.min(want);
            want = want.min(CRUISE);
        } else if self.served == lap && gap < -350.0 {
            self.served = -1.0 - lap;
            self.crowd();
        }
        self.speed += (want - self.speed).clamp(-40.0 * step, 15.0 * step * if self.boost > 0.0 { 5.0 } else { 1.0 });
        if self.stop > 0.0 {
            self.speed = 0.0;
        }
        self.far += self.speed * step;
        self.drift(step);
    }

    fn drift(&mut self, step: f64) {
        let (width, night) = (f64::from(self.width), self.night());
        let dice = &mut self.dice;
        if self.season.look().flake.is_none() {
            self.flakes.clear();
        } else if (self.flakes.len() as f64) < width / if self.season == Season::Winter { 9.0 } else { 22.0 } {
            self.flakes.push(Flake { x: dice.next() * (width + 80.0), y: -1.0, fall: dice.span(3.0, 8.0), beat: dice.next() * 6.0 });
        }
        for one in &mut self.flakes {
            one.y += one.fall * step;
            one.x -= (self.speed * 0.5 + 3.0) * step;
            if one.x < -2.0 {
                one.x += width + 6.0;
            }
        }
        self.flakes.retain(|one| one.y < f64::from(ROWS));
        if dice.next() < step * 0.09 && night < 0.5 && self.birds.len() < 8 {
            let y = dice.span(1.0, 4.0);
            for at in 0..4 {
                self.birds.push(Bird { x: f64::from(-6 - at * 6), y: y + f64::from((at % 2) * 2), speed: dice.span(13.0, 16.0), up: 0.0, beat: at.into() });
            }
        }
        for bird in &mut self.birds {
            bird.x += bird.speed * step;
            bird.y -= bird.up * step;
        }
        self.birds.retain(|bird| bird.x < width + 10.0 && bird.y > -4.0);
        for note in &mut self.notes {
            note.left -= step;
            note.x -= 10.0 * step;
            note.y -= 5.0 * step;
        }
        self.notes.retain(|note| note.left > 0.0);
    }

    fn sky(&mut self, dark: f64) {
        self.pen = Layer::Shown;
        let (hour, clock, width) = (self.hour, self.clock, f64::from(self.width));
        let next = SKIES.iter().position(|(at, _, _)| *at > hour).unwrap_or(SKIES.len() - 1).max(1);
        let ((from, high_from, low_from), (to, high_to, low_to)) = (SKIES[next - 1], SKIES[next]);
        let share = (hour - from) / (to - from);
        let (high, low) = (mix(high_from, high_to, share), mix(low_from, low_to, share));
        for y in 0..ROWS {
            self.dot(0, y, width, 1, mix(high, low, (f64::from(y / 2) / 6.0).clamp(0.0, 1.0)));
        }
        if dark > 0.5 {
            for at in (0..self.width).take_while(|at| f64::from(*at) < width / 9.0) {
                let beat = (clock * 1.2 + f64::from(at) * 2.3).sin();
                if beat > -0.6 {
                    self.dot(hash(at * 3) * width, hash(at * 7 + 1) * 9.0, 1, 1, if beat > 0.5 { 0xffffff } else { 0x8f9bd0 });
                }
            }
        }
        let (sun, moon) = ((hour - 5.5) / 13.0, wrap(hour - 18.5, 24.0) / 12.0);
        if sun > 0.0 && sun < 1.0 {
            let color = if !(0.12..=0.86).contains(&sun) { 0xffb15c } else { 0xfff2a8 };
            self.disc(width * (0.1 + sun * 0.8), 11.0 - (sun * PI).sin() * 9.0, color);
        }
        if moon > 0.0 && moon < 1.0 {
            let (x, y) = (width * (0.1 + moon * 0.8), 10.0 - (moon * PI).sin() * 7.0);
            self.disc(x, y, 0xf8f0d0);
            self.dot(x, y - 1.0, 2, 2, 0xddd0a8);
        }
        let (bright, shadow) = if dark > 0.6 {
            (0x3a4274, 0x2f3664)
        } else if !(7.0..=17.0).contains(&hour) {
            (0xffd7c2, 0xd99ab0)
        } else {
            (0xffffff, 0xcbdbfc)
        };
        let drift = clock * 1.4 + self.far * 0.02;
        for at in (0..self.width).take_while(|at| f64::from(*at) < width / 95.0 + 1.0) {
            let x = wrap(f64::from(at * 95) + hash(at) * 50.0 - drift, width + 60.0) - 30.0;
            let (y, long) = (1 + (hash(at + 50) * 5.0) as i32, 10 + (hash(at + 90) * 10.0) as i32);
            self.dot(x + 3.0, y, long - 5, 1, bright);
            self.dot(x, y + 1, long, 2, bright);
            self.dot(x + 1.0, y + 3, long - 3, 1, shadow);
            self.dot(x + f64::from(long - 4), y + 2, 4, 1, shadow);
        }
    }

    fn disc(&mut self, x: f64, y: f64, color: u32) {
        for (at, half) in [1, 2, 3, 3, 3, 2, 1].into_iter().enumerate() {
            self.dot(x - f64::from(half), y + at as f64 - 3.0, half * 2 + 1, 1, color);
        }
    }

    fn spots(&self, layer: f64, gap: i32, seed: i32) -> impl Iterator<Item = (i32, Roll, Land)> + use<> {
        let (travelled, width) = (round(self.far * layer) as i32, self.width);
        let first = travelled.div_euclid(gap) - 2;
        (first..).take_while(move |at| at * gap - travelled < width + gap).map(move |at| (at * gap - travelled, Roll::new(at * 97 + seed), land_at(f64::from(at * gap) / layer)))
    }

    fn country(&mut self, dark: f64) {
        let (clock, season, lit) = (self.clock, self.season, dark > 0.35);
        let look = season.look();
        for (x, _, _) in self.spots(0.035, 330, 3) {
            self.fuji(f64::from(x + 150));
        }
        let ridge = round(self.far * 0.11) as i32;
        for x in 0..self.width {
            let at = f64::from(x + ridge);
            let peak = if land_at(at / 0.11) == Land::Mountain { 1.0 } else { 0.0 };
            let high = round(3.5 + (at * 0.043).sin() * 1.6 + (at * 0.017 + 2.0).sin() * 1.8 + peak * (2.5 + (((at * 0.09) % 2.0) - 1.0).abs() * 4.0)) as i32;
            self.dot(x, BASE - high, 1, high, look.hill);
            self.dot(x, BASE - high, 1, 1, if season == Season::Winter || (peak > 0.0 && high > 8) { 0xffffff } else { 0x5fa583 });
        }
        let near = round(self.far * 0.25) as i32;
        for x in (0..self.width + 3).step_by(3) {
            let at = (x + near) / 3;
            let (land, left) = (land_at(f64::from(at * 3) / 0.25), at * 3 - near);
            if matches!(land, Land::Sea | Land::City) {
                continue;
            }
            let high = 2 + (hash(at) * 2.0) as i32 + if land == Land::Forest { 3 } else { 0 };
            self.dot(left, BASE - high, 3, high, look.pine[0]);
            if hash(at + 9) > 0.5 {
                self.dot(left, BASE - high, 2, 1, look.pine[1]);
            }
        }
        let travelled = round(self.far * 0.5) as i32;
        for x in (0..self.width + 2).step_by(2) {
            let at = (x + travelled) / 2;
            let left = at * 2 - travelled;
            match land_at(f64::from(at * 4)) {
                Land::Sea => {
                    self.dot(left, BASE - 5, 2, 5, 0x3f8fd0);
                    self.dot(left, BASE - 5, 2, 1, 0x8fd3ee);
                    for row in 1..5 {
                        if hash(at * 5 + row * 31 + (clock * 1.5 + f64::from(row)) as i32 * 7) > 0.86 {
                            self.dot(left, BASE - 5 + row, 2, 1, 0xcbf0fa);
                        }
                    }
                }
                Land::Fields => {
                    let spring = season == Season::Spring;
                    self.dot(left, BASE - 3, 2, 3, if spring { 0x6fb7cf } else { look.grass[1] });
                    if at % 3 != 0 {
                        self.dot(left, BASE - 2, 1, 2, look.grass[if spring { 2 } else { 0 }]);
                    }
                    if at % 38 < 2 {
                        self.dot(left, BASE - 3, 2, 3, look.grass[0]);
                    }
                }
                Land::City | Land::Town => {
                    self.dot(left, BASE - 2, 2, 2, 0x7d8794);
                    if at % 6 < 3 {
                        self.dot(left, BASE - 1, 2, 1, 0xcbd3da);
                    }
                }
                Land::Forest | Land::Mountain => self.dot(left, BASE - 2, 2, 2, look.grass[1]),
            }
        }
        for (x, mut roll, land) in self.spots(0.375, 24, 11) {
            if land == Land::City {
                let shift = roll.upto(6);
                self.tower(x + shift, &mut roll, lit);
            }
        }
        for (x, mut roll, land) in self.spots(0.5, 46, 23) {
            self.place(x, &mut roll, land, lit);
        }
    }

    fn place(&mut self, x: i32, roll: &mut Roll, land: Land, lit: bool) {
        let SeasonLook { leaf, pine, .. } = self.season.look();
        let (kind, base) = (roll.next(), BASE - 1);
        match land {
            Land::Town if kind < 0.3 => self.shop(x, base, lit),
            Land::Town if kind < 0.75 => {
                self.house(x, base, roll, lit);
                if roll.next() < 0.5 {
                    self.tree(x + 26, base, 3, leaf);
                }
            }
            Land::Town => {
                self.machines(x + 6, base, lit);
                self.tree(x + 24, base, 3, leaf);
            }
            Land::Fields if kind < 0.2 => self.house(x, base - 1, roll, lit),
            Land::Fields if kind < 0.32 => self.gate(x, base - 1),
            Land::Fields if kind < 0.55 => {
                self.tree(x, base - 1, 3, leaf);
                self.tree(x + 10, base - 1, 2, leaf);
            }
            Land::Fields if kind < 0.68 => {
                self.dot(x + 4, base - 7, 1, 6, 0x8f563b);
                self.dot(x + 1, base - 6, 7, 1, 0xd9a066);
                self.dot(x + 3, base - 9, 3, 2, 0xfbb236);
                self.dot(x + 2, base - 6, 5, 2, 0x5b6ee1);
            }
            Land::Fields => {}
            Land::Forest => {
                let tall = 9 + roll.upto(3);
                self.pine(x, base, tall, pine);
                self.pine(x + 13, base, 7, pine);
                let size = if roll.next() < 0.4 { 4 } else { 3 };
                self.tree(x + 27, base, size, leaf);
                if kind < 0.14 {
                    self.gate(x + 32, base);
                }
            }
            Land::Mountain if kind < 0.2 => self.pagoda(x, base, lit),
            Land::Mountain => {
                let tall = 6 + roll.upto(4);
                self.pine(x, base, tall, pine);
                if roll.next() < 0.5 {
                    self.tree(x + 17, base, 3, leaf);
                }
            }
            Land::Sea => self.offshore(x, base, kind, lit),
            Land::City if kind < 0.3 => self.shop(x, base, lit),
            Land::City => {}
        }
    }

    fn offshore(&mut self, x: i32, base: i32, kind: f64, lit: bool) {
        let bob = i32::from((self.clock * 1.6 + kind * 90.0).sin() > 0.0);
        if kind < 0.3 {
            self.dot(x, base - 4 + bob, 11, 2, 0xac3232);
            self.dot(x + 1, base - 2 + bob, 9, 1, 0x663931);
            self.dot(x + 5, base - 10 + bob, 1, 6, 0x8f563b);
            for at in 0..5 {
                self.dot(x + 6, base - 10 + at + bob, 1 + at, 1, 0xffffff);
            }
            if lit {
                self.glow(x + 5, base - 11 + bob, 1, 1, 0xffd97a);
            }
        } else if kind < 0.38 {
            self.dot(x - 3, base - 2, 13, 2, 0x847e87);
            self.dot(x + 1, base - 11, 4, 9, 0xffffff);
            self.dot(x + 1, base - 9, 4, 2, 0xd23c3c);
            self.dot(x + 1, base - 5, 4, 2, 0xd23c3c);
            self.dot(x + 1, base - 13, 4, 2, 0x3a4460);
            if lit {
                self.glow(x + 2, base - 13, 2, 2, 0xffe08a);
            }
            if lit && (self.clock * 1.5).sin() > 0.0 {
                self.halo(x + 5, base - 13, 16, 1, 0xfff6c0, 0.35);
            }
        }
    }

    fn fuji(&mut self, x: f64) {
        for y in 0..13 {
            let high = f64::from(y);
            let (half, top) = (round(4.0 + high * 1.9 + high * high * 0.2), BASE - 13 + y);
            self.dot(x - half, top, half * 2.0, 1, if y < 5 + (y % 2) { 0xffffff } else { 0x6f86b8 });
            if y < 6 {
                self.dot(x + half * 0.2, top, half * 0.8, 1, 0xcbdbfc);
            } else {
                self.dot(x + half * 0.3, top, half * 0.7, 1, 0x5f74a6);
            }
            if (5..8).contains(&y) {
                for at in -2..3 {
                    if hash(at * 9 + y) > 0.4 {
                        self.dot(x + f64::from(at * 5), top, 2, 1, 0xffffff);
                    }
                }
            }
        }
    }

    fn tree(&mut self, x: i32, base: i32, size: i32, [low, middle, high]: Tones) {
        self.dot(x - 1, base - 3, 2, 3, 0x663931);
        for dy in -size..=size {
            let (half, top) = (round(f64::from(size * size + 1 - dy * dy).sqrt()) as i32, base - 3 - size + dy);
            self.dot(x - half, top, half * 2, 1, if f64::from(dy) > f64::from(size) * 0.45 { low } else { middle });
            if f64::from(dy) < f64::from(-size) * 0.3 {
                self.dot(x - half + 1, top, (half - 1).max(1), 1, high);
            }
        }
    }

    fn pine(&mut self, x: i32, base: i32, tall: i32, [low, middle, high]: Tones) {
        self.dot(x - 1, base - 2, 2, 2, 0x663931);
        for y in 0..tall {
            let (half, top) = (1 + (f64::from(y % 4) * 0.8 + f64::from(y) * 0.28) as i32, base - 2 - tall + y);
            self.dot(x - half, top, half * 2, 1, if y % 4 == 3 { low } else { middle });
            self.dot(x - half, top, (half - 1).max(1), 1, if y % 4 < 2 { high } else { middle });
        }
    }

    fn shop(&mut self, x: i32, base: i32, lit: bool) {
        self.dot(x, base - 10, 34, 10, 0xffffff);
        self.dot(x, base - 9, 34, 2, 0x3f6fd8);
        for (at, wide) in [(9, 1), (11, 2), (14, 1), (16, 2), (19, 1), (21, 2)] {
            self.dot(x + at, base - 9, wide, if wide > 1 { 1 } else { 2 }, 0xffffff);
        }
        let inside = if lit { 0xfff3bf } else { 0xa9dbe6 };
        self.dot(x + 1, base - 6, 13, 6, inside);
        self.dot(x + 21, base - 6, 12, 6, inside);
        self.dot(x + 15, base - 6, 5, 6, if lit { 0xffe89a } else { 0x8cc7d8 });
        self.dot(x + 17, base - 6, 1, 6, 0xffffff);
        for (at, color) in GOODS {
            self.dot(x + at, base - 3, 1, 2, color);
        }
        self.dot(x, base - 1, 34, 1, 0x9badb7);
        self.dot(x + 38, base - 13, 1, 13, 0x9badb7);
        self.dot(x + 36, base - 15, 5, 4, 0x3f6fd8);
        self.dot(x + 37, base - 14, 3, 2, 0xffffff);
        if !lit {
            return;
        }
        self.halo(x + 1, base - 6, 13, 5, 0xfff3bf, 0.95);
        self.halo(x + 15, base - 6, 5, 5, 0xffe89a, 0.95);
        self.halo(x + 21, base - 6, 12, 5, 0xfff3bf, 0.95);
        for (at, color) in GOODS {
            self.glow(x + at, base - 3, 1, 2, color);
        }
        self.glow(x, base - 9, 34, 2, 0x5d8cf0);
        self.glow(x + 9, base - 9, 14, 1, 0xffffff);
        self.glow(x + 36, base - 15, 5, 4, 0x6f9bff);
        self.glow(x + 37, base - 14, 3, 2, 0xffffff);
        self.halo(x - 3, base - 1, 40, 2, 0xfff0b4, 0.25);
    }

    fn house(&mut self, x: i32, base: i32, roll: &mut Roll, lit: bool) {
        let wide = 13 + roll.upto(6);
        let wall = [0xeec39a, 0xe8dcc8, 0xcbdbfc, 0xd9a066][roll.upto(4) as usize];
        let tiles = [0x8f3b3b, 0x3f3f74, 0x45606b, 0x663931][roll.upto(4) as usize];
        self.dot(x, base - 6, wide, 6, wall);
        for row in 0..4 {
            let color = if self.season == Season::Winter {
                0xffffff
            } else if row == 3 {
                0xb06a58
            } else {
                tiles
            };
            self.dot(x - 2 + row, base - 6 - row, wide + 4 - row * 2, 1, color);
        }
        self.dot(x + 2, base - 4, 3, 2, 0x306082);
        self.dot(x + wide - 5, base - 5, 3, 5, 0x663931);
        if lit {
            self.glow(x + 2, base - 4, 3, 2, 0xffd97a);
        }
    }

    fn machines(&mut self, x: i32, base: i32, lit: bool) {
        for (left, color, bright) in [(x, 0xd95763, 0xff7f8a), (x + 4, 0x5b6ee1, 0x7f93ff)] {
            self.dot(left, base - 5, 3, 5, color);
            self.dot(left + 1, base - 4, 2, 2, 0xffffff);
            if lit {
                self.glow(left, base - 5, 3, 4, bright);
                self.glow(left + 1, base - 4, 2, 2, 0xffffff);
            }
        }
    }

    fn gate(&mut self, x: i32, base: i32) {
        self.dot(x - 1, base - 11, 16, 1, 0x3a1c24);
        self.dot(x, base - 10, 14, 1, 0xd23c3c);
        self.dot(x + 1, base - 7, 12, 1, 0xd23c3c);
        self.dot(x + 2, base - 10, 2, 10, 0xd23c3c);
        self.dot(x + 10, base - 10, 2, 10, 0xac3232);
        self.dot(x + 6, base - 9, 2, 2, 0xfbb236);
    }

    fn pagoda(&mut self, x: i32, base: i32, lit: bool) {
        for floor in 0..3 {
            let (wide, left, y) = (15 - floor * 3, f64::from(x) + f64::from(floor) * 1.5, base - 4 - floor * 4);
            self.dot(left + 2.0, y, wide - 4, 4, 0xe8dcc8);
            self.dot(left + 2.0, y, 1, 4, 0xac3232);
            self.dot(left + f64::from(wide - 3), y, 1, 4, 0xac3232);
            self.dot(left - 1.0, y - 1, wide + 2, 1, if self.season == Season::Winter { 0xffffff } else { 0x3f3f74 });
            if lit {
                self.glow(left + f64::from(wide) / 2.0 - 1.0, y + 1, 2, 2, 0xffc861);
            }
        }
        self.dot(x + 7, base - 16, 1, 3, 0xfbb236);
    }

    fn tower(&mut self, x: i32, roll: &mut Roll, lit: bool) {
        let (base, wide, high) = (BASE - 1, 9 + roll.upto(8), 7 + roll.upto(7));
        let wall = [0x5f6f86, 0x76809c, 0x847e87, 0x4f6a86][roll.upto(4) as usize];
        self.dot(x, base - high, wide, high, wall);
        self.dot(x, base - high, 1, high, 0x9badb7);
        self.dot(x, base - high, wide, 1, 0x9badb7);
        for y in (2..high - 1).step_by(2) {
            for at in (2..wide - 1).step_by(2) {
                let (on, warm) = (roll.next() < 0.55, roll.next() < 0.8);
                self.dot(x + at, base - high + y, 1, 1, 0xcbdbfc);
                if lit && on {
                    self.glow(x + at, base - high + y, 1, 1, if warm { 0xffd97a } else { 0x9fd8ff });
                }
            }
        }
        if roll.next() >= 0.3 {
            return;
        }
        let color = [0xff5f9e, 0x5fe0ff, 0xffcf4a][roll.upto(3) as usize];
        self.dot(x + wide, base - high + 2, 2, 5, color);
        if lit && (self.clock * 3.0 + roll.next() * 6.0).sin() > -0.8 {
            self.glow(x + wide, base - high + 2, 2, 5, color);
        }
    }

    fn track(&mut self, dark: f64) {
        let (travelled, winter, lit) = (round(self.far) as i32, self.season == Season::Winter, dark > 0.35);
        let grass = self.season.look().grass;
        for at in (travelled / SPAN..).take_while(|at| at * SPAN - travelled < self.width + SPAN).collect::<Vec<_>>() {
            let x = at * SPAN - travelled;
            self.dot(x, 1, 1, BASE - 1, 0x8f563b);
            self.dot(x - 3, 2, 7, 1, 0x8f563b);
            for along in 0..SPAN {
                let sag = round((f64::from(along) / f64::from(SPAN) * PI).sin() * 1.4);
                self.dot(x + along, 2.0 + sag, 1, 1, if dark > 0.5 { 0x3f4a7a } else { 0x7f93a8 });
            }
        }
        let ripple = (self.clock * 3.0) as i32 * 13;
        for x in 0..self.width {
            let at = x + travelled;
            let (place, stone) = (wrap(at.into(), TOTAL), hash(at));
            self.dot(x, BASE, 1, 1, if at % 3 != 0 { 0x9badb7 } else { 0x7c8c99 });
            if place > BRIDGE.0 && place < BRIDGE.1 {
                let beam = at % 24;
                self.dot(x, BASE + 1, 1, 1, 0xac3232);
                self.dot(x, BASE + 2, 1, 3, if beam < 3 { 0x8a2a2a } else { 0x3f8fd0 });
                if beam >= 3 && hash(at + ripple) > 0.85 {
                    self.dot(x, BASE + 2 + at % 3, 1, 1, 0xcbf0fa);
                }
                if beam == 3 || beam == 23 {
                    self.dot(x, BASE + 2, 1, 1, 0xac3232);
                }
                continue;
            }
            let blade = hash(at * 3 + 5);
            let earth = match stone {
                stone if stone < 0.16 => 0xd9a066,
                stone if stone < 0.5 => 0x8f563b,
                _ => 0x663931,
            };
            self.dot(x, BASE + 1, 1, 1, earth);
            self.dot(x, BASE + 2, 1, 3, grass[0]);
            let down = match blade {
                blade if blade < 0.35 => 0,
                blade if blade < 0.7 => 1,
                _ => 2,
            };
            self.dot(x, BASE + 2 + down, 1, if blade < 0.5 { 2 } else { 1 }, grass[if blade < 0.6 { 2 } else { 1 }]);
            if blade > 0.5 && blade < 0.56 {
                self.dot(x, BASE + 2, 1, 1, 0x663931);
            }
            if !winter && blade > 0.965 {
                self.dot(x, BASE + 3, 1, 1, [0xffffff, 0xfbb236, 0xd77bba][(at % 3) as usize]);
            }
        }
        let station = self.nearest(STATION);
        if station < -160.0 || station > f64::from(self.width + 160) {
            return;
        }
        self.dot(station - 95.0, 1, 190, 1, 0x5b6ee1);
        self.dot(station - 95.0, 2, 190, 1, 0xcbdbfc);
        for at in (-90..=90).step_by(36) {
            self.dot(station + f64::from(at), 3, 1, 11, 0x847e87);
        }
        if lit {
            for at in (-72..=72).step_by(36) {
                self.glow(station + f64::from(at - 2), 3, 5, 1, 0xfff3bf);
            }
        }
    }

    fn train(&mut self, front: i32, dark: f64) {
        let (lit, open, y) = (dark > 0.3, self.stop > 0.8 && self.stop < 4.4, 4);
        self.hide_lights(f64::from(front), f64::from(front - NOSE - CARS * (CAR + 1)), f64::from(y));
        for car in (0..CARS).rev() {
            let right = front - NOSE - car * (CAR + 1);
            self.car(car, right - CAR, y, lit, open);
        }
        let x = front - NOSE;
        for (row, long) in [9, 13, 16, 18, 20, 22, 23, 24].into_iter().enumerate() {
            let color = match row {
                7 => 0x847e87,
                6 => 0xcbdbfc,
                _ => 0xffffff,
            };
            self.dot(x, y + row as i32, long, 1, color);
        }
        self.dot(x, y + 1, 6, 5, 0xe4ecff);
        self.dot(x + 1, y + 2, 4, 3, 0x5fe0b4);
        self.dot(x + 2, y + 2, 1, 1, 0xffffff);
        if lit {
            self.glow(x + 1, y + 2, 4, 3, 0xffe28f);
        }
        for (row, (at, wide)) in (0..).zip([(8, 3), (9, 4), (11, 4), (13, 4)]) {
            self.dot(x + at, y + row, wide, 1, 0x222034);
            self.dot(x + at + wide - 2, y + row, 1, 1, 0x306082);
            if row % 2 != 0 {
                self.dot(x + at + 1, y + row, 1, 1, 0xcbdbfc);
            }
        }
        self.dot(x, y + 5, 21, 1, 0x5b8bff);
        self.dot(x + 2, y + 8, 20, 1, 0x222034);
        self.dot(x + 3, y + 9, 16, 1, 0x222034);
        self.dot(x + 7, y + 8, 3, 2, 0x595652);
        self.dot(x + 13, y + 8, 3, 2, 0x595652);
        self.dot(x + 21, y + 5, 1, 1, 0xfff2a8);
        if !lit {
            return;
        }
        self.glow(x + 21, y + 5, 2, 1, 0xffffff);
        for at in 0..5 {
            self.halo(x + 23 + at * 9, y + 5 - at / 2, 9, 2 + at, 0xfff4be, 0.34 - f64::from(at) * 0.065);
        }
    }

    fn hide_lights(&mut self, front: f64, tail: f64, top: f64) {
        let mut kept = vec![];
        for light in std::mem::take(&mut self.lights) {
            let right = light.x + light.w;
            if light.y + light.h <= top || right <= tail || light.x >= front - 5.0 {
                kept.push(light);
                continue;
            }
            if light.x < tail {
                kept.push(Light { w: tail - light.x, ..light });
            }
            if right > front {
                kept.push(Light { x: front, w: right - front, ..light });
            }
        }
        self.lights = kept;
    }

    fn car(&mut self, car: i32, x: i32, y: i32, lit: bool, open: bool) {
        self.dot(x, y, CAR, 1, 0xffffff);
        self.dot(x, y + 1, CAR, 5, 0xe4ecff);
        self.dot(x, y + 6, CAR, 1, 0xcbdbfc);
        self.dot(x, y + 7, CAR, 1, 0x847e87);
        self.dot(x + 1, y + 8, CAR - 2, 2, 0x222034);
        self.dot(x + CAR, y + 1, 1, 7, 0x696a6a);
        self.dot(x + 9, y + 1, 28, 1, 0x5b8bff);
        self.dot(x + 9, y + 5, 28, 1, 0xd95763);
        self.dot(x + 9, y + 2, 28, 3, 0x306082);
        for seat in 0..7 {
            let (at, rider) = (x + 10 + seat * 4, hash(car * 17 + seat * 5 + self.trip * 3));
            let hair = if rider > 0.75 { 0x663931 } else { 0x222034 };
            self.dot(at, y + 2, 3, 3, 0x5fe0b4);
            self.dot(at + 1, y + 2, 1, 1, 0xffffff);
            if lit {
                self.glow(at, y + 2, 3, 3, 0xffe28f);
            }
            if rider <= 0.45 {
                continue;
            }
            if lit {
                self.glow(at + 1, y + 3, 1, 1, hair);
                self.glow(at, y + 4, 3, 1, 0x5a4a6a);
            } else {
                self.dot(at + 1, y + 3, 1, 1, hair);
                self.dot(at, y + 4, 3, 1, 0x3f6f8a);
            }
        }
        for door in [x + 3, x + CAR - 7] {
            self.dot(door, y + 2, 4, 5, if open { 0x222034 } else { 0xffffff });
            if !open {
                self.dot(door + 1, y + 2, 2, 3, 0x5b8bff);
            } else if lit {
                self.glow(door, y + 2, 4, 5, 0xfff3bf);
            }
        }
        let turned = (self.far / 2.0) as i32 % 2;
        for wheel in [x + 6, x + 11, x + CAR - 13, x + CAR - 8] {
            self.dot(wheel, y + 8, 3, 2, 0x595652);
            self.dot(wheel + turned, y + 8, 1, 1, 0x9badb7);
        }
        if car == 1 {
            self.dot(x + 18, 3, 9, 1, 0x847e87);
            self.dot(x + 20, 2, 1, 2, 0x696a6a);
            self.dot(x + 23, 2, 1, 2, 0x696a6a);
        }
    }

    fn scenery(&mut self, dark: f64) {
        let SeasonLook { leaf, pine, .. } = self.season.look();
        let (lit, station, hole, wide) = (dark > 0.35, self.nearest(STATION), self.nearest(TUNNEL), f64::from(self.width));
        if station > -170.0 && station < wide + 170.0 {
            self.platform(station);
        }
        if hole > -220.0 && hole < wide + 220.0 {
            self.tunnel(hole);
        }
        let (close, gap, base) = (round(self.far * 1.5) as i32, 58, ROWS + 1);
        let first = close.div_euclid(gap) - 1;
        for at in (first..).take_while(|at| at * gap - close < self.width + 40).collect::<Vec<_>>() {
            let mut roll = Roll::new(at * 53 + 5);
            let x = round(f64::from(at * gap) + roll.next() * 26.0 - f64::from(close)) as i32;
            let (kind, spot) = (roll.next(), wrap(f64::from(at * gap) / 1.5, TOTAL));
            if (spot - STATION).abs() < 190.0 || (spot - TUNNEL).abs() < 190.0 || (spot > BRIDGE.0 - 60.0 && spot < BRIDGE.1 + 60.0) {
                continue;
            }
            match land_at(spot) {
                Land::Forest if kind < 0.55 => self.pine(x, base, 15, pine),
                Land::Forest if kind < 0.8 => self.tree(x, base + 1, 5, leaf),
                Land::Forest => self.bush(x),
                Land::Mountain if kind < 0.3 => self.pine(x, base, 13, pine),
                Land::Mountain if kind < 0.7 => self.bush(x),
                Land::Mountain => self.rock(x),
                Land::Fields if kind < 0.22 => self.tree(x, base + 1, 5, leaf),
                Land::Fields if kind < 0.75 => self.bush(x),
                Land::Town if kind < 0.14 => self.crossing(x),
                Land::Town if kind < 0.34 => self.tree(x, base + 1, 5, leaf),
                Land::Town if kind < 0.7 => self.bush(x),
                Land::Sea if kind < 0.25 => self.palm(x),
                Land::Sea if kind < 0.6 => self.bush(x),
                Land::City if kind < 0.3 => self.lamp(x, lit),
                Land::City if kind < 0.55 => self.bush(x),
                _ => {}
            }
        }
    }

    fn platform(&mut self, x: f64) {
        self.dot(x - 100.0, BASE, 200, 1, 0xfbe26a);
        self.dot(x - 100.0, BASE + 1, 200, 1, 0xcbd3da);
        self.dot(x - 100.0, BASE + 2, 200, 3, 0x847e87);
        for at in (-96..100).step_by(8) {
            self.dot(x + f64::from(at), BASE + 2, 1, 3, 0x696a6a);
        }
        for at in [x - 60.0, x + 20.0] {
            self.dot(at, BASE - 5, 1, 5, 0x595652);
            self.dot(at + 14.0, BASE - 5, 1, 5, 0x595652);
            self.dot(at - 1.0, BASE - 8, 17, 3, 0xffffff);
            self.dot(at - 1.0, BASE - 5, 17, 1, 0x6abe30);
            self.dot(at + 4.0, BASE - 7, 1, 1, 0x222034);
            self.dot(at + 6.0, BASE - 7, 3, 1, 0x222034);
            self.dot(at + 10.0, BASE - 7, 1, 1, 0x222034);
        }
        for at in 0..self.people.len() {
            let Person { at, wait, hair, coat, bag, gone } = self.people[at];
            if gone {
                continue;
            }
            let left = round(x + at);
            let pace = if self.stop > wait { (self.clock * 8.0) as i32 % 2 } else { 0 };
            self.dot(left, BASE - 5, 2, 1, hair);
            self.dot(left, BASE - 4, 2, 1, 0xeec39a);
            self.dot(left - f64::from(u8::from(bag)), BASE - 3, if bag { 3 } else { 2 }, 2, coat);
            self.dot(left, BASE - 1, 1, 1, 0x222034);
            self.dot(left + 1.0, BASE - 1 - pace, 1, 1, 0x222034);
        }
    }

    fn tunnel(&mut self, x: f64) {
        let SeasonLook { pine, grass, .. } = self.season.look();
        for at in -130_i32..=130 {
            let edge = 130 - at.abs();
            let top = round(17.0 - f64::from(edge) * 0.62 + (f64::from(at) * 0.4).sin() * 0.8).max(0.0) as i32;
            for y in if edge < 26 { top } else { 0 }..ROWS {
                if edge > 20 && edge < 26 && (3..=BASE).contains(&y) {
                    continue;
                }
                let crest = if edge < 26 { y < top + 2 } else { y < 2 && edge < 40 };
                let color = if crest {
                    grass[2]
                } else if hash(at * 7 + y * 13) > 0.8 {
                    pine[1]
                } else if hash(at * 11 + y * 5) > 0.93 {
                    0x847e87
                } else {
                    pine[0]
                };
                self.dot(x + f64::from(at), y, 1, 1, color);
            }
        }
        for left in [x - 105.0, x + 102.0] {
            self.dot(left, 2, 4, BASE - 1, 0x9badb7);
            self.dot(left, 2, 4, 1, 0xcbdbfc);
        }
    }

    fn bush(&mut self, x: i32) {
        let [low, middle, high] = self.season.look().grass;
        self.dot(x - 6, 16, 13, 3, low);
        self.dot(x - 4, 15, 9, 1, middle);
        self.dot(x - 5, 16, 6, 1, high);
        self.dot(x - 3, 15, 4, 1, high);
        self.dot(x + 2, 17, 3, 1, middle);
        if self.season == Season::Spring {
            self.dot(x - 2, 16, 1, 1, 0xffffff);
            self.dot(x + 3, 16, 1, 1, 0xf4a6cf);
        }
    }

    fn rock(&mut self, x: i32) {
        self.dot(x - 5, 16, 11, 3, 0x696a6a);
        self.dot(x - 3, 15, 6, 1, 0x847e87);
        self.dot(x - 4, 16, 5, 1, 0x9badb7);
    }

    fn palm(&mut self, x: i32) {
        self.dot(x, 5, 2, 14, 0x8f563b);
        for (side, shift) in [(-1, 0), (1, 1)] {
            for at in 0..6 {
                self.dot(x + side * at + shift, 4 + (f64::from(at * at) * 0.11) as i32, 1, 2, if at % 2 != 0 { 0x37946e } else { 0x6abe30 });
            }
        }
        self.dot(x, 6, 1, 1, 0xd9a066);
    }

    fn lamp(&mut self, x: i32, lit: bool) {
        self.dot(x, 4, 1, 15, 0x595652);
        self.dot(x - 3, 4, 4, 1, 0x595652);
        self.dot(x - 4, 5, 3, 1, 0xfff3bf);
        if lit {
            self.glow(x - 4, 5, 3, 1, 0xfff3bf);
            self.halo(x - 7, 6, 9, 9, 0xffecaa, 0.13);
        }
    }

    fn crossing(&mut self, x: i32) {
        let first = (self.clock * 3.0) as i32 % 2 == 1;
        self.dot(x, 5, 1, 14, 0x222034);
        self.dot(x, 9, 1, 2, 0xfbf236);
        self.dot(x, 13, 1, 2, 0xfbf236);
        self.dot(x - 2, 4, 2, 1, 0xfbf236);
        self.dot(x + 1, 4, 2, 1, 0xfbf236);
        self.dot(x - 1, 5, 1, 1, 0xfbf236);
        self.dot(x - 3, 7, 2, 2, if first { 0xff4b4b } else { 0x5a1f2a });
        self.dot(x + 2, 7, 2, 2, if first { 0x5a1f2a } else { 0xff4b4b });
        for at in 0..22 {
            self.dot(x + 3 + at, 14, 1, 1, if at / 4 % 2 != 0 { 0x222034 } else { 0xfbf236 });
        }
        self.glow(if first { x - 3 } else { x + 2 }, 7, 2, 2, 0xff5b5b);
    }
}
