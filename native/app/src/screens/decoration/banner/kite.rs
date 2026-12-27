use super::grid::{Dice, Grid, hash, round, wrap};
use super::{Moment, Scene};

const ROWS: i32 = 38;
const GROUND: f64 = 35.0;
const RIDER: f64 = 40.0;
const LEAP: f64 = 118.0;
const PULL: f64 = 384.0;
const CROUCH: f64 = 0.5;

const RIDE: &[&str] = &[
    ".....###.....",
    ".....####....",
    ".....###.....",
    "...####......",
    "..#######.##.",
    "..####.####..",
    "..####.......",
    "..######.....",
    "...###.##....",
    "...##...##...",
    "..##....##...",
    "#..........##",
    ".###########.",
];
const AIR: &[&str] = &[
    ".....###.....",
    ".....####....",
    ".....###..##.",
    "...########..",
    "..#######....",
    "..####.......",
    "..#######....",
    "...##..###...",
    "..##....##...",
    "..##...##..##",
    "...#######...",
    "####.........",
];
const LOW: &[&str] = &["......###....", "...#..####...", "..#######.##.", "..########...", "..###.####...", "#..........##", ".###########."];
const HURT: &[&str] = &["..........#..", "#........##..", ".##..#..##...", "..##.####....", "...######.##.", ".############", "###.#####.##."];
const KITE: &[&str] = &["........##...", "......####.#.", "....#####.##.", "...#####.###.", "..#####.####.", ".#####.####..", "#####.####...", ".###.###.....", "....##......."];
const SMALL: &[&str] = &["....#....", "...###...", "..#####..", "...###...", "..#####..", ".#######.", "..#####..", "#########", "....#....", "....#...."];
const TALL: &[&str] = &[
    ".....#.....",
    "....###....",
    "...#####...",
    "....###....",
    "...#####...",
    "..#######..",
    "...#####...",
    "..#######..",
    ".#########.",
    "...#####...",
    ".#########.",
    "###########",
    ".....#.....",
    ".....#.....",
];
const ROCK: &[&str] = &[".....###......", "...######.....", "..#########...", ".############.", "##############"];
const PEAK: &[&str] = &[
    "............##..............",
    "..........##..##............",
    "........##......##...##.....",
    "......##..........###..##...",
    "....##..............#....##.",
    "..##......................##",
];
const BIRD_DOWN: &[&str] =
    &["..........#.....", ".........##.....", "........###.##..", ".......####.###.", "......##########", ".###########....", "...########.....", "....######......"];
const BIRD_UP: &[&str] = &[
    "................",
    "............##..",
    "............###.",
    "......##########",
    ".###########....",
    "...########.....",
    "....#######.....",
    "........###.....",
    ".........##.....",
    "..........#.....",
];
const GLYPHS: &[(char, u16)] = &[
    ('0', 0b111101101101111),
    ('1', 0b010110010010111),
    ('2', 0b111001111100111),
    ('3', 0b111001111001111),
    ('4', 0b101101111001001),
    ('5', 0b111100111001111),
    ('6', 0b111100111101111),
    ('7', 0b111001001001001),
    ('8', 0b111101111101111),
    ('9', 0b111101111001111),
    ('A', 0b111101111101101),
    ('C', 0b111100100100111),
    ('E', 0b111100111100111),
    ('G', 0b111100101101111),
    ('H', 0b101101111101101),
    ('I', 0b111010010010111),
    ('K', 0b101101110101101),
    ('L', 0b100100100100111),
    ('M', 0b101111111101101),
    ('O', 0b111101101101111),
    ('P', 0b111101111100100),
    ('R', 0b110101110101101),
    ('S', 0b111100111001111),
    ('T', 0b111010010010010),
    ('U', 0b101101101101111),
    ('V', 0b101101101101010),
    ('Y', 0b101101010010010),
];

struct Inks {
    back: u32,
    ink: u32,
    soft: u32,
}

const ON_DARK: Inks = Inks { back: 0x0f1013, ink: 0xd6d7dc, soft: 0x4a4c55 };
const ON_LIGHT: Inks = Inks { back: 0xffffff, ink: 0x535353, soft: 0xb4b4b4 };

fn beside(left: &[&str], right: &[&str]) -> Vec<String> {
    let high = left.len().max(right.len());
    let row = |thing: &[&str], y: usize| (y + thing.len()).checked_sub(high).map_or_else(|| ".".repeat(thing[0].len()), |at| thing[at].to_owned());
    (0..high).map(|y| row(left, y) + &row(right, y)).collect()
}

fn owned(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| (*row).to_owned()).collect()
}

#[derive(Clone, Copy)]
enum Kind {
    Bird,
    Hurdle(usize),
}

#[derive(Clone, Copy)]
struct Thing {
    kind: Kind,
    x: f64,
    y: f64,
    own: f64,
}

#[derive(Clone, Copy)]
struct Spray {
    x: f64,
    y: f64,
    across: f64,
    down: f64,
    left: f64,
}

struct Flake {
    x: f64,
    y: f64,
    fall: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Ready,
    Run,
    Paused,
    Over,
}

pub struct Kite {
    grid: Grid,
    pub state: State,
    pub best: i32,
    hurdles: [Vec<String>; 5],
    dice: Dice,
    light: bool,
    width: i32,
    clock: f64,
    height: f64,
    speed: f64,
    far: f64,
    next: f64,
    crouch: f64,
    ended: f64,
    things: Vec<Thing>,
    spray: Vec<Spray>,
    peaks: [f64; 4],
    flakes: Vec<Flake>,
}

fn long(words: &str) -> f64 {
    (words.len() * 4 - 1) as f64 * 2.0
}

impl Scene for Kite {
    fn pixel(&self) -> i32 {
        1
    }

    fn grid(&self) -> &Grid {
        &self.grid
    }

    fn resize(&mut self, width: i32) {
        self.width = width;
        self.grid.resize(width);
    }

    fn set_moment(&mut self, _: Moment) {}

    fn set_light(&mut self, light: bool) {
        self.light = light;
    }

    fn press(&mut self, _: f64, _: f64) {
        self.jump();
    }

    fn frame(&mut self, step: f64) {
        self.clock += step;
        if self.state == State::Run && step > 0.0 {
            self.play(step);
        }
        self.draw(step);
    }

    fn game(&mut self) -> Option<&mut Kite> {
        Some(self)
    }
}

impl Kite {
    pub fn new(seed: u32, best: i32) -> Self {
        let mut dice = Dice::new(seed);
        let flakes = (0..46).map(|_| Flake { x: dice.next(), y: dice.next() * GROUND, fall: dice.span(4.0, 9.0) }).collect();
        Self {
            grid: Grid::new(ROWS),
            state: State::Ready,
            best,
            hurdles: [owned(SMALL), owned(ROCK), owned(TALL), beside(SMALL, SMALL), beside(SMALL, TALL)],
            dice,
            light: false,
            width: 0,
            clock: 0.0,
            height: 0.0,
            speed: 0.0,
            far: 0.0,
            next: 0.0,
            crouch: 0.0,
            ended: 0.0,
            things: vec![],
            spray: vec![],
            peaks: [230.0, 520.0, 860.0, 1190.0],
            flakes,
        }
    }

    pub fn score(&self) -> i32 {
        (self.far / 22.0) as i32
    }

    pub fn pause(&mut self) {
        self.crouch = 0.0;
        if self.state == State::Run {
            self.state = State::Paused;
        }
    }

    pub fn jump(&mut self) {
        match self.state {
            State::Paused => self.state = State::Run,
            State::Over if self.clock - self.ended < 0.35 => {}
            State::Ready | State::Over => {
                (self.far, self.height, self.next, self.speed, self.crouch) = (0.0, 0.0, 260.0, LEAP, 0.0);
                self.things.clear();
                self.state = State::Run;
            }
            State::Run if self.height == 0.0 => (self.speed, self.crouch) = (LEAP, 0.0),
            State::Run => {}
        }
    }

    pub fn duck(&mut self) {
        if self.state == State::Run {
            self.crouch = CROUCH;
        }
    }

    fn play(&mut self, step: f64) {
        let pace = (250.0 + self.far * 0.009).min(500.0);
        self.far += pace * step;
        self.crouch = (self.crouch - step).max(0.0);
        if self.height > 0.0 || self.speed > 0.0 {
            self.speed -= step * PULL * if self.crouch > 0.0 { 2.6 } else { 1.0 };
            self.height = (self.height + self.speed * step).max(0.0);
            if self.height == 0.0 {
                self.speed = 0.0;
            }
        }
        if self.far > self.next {
            self.send(pace);
        }
        let low = self.crouch > 0.0 && self.height == 0.0;
        let (top, bottom) = if low { (GROUND - 7.0, GROUND - 1.0) } else { (GROUND - 13.0 - self.height, GROUND - 2.0 - self.height) };
        let mut hurt = false;
        for thing in &mut self.things {
            thing.x -= (pace + thing.own) * step;
            let (right, foot) = match thing.kind {
                Kind::Bird => (thing.x + 14.0, thing.y + 7.0),
                Kind::Hurdle(at) => (thing.x + self.hurdles[at][0].len() as f64 - 2.0, GROUND),
            };
            hurt |= RIDER + 2.0 < right && RIDER + 11.0 > thing.x + 2.0 && top < foot && bottom > thing.y + 2.0;
        }
        if hurt {
            (self.state, self.ended, self.best) = (State::Over, self.clock, self.best.max(self.score()));
        }
        self.things.retain(|thing| thing.x > -40.0);
        for peak in &mut self.peaks {
            *peak -= pace * 0.12 * step;
            if *peak < -40.0 {
                *peak = f64::from(self.width.max(1190)) + self.dice.span(0.0, 260.0);
            }
        }
        if self.height == 0.0 {
            let dice = &mut self.dice;
            for _ in 0..2 {
                let (across, down) = (-dice.span(30.0, 110.0), -dice.span(8.0, 46.0));
                self.spray.push(Spray { x: RIDER + 1.0, y: GROUND - 2.0, across, down, left: dice.span(0.15, 0.4) });
            }
        }
    }

    fn send(&mut self, pace: f64) {
        let (score, x, dice) = (self.score(), f64::from(self.width), &mut self.dice);
        let thing = if score > 300 && dice.next() < 0.22 {
            let y = if dice.next() < 0.5 { GROUND - 19.0 } else { GROUND - 11.0 };
            Thing { kind: Kind::Bird, x, y, own: dice.span(10.0, 40.0) }
        } else {
            let known = match score {
                ..80 => 2.0,
                80..220 => 4.0,
                _ => 5.0,
            };
            let at = (dice.next() * known) as usize;
            Thing { kind: Kind::Hurdle(at), x, y: GROUND - self.hurdles[at].len() as f64, own: 0.0 }
        };
        self.things.push(thing);
        self.next = self.far + pace * self.dice.span(0.85, 1.9);
    }

    fn draw(&mut self, step: f64) {
        let Inks { back, ink, soft } = if self.light { ON_LIGHT } else { ON_DARK };
        let (width, over, grid) = (f64::from(self.width), self.state == State::Over, &mut self.grid);
        grid.fill(0, 0, width, ROWS, back);
        for x in self.peaks {
            grid.stamp(PEAK, x, GROUND - 7.0, soft);
        }
        for flake in &mut self.flakes {
            if !over {
                flake.y = (flake.y + flake.fall * step) % GROUND;
                flake.x = (flake.x - if self.state == State::Run { 0.05 } else { 0.006 } * step + 1.0) % 1.0;
            }
            grid.fill(flake.x * width, flake.y, 1, 1, soft);
        }
        grid.fill(0, GROUND - 1.0, width, 1, ink);
        for at in 0..260 {
            grid.fill(wrap(hash(at) * 2400.0 - self.far, 2400.0), GROUND + (hash(at + 300) * 2.0).floor(), 1.0 + (hash(at + 600) * 4.0).floor(), 1, soft);
        }
        let flaps = (self.clock * 6.0) as i32 % 2 != 0;
        for Thing { kind, x, y, .. } in &self.things {
            match kind {
                Kind::Bird => grid.stamp(if flaps { BIRD_UP } else { BIRD_DOWN }, *x, *y, ink),
                Kind::Hurdle(at) => grid.stamp(&self.hurdles[*at], *x, *y, ink),
            }
        }
        self.rider(step, over, ink, soft);
        self.words(over, back, ink, soft);
    }

    fn rider(&mut self, step: f64, over: bool, ink: u32, soft: u32) {
        let pose = if over {
            HURT
        } else if self.height > 0.0 {
            AIR
        } else if self.crouch > 0.0 {
            LOW
        } else {
            RIDE
        };
        let top = GROUND - 2.0 - pose.len() as f64 - self.height + if over { 1.0 } else { 0.0 };
        for bit in &mut self.spray {
            bit.left -= step;
            bit.x += bit.across * step;
            bit.y = (bit.y + bit.down * step).min(GROUND - 2.0);
            bit.down += 150.0 * step;
        }
        self.spray.retain(|bit| bit.left > 0.0);
        let (clock, grid) = (self.clock, &mut self.grid);
        for Spray { x, y, .. } in &self.spray {
            grid.fill(*x, *y, 1, 1, ink);
        }
        let (x, y) = if over { (RIDER + 24.0, GROUND - 9.0) } else { (RIDER + 31.0 + (clock * 1.7).sin() * 2.0, 2.0 + (clock * 2.3).sin() * 1.5) };
        if !over {
            let from = top + if self.height == 0.0 && self.crouch == 0.0 { 4.0 } else { 2.0 };
            for at in 1..24 {
                let at = f64::from(at);
                grid.fill(RIDER + 12.0 + (x - RIDER - 8.0) * at / 24.0, from + (y + 8.0 - from) * at / 24.0, 1, 1, soft);
            }
        }
        grid.stamp(KITE, x, y, ink);
        grid.stamp(pose, RIDER, top, ink);
    }

    fn words(&mut self, over: bool, back: u32, ink: u32, soft: u32) {
        let (width, score) = (f64::from(self.width), self.score());
        let digits = format!("{score:05}");
        let flash = self.state == State::Run && score >= 100 && score % 100 < 12 && (self.clock * 6.0) as i32 % 2 == 1;
        let roomy = self.width > 500;
        if !flash && roomy {
            write(&mut self.grid, &digits, width - 12.0 - long(&digits), 5.0, ink);
        }
        if self.best > 0 && roomy {
            let best = format!("HI {:05}", self.best);
            write(&mut self.grid, &best, width - 26.0 - long(&digits) - long(&best), 5.0, soft);
        }
        if self.state == State::Run {
            return;
        }
        let said = match self.state {
            _ if over => "G A M E  O V E R",
            State::Paused => "SPACE TO RESUME",
            _ => "CLICK TO PLAY",
        };
        let x = round((width - long(said)) / 2.0);
        self.grid.fill(x - 8.0, 7, long(said) + 16.0, 18, back);
        write(&mut self.grid, said, x, 11.0, ink);
    }
}

fn write(grid: &mut Grid, words: &str, x: f64, y: f64, color: u32) {
    for (at, letter) in words.chars().enumerate() {
        let Some((_, bits)) = GLYPHS.iter().find(|(known, _)| *known == letter) else { continue };
        for bit in (0..15).filter(|bit| bits >> (14 - bit) & 1 == 1) {
            grid.fill(x + (at * 4 + bit % 3) as f64 * 2.0, y + (bit / 3) as f64 * 2.0, 2, 2, color);
        }
    }
}
