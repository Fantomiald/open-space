//! What moves on the Swarm page: the dots of the ground that light up around who works, the wires, the lights that run
//! along them and the rings. Drawn on its own, the page is not built again for it; what rests is drawn apart from what
//! always moves, and only when it changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;

use rune::{Color, El, LineCap, LiveRev, Shape, canvas_with_live};
use snowkite_core::state::swarm::layout::{Curve, HUB, Plan, Point, Scene, Words};
use snowkite_core::state::swarm::people::{Flight, People, Tone};

use super::{Camera, Spring};
use crate::theme::Colors;

/// Between two dots of the ground, and the least on screen.
const GRID: f32 = 20.0;
const TIGHT: f32 = 15.0;
/// How far apart the points a curve is drawn with are, and how many at the most.
const PART: f32 = 6.0;
const PARTS: f32 = 120.0;
/// In seconds: how long a light takes along its wire, and how long a finished pipeline spreads.
const FLIGHT: f64 = 1.2;
const RIPPLE: f64 = 4.0;
/// How far a point of work goes along its wire in a second, and how far it is from the next.
const RUNS: f32 = 46.0;
const APART: f32 = 38.0;
const TAIL: u8 = 16;
/// The points a wire is drawn with while it moves.
const STEPS: u8 = 64;
/// In seconds: a new agent appears, then its wire grows to it, once it is seen; one that leaves fades.
const APPEARS: f64 = 0.26;
const GROWS_AFTER: f64 = 0.14;
const GROWS: f64 = 0.34;
pub const FADES: f64 = 0.22;

/// A wire as points, and how far along it each is.
struct Line {
    points: Vec<Point>,
    along: Vec<f32>,
}

impl Line {
    fn new(curves: &[Curve]) -> Self {
        let at = |curve: &Curve, t: f32| -> Point {
            let left = 1.0 - t;
            let weights = [left.powi(3), 3.0 * left * left * t, 3.0 * left * t * t, t.powi(3)];
            std::array::from_fn(|axis| curve.iter().zip(weights).map(|(point, weight)| point[axis] * weight).sum())
        };
        let start = curves.first().map(|curve| curve[0]);
        let rest = curves.iter().flat_map(|curve| {
            let [from, .., to] = *curve;
            let straight = from[0] == to[0] || from[1] == to[1];
            let parts = if straight { 1 } else { ((to[0] - from[0]).hypot(to[1] - from[1]) / PART).clamp(8.0, PARTS) as u16 };
            (1..=parts).map(move |part| at(curve, f32::from(part) / f32::from(parts)))
        });
        Self::through(start.into_iter().chain(rest).collect())
    }

    fn through(points: Vec<Point>) -> Self {
        let mut along = vec![0.0; points.len()];
        for at in 1..points.len() {
            along[at] = along[at - 1] + (points[at][0] - points[at - 1][0]).hypot(points[at][1] - points[at - 1][1]);
        }
        Self { points, along }
    }

    fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or_default()
    }

    /// The point at `share` of the way, from 0 to 1.
    fn at(&self, share: f32) -> Point {
        if self.points.len() < 2 {
            return self.points.first().copied().unwrap_or_default();
        }
        let wanted = share.clamp(0.0, 1.0) * self.length();
        let next = self.along.partition_point(|along| *along < wanted).clamp(1, self.points.len() - 1);
        let (from, to) = (self.along[next - 1], self.along[next]);
        let part = if to > from { (wanted - from) / (to - from) } else { 0.0 };
        std::array::from_fn(|axis| self.points[next - 1][axis] + (self.points[next][axis] - self.points[next - 1][axis]) * part)
    }

    /// As many points, evenly along it.
    fn sampled(&self) -> Vec<Point> {
        (0..=STEPS).map(|step| self.at(f32::from(step) / f32::from(STEPS))).collect()
    }

    /// Without what is under the two agents it joins.
    fn between(&self, ends: [Option<(Point, f32)>; 2]) -> Self {
        let under = |point: &Point| ends.iter().flatten().any(|(at, size)| (point[0] - at[0]).abs().max((point[1] - at[1]).abs()) < size / 2.0 + 3.0);
        let seen = |point: &Point| !under(point) && point[0].hypot(point[1]) > HUB;
        let edge = |mut out: Point, mut hidden: Point| {
            for _ in 0..12 {
                let middle = mixed(out, hidden, 0.5);
                if seen(&middle) { out = middle } else { hidden = middle }
            }
            out
        };
        let mut points: Vec<Point> = vec![];
        for (at, point) in self.points.iter().enumerate() {
            let before = at.checked_sub(1).map(|at| self.points[at]);
            match (before.filter(|before| seen(before) != seen(point)), seen(point)) {
                (Some(before), true) => points.extend([edge(*point, before), *point]),
                (Some(before), false) => points.push(edge(before, *point)),
                (None, true) => points.push(*point),
                (None, false) => {}
            }
        }
        Self::through(points)
    }
}

/// A wire on its way to another place.
struct Moving {
    speeds: Vec<Point>,
    to: Vec<Point>,
    line: Line,
}

/// A stretch of wire, drawn once however many share it.
struct Stretch {
    /// whom it joins first, and which half of their wire it is
    key: (Option<String>, String, usize),
    line: Rc<Line>,
    moving: Option<Moving>,
    /// the most telling of those it leads to
    tone: Tone,
    /// when it starts to grow, for a new one
    grows: Option<f64>,
    gone: Option<f64>,
    /// how far its points ran
    ran: f32,
}

impl Stretch {
    fn now(&self) -> &Line {
        self.moving.as_ref().map_or(&self.line, |moving| &moving.line)
    }

    fn grown(&self, now: f64) -> f32 {
        self.grows.map_or(1.0, |since| smooth(((now - since) / GROWS) as f32))
    }

    /// It goes to `line`, from where it is and as fast as it goes.
    fn lead(&mut self, line: Rc<Line>) {
        if line.points == self.line.points {
            return;
        }
        let to = line.sampled();
        let (points, speeds) = match self.moving.take() {
            Some(moving) => (moving.line.points, moving.speeds),
            None => (self.line.sampled(), vec![[0.0; 2]; to.len()]),
        };
        self.line = line;
        self.moving = Some(Moving { speeds, to, line: Line::through(points) });
    }

    fn step(&mut self, spring: Spring) {
        let Some(moving) = &mut self.moving else { return };
        let mut near = true;
        for ((at, speed), to) in moving.line.points.iter_mut().zip(&mut moving.speeds).zip(&moving.to) {
            near &= spring.step(at, speed, *to);
        }
        if near {
            self.moving = None;
        } else {
            moving.line = Line::through(std::mem::take(&mut moving.line.points));
        }
    }
}

fn mixed(from: Point, to: Point, part: f32) -> Point {
    std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * part)
}

struct Node {
    id: String,
    at: Point,
    size: f32,
    tone: Tone,
    /// the room of its name, from its middle
    words: [f32; 4],
    /// when it appears, for a new one
    comes: Option<f64>,
    gone: Option<f64>,
    /// so that they do not all turn together
    turn: f32,
}

impl Node {
    fn seen(&self, now: f64) -> f32 {
        appeared(self.comes, now) * faded(self.gone, now)
    }
}

/// How much of a new agent is seen.
pub fn appeared(comes: Option<f64>, now: f64) -> f32 {
    comes.map_or(1.0, |since| smooth(((now - since) / APPEARS) as f32))
}

pub fn faded(gone: Option<f64>, now: f64) -> f32 {
    gone.map_or(1.0, |since| 1.0 - smooth(((now - since) / FADES) as f32))
}

/// Whether one that comes at `since` is there, and its wire too.
pub fn is_there(since: f64, now: f64) -> bool {
    now >= since + GROWS_AFTER + GROWS
}

struct Running {
    line: Rc<Line>,
    flight: Flight,
    since: f64,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Painting {
    pub camera: Camera,
    pub size: Point,
    /// the part no panel covers: its middle is the camera's
    pub middle: Point,
    pub now: f64,
    /// since the last image
    pub since: f32,
}

#[derive(Default)]
struct Drawn {
    lines: HashMap<(Option<String>, String), Rc<Line>>,
    stretches: Vec<Stretch>,
    nodes: Vec<Node>,
    titles: Vec<[f32; 4]>,
    running: Vec<Running>,
    ripples: Vec<f64>,
    wide: f32,
    shown: Painting,
    /// what rests is to be drawn once more
    stale: bool,
}

#[derive(Default)]
pub struct Stage {
    rests: LiveRev,
    moves: LiveRev,
    drawn: RefCell<Drawn>,
}

/// The colours it is drawn in.
#[derive(Clone, Copy)]
pub struct Inks {
    ink: Color,
    work: Color,
    ask: Color,
    ok: Color,
    ko: Color,
}

impl Inks {
    fn of(self, tone: Tone) -> Color {
        match tone {
            Tone::Rest => self.ink,
            Tone::Work => self.work,
            Tone::Ask => self.ask,
            Tone::Ok => self.ok,
            Tone::Ko => self.ko,
        }
    }
}

pub fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn dot(shape: Shape, [x, y]: Point, radius: f32, color: Color) -> Shape {
    shape.rounded_rect([x - radius, y - radius, radius * 2.0, radius * 2.0], radius, color)
}

/// The point at `share` of a turn round a square with soft corners, clockwise from its top.
fn round([x, y]: Point, side: f32, radius: f32, share: f32) -> Point {
    let (half, flat, arc) = (side / 2.0, side - 2.0 * radius, radius * TAU / 4.0);
    let whole = share.rem_euclid(1.0) * 4.0;
    let (quarter, along) = (whole.floor(), whole.fract() * (flat + arc));
    let [over, up] = if along < flat {
        [along - flat / 2.0, -half]
    } else {
        let angle = (along - flat) / radius;
        [flat / 2.0 + radius * angle.sin(), -half + radius * (1.0 - angle.cos())]
    };
    match quarter as u8 {
        0 => [x + over, y + up],
        1 => [x - up, y + over],
        2 => [x - over, y - up],
        _ => [x + up, y - over],
    }
}

impl Stage {
    /// Where the wires go, and what those they lead to are doing. Those there before go to their new place, the new ones
    /// grow once who they lead to is there: `comes` says when that is.
    pub fn wires(&self, plan: &Plan, people: &People, scene: &Scene, comes: impl Fn(&str) -> Option<f64>) {
        let tones: HashMap<&str, Tone> = people.agents().map(|agent| (agent.id.as_str(), agent.tone)).collect();
        let tone_of = |id: &str| tones.get(id).copied().unwrap_or_default();
        let steps = scene.pipelines.iter().flat_map(|one| one.stages.iter().flatten()).map(|step| (step.id.as_str(), step.label));
        let labels: HashMap<&str, f32> = steps.chain(scene.sessions.iter().map(|one| (one.id.as_str(), one.label))).collect();
        let end = |id: &str| plan.spots.get(id).map(|spot| (spot.at, spot.size));
        let mut stretches: Vec<Stretch> = vec![];
        let mut known: HashMap<Vec<i32>, usize> = HashMap::new();
        let mut drawn = self.drawn.borrow_mut();
        let now = drawn.shown.now;
        let mut before: HashMap<_, Stretch> = drawn.stretches.drain(..).map(|one| (one.key.clone(), one)).collect();
        let lines = plan.wires.iter().map(|wire| ((wire.from.clone(), wire.to.clone()), Rc::new(Line::new(&wire.curves)))).collect();
        let old = std::mem::replace(&mut drawn.lines, lines);
        let Drawn { running, lines, .. } = &mut *drawn;
        // a light whose wire goes elsewhere takes off later, or is gone
        running.retain_mut(|one| {
            let key = (one.flight.from.clone(), one.flight.to.clone());
            let same = old.get(&key).zip(lines.get(&key)).is_some_and(|(old, new)| old.points == new.points);
            if !same {
                one.line = Rc::new(Line::through(vec![]));
            }
            same || one.since > now
        });
        for wire in &plan.wires {
            // between two stages of several, each goes through the same point: in two parts
            let halves = if wire.curves.len() == 4 && wire.from.is_some() { vec![&wire.curves[..2], &wire.curves[2..]] } else { vec![&wire.curves[..]] };
            for (half, curves) in halves.into_iter().enumerate() {
                let place = curves.iter().flatten().flatten().map(|value| (value * 10.0).round() as i32).collect();
                let tone = tone_of(&wire.to);
                if let Some(at) = known.get(&place) {
                    let rank = |tone: Tone| [Tone::Ask, Tone::Ko, Tone::Work, Tone::Ok, Tone::Rest].iter().position(|one| *one == tone);
                    let there: &mut Stretch = &mut stretches[*at];
                    there.tone = if rank(tone) < rank(there.tone) { tone } else { there.tone };
                    continue;
                }
                known.insert(place, stretches.len());
                let line = Rc::new(Line::new(curves).between([wire.from.as_deref().and_then(end), end(&wire.to)]));
                let key = (wire.from.clone(), wire.to.clone(), half);
                let one = match before.remove(&key) {
                    Some(mut one) => {
                        one.lead(line);
                        (one.tone, one.gone) = (tone, None);
                        one
                    }
                    None => Stretch { key, line, moving: None, tone, grows: comes(&wire.to).map(|since| since + GROWS_AFTER), gone: None, ran: 0.0 },
                };
                stretches.push(one);
            }
        }
        stretches.extend(before.into_values().map(|one| Stretch { gone: one.gone.or(Some(now)), ..one }));
        drawn.stretches = stretches;
        let mut before: HashMap<String, Node> = drawn.nodes.drain(..).map(|one| (one.id.clone(), one)).collect();
        let node = |agent: &snowkite_core::state::swarm::people::Agent| {
            let spot = plan.spots.get(&agent.id)?;
            let (half, wide) = (spot.size / 2.0, labels.get(agent.id.as_str()).copied().unwrap_or_default() / 2.0);
            let words = match spot.words {
                Words::Under => [-wide, half + 3.0, wide, half + 22.0],
                Words::Over => [-wide, -half - 22.0, wide, -half - 3.0],
                Words::Hidden => [0.0; 4],
            };
            let turn = agent.id.bytes().fold(0_u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(u32::from(byte))) % 100;
            before.remove(&agent.id);
            Some(Node { id: agent.id.clone(), at: spot.at, size: spot.size, tone: agent.tone, words, comes: comes(&agent.id), gone: None, turn: turn as f32 / 100.0 })
        };
        let nodes: Vec<Node> = people.agents().filter_map(node).collect();
        drawn.nodes = nodes;
        drawn.nodes.extend(before.into_values().map(|one| Node { gone: one.gone.or(Some(now)), ..one }));
        let title = |run: &snowkite_core::state::swarm::layout::Pipeline| {
            let title = plan.titles.get(&run.id)?;
            let [x, y] = title.at;
            Some(if title.rightward { [x, y - 16.0, x + run.title, y + 5.0] } else { [x - run.title, y - 16.0, x, y + 5.0] })
        };
        drawn.titles = scene.pipelines.iter().filter_map(title).collect();
        drawn.wide = plan.right.max(-plan.left);
        drawn.stale = true;
    }

    pub fn take_off(&self, flights: Vec<Flight>, finished: bool, now: f64) {
        let mut drawn = self.drawn.borrow_mut();
        // those to someone not placed yet wait for the wires: they are looked up as they are drawn
        for flight in flights {
            let line = drawn.lines.get(&(flight.from.clone(), flight.to.clone())).cloned().unwrap_or_else(|| Rc::new(Line::through(vec![])));
            drawn.running.push(Running { line, flight, since: now + 0.1 });
        }
        if finished {
            drawn.ripples.push(now + FLIGHT);
        }
    }

    /// The image as it is, whole.
    pub fn shape(&self, inks: Inks, still: bool) -> Shape {
        let drawn = self.drawn.borrow();
        drawn.moves(drawn.rests(Shape::new(), inks, still), inks, still)
    }

    /// With nobody at work, a light leaves the mark for one of them, each `turn` another.
    pub fn stroll(&self, turn: usize, now: f64) {
        let mut drawn = self.drawn.borrow_mut();
        let mut ways: Vec<&(Option<String>, String)> = drawn.lines.keys().filter(|way| way.0.is_none()).collect();
        ways.sort();
        let Some((_, to)) = ways.get(turn * 5 % ways.len().max(1)).copied().cloned() else { return };
        let line = drawn.lines[&(None, to.clone())].clone();
        drawn.running.push(Running { line, flight: Flight { from: None, to, back: false, tone: Tone::Rest }, since: now });
    }

    pub fn clear(&self) {
        *self.drawn.borrow_mut() = Drawn::default();
    }

    /// Draws the next image. True when there is something to draw after it.
    pub fn paint(&self, painting: Painting, place: impl Fn(&str) -> Option<Point>) -> bool {
        let mut drawn = self.drawn.borrow_mut();
        let now = painting.now;
        let looked = (drawn.shown.camera, drawn.shown.size, drawn.shown.middle) != (painting.camera, painting.size, painting.middle);
        drawn.shown = painting;
        for node in &mut drawn.nodes {
            node.at = place(&node.id).unwrap_or(node.at);
        }
        let Drawn { lines, running, ripples, nodes, stretches, .. } = &mut *drawn;
        let spring = Spring::new(super::GLIDES, painting.since);
        for one in stretches.iter_mut() {
            one.step(spring);
            one.ran = (one.ran + RUNS * painting.since).rem_euclid(APART);
            one.grows = one.grows.filter(|since| now < since + GROWS);
        }
        let over = |gone: Option<f64>| gone.is_some_and(|since| now > since + FADES);
        stretches.retain(|one| !over(one.gone));
        nodes.retain(|one| !over(one.gone));
        nodes.iter_mut().for_each(|one| one.comes = one.comes.filter(|since| now < since + APPEARS));
        let changing =
            nodes.iter().any(|one| one.comes.is_some() || one.gone.is_some()) || stretches.iter().any(|one| one.moving.is_some() || one.grows.is_some() || one.gone.is_some());
        for one in running.iter_mut().filter(|one| one.since > now || one.line.points.is_empty()) {
            if let Some(line) = lines.get(&(one.flight.from.clone(), one.flight.to.clone())) {
                one.line = line.clone();
            }
            if changing {
                // what takes off waits for its wire to be in its place
                one.since = one.since.max(now + 0.05);
            }
        }
        running.retain(|one| now - one.since < FLIGHT * 1.25);
        ripples.retain(|since| now - since < RIPPLE);
        let works = nodes.iter().any(|node| matches!(node.tone, Tone::Work | Tone::Ask));
        let busy = looked || changing || !running.is_empty() || !ripples.is_empty();
        if std::mem::replace(&mut drawn.stale, busy) || busy {
            self.rests.bump();
        }
        self.moves.bump();
        works || busy
    }
}

impl Drawn {
    fn rests(&self, shape: Shape, inks: Inks, still: bool) -> Shape {
        self.rings(self.wires(self.ground(shape, inks, still), inks), inks, still)
    }

    fn moves(&self, shape: Shape, inks: Inks, still: bool) -> Shape {
        let shape = if still { shape } else { self.turning(self.lights(shape, inks), inks) };
        self.hub(shape, inks, still)
    }

    fn screen(&self, at: Point) -> Point {
        self.shown.camera.to_screen(at, self.shown.middle)
    }

    /// Where along its wire a light is: over 1, it fades where it arrived.
    fn share(&self, one: &Running) -> f32 {
        ((self.shown.now - one.since) / FLIGHT) as f32
    }

    fn head(&self, one: &Running) -> Option<(Point, f32)> {
        let share = self.share(one);
        if share < 0.0 || one.line.points.is_empty() {
            return None;
        }
        let along = smooth(share);
        Some((one.line.at(if one.flight.back { 1.0 - along } else { along }), 1.0 - ((share - 1.0) * 4.0).clamp(0.0, 1.0)))
    }

    /// The dots of the ground, lit by who works, by what goes along the wires and by a pipeline that ends.
    fn ground(&self, mut shape: Shape, inks: Inks, still: bool) -> Shape {
        let Painting { camera, size: [width, height], middle, now, .. } = self.shown;
        if camera.zoom <= 0.0 {
            return shape;
        }
        let mut step = GRID;
        while step * camera.zoom < TIGHT {
            step += GRID / 2.0;
        }
        let first = |axis: usize| ((camera.at[axis] - middle[axis] / 2.0 / camera.zoom) / step).ceil() as i32;
        let (left, top) = (first(0), first(1));
        let many = |room: f32| (room / camera.zoom / step).ceil().max(0.0) as usize;
        let (across, down) = (many(width), many(height));
        let mut lit = vec![(0.0_f32, 0.0_f32, Tone::Rest); across * down];
        let place = |at: f32, from: i32, most: usize| ((at / step).ceil() as i32 - from).clamp(0, most as i32) as usize;
        let mut light = |[x, y]: Point, reach: f32, strong: f32, tone: Tone| {
            let far = reach * 2.24;
            for row in place(y - far, top, down)..place(y + far, top, down) {
                for column in place(x - far, left, across)..place(x + far, left, across) {
                    let (dx, dy) = ((left + column as i32) as f32 * step - x, (top + row as i32) as f32 * step - y);
                    let value = strong * (-(dx * dx + dy * dy) / (reach * reach)).exp();
                    let one = &mut lit[row * across + column];
                    one.0 += value;
                    if value > one.1 {
                        (one.1, one.2) = (value, tone);
                    }
                }
            }
        };
        for node in self.nodes.iter().filter(|node| matches!(node.tone, Tone::Work | Tone::Ask)) {
            light(node.at, node.size * 1.5, if node.tone == Tone::Ask { 0.75 } else { 0.5 } * node.seen(now), node.tone);
        }
        for one in self.running.iter().filter(|_| !still) {
            if let Some((at, strong)) = self.head(one) {
                light(at, 34.0, strong, one.flight.tone);
            }
        }
        // none behind the words nor under an agent
        let mut clear = vec![false; across * down];
        let mut keep = |[x1, y1, x2, y2]: [f32; 4]| {
            for row in place(y1, top, down)..place(y2, top, down) {
                clear[row * across + place(x1, left, across)..row * across + place(x2, left, across).max(place(x1, left, across))].fill(true);
            }
        };
        for node in &self.nodes {
            let ([x, y], half) = (node.at, node.size / 2.0 + 4.0);
            keep([x - half, y - half, x + half, y + half]);
            keep([x + node.words[0], y + node.words[1], x + node.words[2], y + node.words[3]]);
        }
        self.titles.iter().for_each(|title| keep(*title));
        let pace = (self.wide / 2.6).max(260.0);
        let large = camera.zoom.clamp(0.6, 1.3);
        for (at, (sum, best, tone)) in lit.into_iter().enumerate().filter(|(at, _)| !clear[*at]) {
            let point = [(left + (at % across) as i32) as f32 * step, (top + (at / across) as i32) as f32 * step];
            let away = point[0].hypot(point[1]);
            if away < HUB + 4.0 {
                continue;
            }
            let (mut sum, mut best, mut tone) = (sum, best, tone);
            for since in &self.ripples {
                let age = (now - since) as f32;
                let from = (away - age * pace) / 46.0;
                if age > 0.0 && from.abs() < 2.4 {
                    let value = (-from * from).exp() * (1.0 - age / RIPPLE as f32);
                    sum += value;
                    if value > best {
                        (best, tone) = (value, Tone::Ok);
                    }
                }
            }
            let sum = sum.min(1.0);
            let color = if best > 0.06 { inks.of(tone) } else { inks.ink };
            shape = dot(shape, self.screen(point), (0.75 + sum * 2.0) * large, color.alpha(0.13 + sum * 0.5));
        }
        shape
    }

    fn wires(&self, mut shape: Shape, inks: Inks) -> Shape {
        let Painting { camera, now, .. } = self.shown;
        let wide = (1.25 * camera.zoom).clamp(0.9, 1.6);
        for one in &self.stretches {
            let strong = match one.tone {
                Tone::Rest => 0.16,
                Tone::Ko => 0.6,
                _ => 0.38,
            };
            let (line, grown) = (one.now(), one.grown(now));
            if grown <= 0.0 || line.points.len() < 2 {
                continue;
            }
            let points: Vec<Point> = if grown < 1.0 {
                (0..=STEPS).map(|step| self.screen(line.at(grown * f32::from(step) / f32::from(STEPS)))).collect()
            } else {
                line.points.iter().map(|point| self.screen(*point)).collect()
            };
            shape = shape.stroke_with(points, false, wide, LineCap::Round, inks.of(one.tone).alpha(strong * faded(one.gone, now)));
        }
        shape
    }

    /// The points that run to who works, and the lights that pass from one to another.
    fn lights(&self, mut shape: Shape, inks: Inks) -> Shape {
        let zoom = self.shown.camera.zoom.max(0.5);
        for one in self.stretches.iter().filter(|one| one.tone == Tone::Work && one.grows.is_none() && one.gone.is_none()) {
            let line = one.now();
            let length = line.length();
            let mut along = one.ran;
            while along < length {
                let share = along / length;
                let strong = ((share * TAU / 2.0).sin() * 2.0).min(1.0);
                shape = dot(shape, self.screen(line.at(share)), (0.6 + 1.1 * strong) * zoom, inks.work.alpha(0.7 * strong));
                along += APART;
            }
        }
        for one in self.running.iter().filter(|one| !one.line.points.is_empty()) {
            let share = self.share(one);
            if !(0.0..1.0).contains(&share) {
                continue;
            }
            let gap = (6.5 / one.line.length()).min(0.05);
            for at in 0..TAIL {
                let along = smooth(share) - f32::from(at) * gap;
                if along < 0.0 {
                    break;
                }
                let strong = 1.0 - f32::from(at) / f32::from(TAIL);
                let color = if at < 2 { inks.ink.alpha(strong) } else { inks.of(one.flight.tone).alpha(strong * 0.9) };
                let point = one.line.at(if one.flight.back { 1.0 - along } else { along });
                shape = dot(shape, self.screen(point), (0.7 + 2.9 * strong * strong) * zoom, color);
            }
        }
        shape
    }

    /// The ring of each that does something.
    fn rings(&self, mut shape: Shape, inks: Inks, still: bool) -> Shape {
        const ROUND: u8 = 48;
        let Painting { camera, now, .. } = self.shown;
        for node in self.nodes.iter().filter(|node| node.tone != Tone::Rest && (still || node.tone != Tone::Ask)) {
            let (strong, wide) = match node.tone {
                Tone::Work => (0.2, 1.5),
                _ => (0.9, 2.0),
            };
            let (at, side) = (self.screen(node.at), (node.size + 2.0) * camera.zoom);
            let whole: Vec<Point> = (0..ROUND).map(|part| round(at, side, side * 0.25, f32::from(part) / f32::from(ROUND))).collect();
            shape = shape.stroke_with(whole, true, wide * camera.zoom.clamp(0.7, 1.3), LineCap::Round, inks.of(node.tone).alpha(strong * node.seen(now)));
        }
        shape
    }

    /// The light that turns around who works, and the ring that breathes around who waits for the user.
    fn turning(&self, mut shape: Shape, inks: Inks) -> Shape {
        const ROUND: u8 = 48;
        const LIGHT: u8 = 32;
        let Painting { camera, now, .. } = self.shown;
        for node in self.nodes.iter().filter(|node| matches!(node.tone, Tone::Work | Tone::Ask)) {
            let (at, side, seen) = (self.screen(node.at), (node.size + 2.0) * camera.zoom, node.seen(now));
            let (radius, wide) = (side * 0.25, camera.zoom.clamp(0.7, 1.3));
            if node.tone == Tone::Ask {
                let whole: Vec<Point> = (0..ROUND).map(|part| round(at, side, radius, f32::from(part) / f32::from(ROUND))).collect();
                shape = shape.stroke_with(whole, true, 2.0 * wide, LineCap::Round, inks.ask.alpha((0.65 + 0.35 * (now * 3.0).sin() as f32) * seen));
                continue;
            }
            let turn = (now * 0.52) as f32 + node.turn;
            for step in 0..LIGHT {
                let strong = (f32::from(step + 1) / f32::from(LIGHT)).powi(2);
                let color = inks.work.mix(inks.ink, strong * 0.6).alpha(strong * seen);
                shape = dot(shape, round(at, side, radius, turn + f32::from(step) * 0.0095), 0.8 * wide, color);
            }
        }
        shape
    }

    /// Three rings of points around the mark.
    fn hub(&self, mut shape: Shape, inks: Inks, still: bool) -> Shape {
        let Painting { camera, now, .. } = self.shown;
        let beat = self.ripples.iter().map(|since| (now - since) as f32).filter(|age| *age > 0.0).map(|age| 1.0 - age / 1.4).fold(0.0, f32::max);
        let color = if beat > 0.05 { inks.ok } else { inks.work };
        for (ring, many) in [30_u8, 38, 46].into_iter().enumerate() {
            let way = if ring % 2 == 0 { 1.0 } else { -1.0 };
            for at in 0..many {
                let share = f32::from(at) / f32::from(many);
                let front = if still { 0.5 } else { (share - (now * 0.09) as f32 * way).rem_euclid(1.0) };
                let strong = (-((front - 0.5) / 0.17).powi(2)).exp().max(0.1) * (1.0 - ring as f32 * 0.22);
                let (sin, cos) = (share * TAU).sin_cos();
                let far = 32.0 + ring as f32 * 8.0;
                shape = dot(shape, self.screen([cos * far, sin * far]), (0.6 + strong * 1.9) * camera.zoom, color.alpha(0.2 + strong * 0.75));
            }
        }
        shape
    }
}

pub fn inks(colors: &Colors) -> Inks {
    Inks { ink: colors.text, work: colors.working, ask: colors.permission, ok: colors.reply, ko: colors.error }
}

/// The ground and the wires, then what moves, under the agents.
pub fn canvases(stage: &Rc<Stage>, colors: &Colors, still: bool) -> [El; 2] {
    let inks = inks(colors);
    let (rests, moves) = (stage.clone(), stage.clone());
    let rests = canvas_with_live(&stage.rests, move |_, _, shape| rests.drawn.borrow().rests(shape, inks, still));
    let moves = canvas_with_live(&stage.moves, move |_, _, shape| moves.drawn.borrow().moves(shape, inks, still));
    [rests, moves]
}
