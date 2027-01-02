//! Where everyone is on the Swarm page: the pipelines at the left and the right of the mark, the sessions over and under
//! it, each side in layers. What leaves one side keeps its order in every layer, so the wires never cross; one that goes
//! further has a lane of its own between those nearer. Once placed, one stays: who comes takes the place that moves the
//! others least, who leaves leaves a hole, and everyone is laid out again only when that would show them much larger.

use std::collections::HashMap;

/// The room of the mark, from the middle.
pub const HUB: f32 = 52.0;
/// The side of an agent: one of a pipeline, a session at work, one at rest, a sub-agent.
pub const STEP: f32 = 38.0;
pub const SESSION: f32 = 46.0;
pub const CALM: f32 = 32.0;
pub const HELPER: f32 = 24.0;
/// How far under an agent, or over it, its name goes.
pub const LABEL: f32 = 24.0;
/// The line of the name of a pipeline.
pub const TITLE: f32 = 18.0;

const BEND: f32 = 54.0;
const STACK: f32 = 80.0;
const LANE: f32 = 16.0;
const RUN: f32 = 34.0;
const MARGIN: f32 = 60.0;
/// The largest it is drawn: a layout that could be shown larger is no better.
pub const WHOLE: f32 = 1.5;
/// Everyone stays as placed while that shows them at least this large, beside the best way.
const KEPT: f32 = 0.7;
/// How many sub-agents to a row.
const ROW: usize = 4;
/// With no more sessions at work than that, each has the room of a first row of sub-agents before it has any.
const ROOMY: usize = 12;
const MOST_LAYERS: usize = 5;
/// More new ones at once, and everyone is laid out anew.
const MOST_NEW: usize = 8;
/// The place where something new is started.
pub const NEW: &str = "+";

pub type Point = [f32; 2];
/// A curve: where it starts, its two handles, where it ends.
pub type Curve = [Point; 4];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    pub id: String,
    /// how wide its name is
    pub label: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pipeline {
    pub id: String,
    /// how wide its name is
    pub title: f32,
    /// nobody works there: it gives the places near the mark to the others
    pub calm: bool,
    /// the first one is its lead, alone
    pub stages: Vec<Vec<Step>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    pub id: String,
    /// how wide its name is; 0: none is written
    pub label: f32,
    pub calm: bool,
    /// the ids of its sub-agents
    pub helpers: Vec<String>,
}

impl Session {
    pub fn size(&self) -> f32 {
        if self.calm { CALM } else { SESSION }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub pipelines: Vec<Pipeline>,
    pub sessions: Vec<Session>,
    /// no name of the user's is written: everyone comes closer
    pub unnamed: bool,
}

/// Where one was placed: its side, its rank there, its layer, and where it or its wire is across in each layer up to it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Seat {
    side: usize,
    rank: usize,
    layer: usize,
    across: Vec<f32>,
}

/// The room a side takes: what is before each layer and how deep it is, and how far it spreads.
#[derive(Debug, Clone, Default, PartialEq)]
struct Side {
    tracks: Vec<[f32; 2]>,
    half: f32,
    far: f32,
}

/// What the next layout keeps of this one.
#[derive(Debug, Clone, Default, PartialEq)]
struct Memory {
    seats: HashMap<String, Seat>,
    sessions: [Side; 2],
    pipelines: [Side; 2],
    column: f32,
    /// the place of each sub-agent of a session, those left free too
    helpers: HashMap<String, Vec<Option<String>>>,
    unnamed: bool,
}

impl Memory {
    /// Everyone on the same side, in the same order and layer, with none of the room they had.
    fn closer(&self) -> Self {
        let seats = self.seats.iter().map(|(id, seat)| (id.clone(), Seat { across: vec![], ..seat.clone() })).collect();
        Self { seats, ..Self::default() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    Over,
    Under,
    /// said only when it is pointed at
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: Point,
    pub size: f32,
    pub words: Words,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    /// none: the mark
    pub from: Option<String>,
    pub to: String,
    pub curves: Vec<Curve>,
}

/// The name of a pipeline: its end nearest the mark, and whether it goes on to the right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Title {
    pub at: Point,
    pub rightward: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub spots: HashMap<String, Spot>,
    pub wires: Vec<Wire>,
    pub titles: HashMap<String, Title>,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    memory: Memory,
}

impl Plan {
    /// The zoom at which the whole of it is in a view of this size.
    pub fn fit(&self, [width, height]: Point) -> f32 {
        (width / (self.right - self.left + MARGIN)).min(height / (self.bottom - self.top + MARGIN))
    }

    pub fn middle(&self) -> Point {
        [f32::midpoint(self.left, self.right), f32::midpoint(self.top, self.bottom)]
    }

    fn area(&self) -> f32 {
        (self.right - self.left) * (self.bottom - self.top)
    }

    fn reach(&mut self, [x, y]: Point) {
        (self.left, self.right) = (self.left.min(x), self.right.max(x));
        (self.top, self.bottom) = (self.top.min(y), self.bottom.max(y));
    }
}

fn bend(from: Point, to: Point) -> Curve {
    let handle = (to[0] - from[0]) * 0.55;
    [from, [from[0] + handle, from[1]], [to[0] - handle, to[1]], to]
}

fn straight(from: Point, to: Point) -> Curve {
    let part = |share: f32| [from[0] + (to[0] - from[0]) * share, from[1] + (to[1] - from[1]) * share];
    [from, part(1.0 / 3.0), part(2.0 / 3.0), to]
}

/// The places nearest those wanted, in the same order, where things of these sizes do not touch.
fn settle(wanted: &[f32], sizes: &[f32]) -> Vec<f32> {
    let mut shifts = Vec::with_capacity(sizes.len());
    let mut sum = 0.0;
    for (at, size) in sizes.iter().enumerate() {
        if at > 0 {
            sum += f32::midpoint(sizes[at - 1], *size);
        }
        shifts.push(sum);
    }
    let mut blocks: Vec<(f32, usize)> = Vec::new();
    for (wanted, shift) in wanted.iter().zip(&shifts) {
        let mut block = (wanted - shift, 1);
        while let Some(last) = blocks.last().copied().filter(|last| last.0 / last.1 as f32 > block.0 / block.1 as f32) {
            blocks.pop();
            block = (last.0 + block.0, last.1 + block.1);
        }
        blocks.push(block);
    }
    let middles = blocks.into_iter().flat_map(|(total, count)| std::iter::repeat_n(total / count as f32, count));
    middles.zip(shifts).map(|(middle, shift)| middle + shift).collect()
}

/// What is placed on one side: how much room it takes across the way out, and along it.
trait Box {
    fn cross(&self) -> f32;
    fn deep(&self) -> f32;
    fn calm(&self) -> bool;
    /// how far from the middle of its room its wire comes in
    fn shift(&self) -> f32 {
        0.0
    }
}

/// One of a side, in its order there: its layer, and where it was across.
struct Slot<'a, T> {
    item: &'a T,
    layer: usize,
    before: &'a [f32],
}

struct Placed<'a, T> {
    item: &'a T,
    layer: usize,
    before: &'a [f32],
    rows: Vec<f32>,
    path: Vec<Curve>,
    /// how far out it starts, and where it is across
    out: f32,
    across: f32,
}

struct Fan<'a, T> {
    placed: Vec<Placed<'a, T>>,
    side: Side,
}

/// How the wires of a side go out.
#[derive(Clone, Copy)]
struct Way {
    start: f32,
    /// between two wires as they leave, at most
    port: f32,
    /// the room a layer is given to spread: at least, by how far its wires move, at most
    least: f32,
    slope: f32,
    most: f32,
}

/// The order of what leaves one side, and its layer: those at work in the first ones.
fn arranged(calm: &[bool], layers: usize) -> Vec<(usize, usize)> {
    let many = calm.len();
    let size = many.div_ceil(layers).max(1);
    let mut ranked: Vec<usize> = (0..many).collect();
    ranked.sort_by_key(|at| calm[*at]);
    let place = |(rank, at): (usize, usize)| {
        let (layer, turn) = (rank / size, rank % size);
        let here = size.min(many - layer * size);
        // from the middle out, one side then the other
        let middle = here.saturating_sub(1) / 2;
        let slot = if turn % 2 == 1 { middle + turn.div_ceil(2) } else { middle - turn / 2 };
        ((slot as f32 + 0.5) / here as f32 + layer as f32 * 1e-4, (at, layer))
    };
    let mut ordered: Vec<(f32, (usize, usize))> = ranked.into_iter().enumerate().map(place).collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    ordered.into_iter().map(|one| one.1).collect()
}

/// Where each would be across: where it was, a new one right beside its neighbour; all around the middle when all are new.
fn wanted(before: &[Option<f32>], sizes: &[f32]) -> Vec<f32> {
    let Some(first) = before.iter().position(Option::is_some) else {
        let mut run = -sizes.iter().sum::<f32>() / 2.0;
        let next = |size: &f32| {
            run += size;
            run - size / 2.0
        };
        return sizes.iter().map(next).collect();
    };
    let mut all = vec![0.0; sizes.len()];
    for at in first..sizes.len() {
        all[at] = before[at].unwrap_or_else(|| all[at - 1] + f32::midpoint(sizes[at - 1], sizes[at]));
    }
    for at in (0..first).rev() {
        all[at] = all[at + 1] - f32::midpoint(sizes[at], sizes[at + 1]);
    }
    all
}

/// Lays what leaves one side out, each in its layer. `held`: the room the side took already, never given back.
fn fan<'a, T: Box>(slots: Vec<Slot<'a, T>>, way: Way, held: &Side) -> Fan<'a, T> {
    let layers = slots.iter().map(|slot| slot.layer + 1).max().unwrap_or_default();
    let middle = (slots.len() as f32 - 1.0) / 2.0;
    let port = way.port.min(76.0 / slots.len().max(1) as f32);
    let place =
        |(at, Slot { item, layer, before }): (usize, Slot<'a, T>)| Placed { item, layer, before, rows: vec![], path: vec![], out: 0.0, across: (at as f32 - middle) * port };
    let mut placed: Vec<Placed<T>> = slots.into_iter().enumerate().map(place).collect();
    let (mut out, mut side) = (way.start, Side { tracks: vec![], half: held.half, far: 0.0 });
    for layer in 0..layers {
        let mut here: Vec<&mut Placed<T>> = placed.iter_mut().filter(|one| one.layer >= layer).collect();
        let sizes: Vec<f32> = here.iter().map(|one| if one.layer == layer { one.item.cross() } else { LANE }).collect();
        let before: Vec<Option<f32>> = here.iter().map(|one| one.before.get(layer).copied()).collect();
        let fresh = before.iter().all(Option::is_none);
        let wanted = if layer > 0 && fresh { here.iter().map(|one| one.across).collect() } else { wanted(&before, &sizes) };
        let next = settle(&wanted, &sizes);
        let far = next.iter().zip(&here).map(|(to, one)| (to - one.across).abs()).fold(0.0, f32::max);
        let [gap, deep] = held.tracks.get(layer).copied().unwrap_or_default();
        // a little steeper moves nobody
        let gap = (far * way.slope * if gap > 0.0 { 0.7 } else { 1.0 }).clamp(way.least, way.most).max(gap);
        let deep = here.iter().filter(|one| one.layer == layer).map(|one| one.item.deep()).fold(deep, f32::max);
        for ((one, to), size) in here.iter_mut().zip(next).zip(sizes) {
            let own = one.layer == layer;
            let shift = if own { one.item.shift() } else { 0.0 };
            one.path.push(bend([out, one.across], [out + gap, to + shift]));
            one.rows.push(to);
            if own {
                side.half = side.half.max(to.abs() + size / 2.0);
                (one.out, one.across) = (out + gap, to + shift);
            } else {
                one.across = to;
                one.path.push(straight([out + gap, to], [out + gap + deep, to]));
            }
        }
        side.tracks.push([gap, deep]);
        out += gap + deep;
    }
    side.tracks.extend(held.tracks.iter().skip(layers));
    side.far = way.start + side.tracks.iter().flatten().sum::<f32>();
    Fan { placed, side }
}

struct PipelineBox<'a> {
    of: &'a Pipeline,
    /// where each stage is along the way, and how much its words take on each side of it
    along: Vec<f32>,
    clear: Vec<f32>,
    title: f32,
    cross: f32,
    shift: f32,
    deep: f32,
}

impl Box for PipelineBox<'_> {
    fn cross(&self) -> f32 {
        self.cross
    }
    fn deep(&self) -> f32 {
        self.deep
    }
    fn calm(&self) -> bool {
        self.of.calm
    }
    fn shift(&self) -> f32 {
        self.shift
    }
}

/// Where the agents of a stage of `many` are across.
fn row(at: usize, many: usize) -> f32 {
    (at as f32 - (many as f32 - 1.0) / 2.0) * STACK
}

impl<'a> PipelineBox<'a> {
    fn new(of: &'a Pipeline) -> Self {
        let stages = &of.stages;
        let clear: Vec<f32> = stages.iter().map(|stage| stage.iter().map(|step| step.label).fold(STEP, f32::max) / 2.0 + 5.0).collect();
        let mut along = vec![0.0];
        for at in 1..stages.len() {
            let gap = match (stages[at - 1].len() > 1, stages[at].len() > 1) {
                (true, true) => BEND * 2.0,
                (false, false) => 12.0,
                _ => BEND,
            };
            along.push(along[at - 1] + clear[at - 1] + clear[at] + gap);
        }
        let named = |at: usize| stages[at].iter().any(|step| step.label > 0.0);
        let top = |at: usize| {
            let first = row(0, stages[at].len());
            first - STEP / 2.0 - if first < 0.0 && named(at) { LABEL } else { 0.0 }
        };
        let foot = |at: usize| {
            let last = row(stages[at].len() - 1, stages[at].len());
            last + STEP / 2.0 + if last >= 0.0 && named(at) { LABEL } else { 0.0 }
        };
        let under = (0..stages.len()).take_while(|at| along[*at] - clear[*at] - STEP / 2.0 < of.title + 10.0);
        let title = under.map(top).fold(f32::INFINITY, f32::min) - 14.0;
        let up = (0..stages.len()).map(top).fold(if of.title > 0.0 { title - TITLE } else { 0.0 }, f32::min);
        let down = (0..stages.len()).map(foot).fold(f32::NEG_INFINITY, f32::max);
        let last = along[stages.len() - 1] + clear[stages.len() - 1] - STEP / 2.0;
        let deep = RUN + STEP + last.max(of.title - STEP / 2.0) + 14.0;
        Self { of, along, clear, title, cross: down - up + 18.0, shift: -f32::midpoint(up, down), deep }
    }
}

/// The place of a sub-agent, taken or not.
struct Helper(Option<String>);

impl Box for Helper {
    fn cross(&self) -> f32 {
        HELPER + 16.0
    }
    fn deep(&self) -> f32 {
        HELPER + 4.0
    }
    fn calm(&self) -> bool {
        false
    }
}

struct SessionBox<'a> {
    of: &'a Session,
    helpers: Vec<Helper>,
    /// how far from its middle its helpers start
    out: f32,
    before: f32,
    cross: f32,
    deep: f32,
}

impl Box for SessionBox<'_> {
    fn cross(&self) -> f32 {
        self.cross
    }
    fn deep(&self) -> f32 {
        self.deep
    }
    fn calm(&self) -> bool {
        self.of.calm
    }
}

impl<'a> SessionBox<'a> {
    /// `places`: those of its sub-agents.
    fn new(of: &'a Session, down: bool, places: &[Option<String>]) -> Self {
        // as large at rest as at work: resting moves nobody
        let size = if of.id == NEW { CALM } else { SESSION };
        let words = |here: bool| if here && of.label > 0.0 { LABEL } else { 0.0 };
        let (out, before) = (size / 2.0 + words(down) + 3.0, size / 2.0 + words(!down) + 4.0);
        let helpers = places.iter().cloned().map(Helper).collect();
        let mut made = Self { of, helpers, out, before, cross: of.label.max(size), deep: before + out + 14.0 };
        if !made.helpers.is_empty() {
            let side = made.fan().side;
            (made.cross, made.deep) = (made.cross.max(side.half * 2.0), before + side.far + 14.0);
        }
        made.cross += 22.0;
        made
    }

    fn fan(&self) -> Fan<'_, Helper> {
        let order = arranged(&vec![false; self.helpers.len()], self.helpers.len().div_ceil(ROW));
        let slots = order.into_iter().map(|(at, layer)| Slot { item: &self.helpers[at], layer, before: &[] }).collect();
        fan(slots, Way { start: self.out, port: 0.0, least: 30.0, slope: 0.5, most: 46.0 }, &Side::default())
    }
}

/// The places of the sub-agents of each session: one keeps its own, a new one takes the first free.
fn places(scene: &Scene, before: &Memory) -> HashMap<String, Vec<Option<String>>> {
    let roomy = !scene.unnamed && scene.sessions.iter().filter(|session| !session.calm).count() <= ROOMY;
    let of = |session: &Session| {
        let mut places = before.helpers.get(&session.id).cloned().unwrap_or_default();
        for place in &mut places {
            place.take_if(|id| !session.helpers.contains(id));
        }
        for id in &session.helpers {
            if places.iter().flatten().any(|one| one == id) {
                continue;
            }
            if let Some(free) = places.iter_mut().find(|place| place.is_none()) {
                *free = Some(id.clone());
            } else {
                places.push(Some(id.clone()));
            }
        }
        let many = places.len().next_multiple_of(ROW).max(if roomy && !session.calm { ROW } else { 0 });
        places.resize(many, None);
        (session.id.clone(), places)
    };
    scene.sessions.iter().map(of).collect()
}

/// Who is on each side, in order: which one, and its layer.
type Order = [Vec<(usize, usize)>; 2];

/// What goes out on two sides: the pipelines, or the sessions.
struct Group<'a, T> {
    ids: Vec<&'a str>,
    /// each as it is on either side
    boxes: [Vec<T>; 2],
    way: Way,
}

impl<'a, T: Box> Group<'a, T> {
    fn fan<'b>(&'b self, order: &[(usize, usize)], side: usize, seats: &'b HashMap<String, Seat>, held: &Side) -> Fan<'b, T> {
        let slot = |(at, layer): &(usize, usize)| {
            let before = seats.get(self.ids[*at]).map(|seat| seat.across.as_slice()).unwrap_or_default();
            Slot { item: &self.boxes[side][*at], layer: *layer, before }
        };
        fan(order.iter().map(slot).collect(), self.way, held)
    }

    /// Everyone laid out anew in `layers`, whoever was where.
    fn anew(&self, layers: usize) -> Order {
        let (mut sides, mut sums) = ([vec![], vec![]], [0.0, 0.0]);
        for (at, one) in self.boxes[0].iter().enumerate() {
            let side = usize::from(sums[0] > sums[1]);
            sums[side] += one.cross();
            sides[side].push(at);
        }
        sides.map(|side| {
            let calm: Vec<bool> = side.iter().map(|at| self.boxes[0][*at].calm()).collect();
            arranged(&calm, layers).into_iter().map(|(at, layer)| (side[at], layer)).collect()
        })
    }

    /// Everyone where they were, a new one where it moves the others and spreads the whole the least, the mark in its
    /// middle. `wide` and `long`:
    /// what a point more across, and along the way out, counts; `floor`: how far across there is room anyway.
    fn kept(&self, seats: &HashMap<String, Seat>, held: &[Side; 2], [wide, long]: [f32; 2], floor: f32) -> Option<Order> {
        let mut order: Order = [vec![], vec![]];
        let (known, new): (Vec<usize>, Vec<usize>) = (0..self.ids.len()).partition(|at| seats.contains_key(self.ids[*at]));
        if new.len() > MOST_NEW || new.len() > 2 && new.len() * 2 > known.len() {
            return None;
        }
        for at in known {
            let seat = &seats[self.ids[at]];
            order[seat.side].push((at, seat.layer));
        }
        for side in &mut order {
            side.sort_by_key(|(at, _)| seats[self.ids[*at]].rank);
        }
        for at in new {
            let now = [0, 1].map(|side| self.fan(&order[side], side, seats, &held[side]).side);
            let room = |sides: [&Side; 2]| sides[0].half.max(sides[1].half).max(floor) * 2.0 * wide + sides[0].far.max(sides[1].far) * 2.0 * long;
            let (mut best, mut least) = (None, f32::INFINITY);
            for side in [0, 1] {
                let deepest = order[side].iter().map(|one| one.1 + 1).max().unwrap_or_default().min(MOST_LAYERS - 1);
                for (layer, rank) in (0..=deepest).flat_map(|layer| (0..=order[side].len()).map(move |rank| (layer, rank))) {
                    let mut tried = order[side].clone();
                    tried.insert(rank, (at, layer));
                    let fan = self.fan(&tried, side, seats, &held[side]);
                    let moved: f32 = fan.placed.iter().map(|one| one.before.iter().zip(&one.rows).map(|(from, to)| (from - to).abs()).fold(0.0, f32::max)).sum();
                    let sides = if side == 0 { [&fan.side, &now[1]] } else { [&now[0], &fan.side] };
                    let away = fan.placed[rank].out.hypot(fan.placed[rank].across);
                    let cost = moved + (room(sides) - room([&now[0], &now[1]])) * 2.0 + away * 0.2;
                    if cost < least {
                        (best, least) = (Some((side, rank, layer)), cost);
                    }
                }
            }
            let (side, rank, layer) = best?;
            order[side].insert(rank, (at, layer));
        }
        Some(order)
    }

    /// Where everyone is now, for the next time.
    fn seated(&self, side: usize, order: &[(usize, usize)], fan: &Fan<T>, seats: &mut HashMap<String, Seat>) {
        for (rank, ((at, layer), one)) in order.iter().zip(&fan.placed).enumerate() {
            seats.insert(self.ids[*at].to_owned(), Seat { side, rank, layer: *layer, across: one.rows.clone() });
        }
    }
}

fn session_group<'a>(scene: &'a Scene, places: &HashMap<String, Vec<Option<String>>>) -> Group<'a, SessionBox<'a>> {
    let on = |down: bool| scene.sessions.iter().map(|session| SessionBox::new(session, down, &places[&session.id])).collect();
    let way = Way { start: HUB + 6.0, port: 12.0, least: 62.0, slope: 0.32, most: 190.0 };
    Group { ids: scene.sessions.iter().map(|session| session.id.as_str()).collect(), boxes: [on(false), on(true)], way }
}

fn pipeline_group(scene: &Scene) -> Group<'_, PipelineBox<'_>> {
    let drawn = || scene.pipelines.iter().filter(|pipeline| !pipeline.stages.is_empty() && pipeline.stages.iter().all(|stage| !stage.is_empty()));
    let way = Way { start: HUB, port: 15.0, least: 84.0, slope: 0.42, most: 210.0 };
    Group { ids: drawn().map(|pipeline| pipeline.id.as_str()).collect(), boxes: [0, 1].map(|_| drawn().map(PipelineBox::new).collect()), way }
}

/// Draws everyone where `sessions` and `pipelines` say, with what is kept from `before`.
fn build(sessions: (&Group<SessionBox>, &Order), pipelines: (&mut Group<PipelineBox>, &Order), before: &Memory) -> Plan {
    let edge = HUB + 30.0;
    let mut plan = Plan { left: -edge, top: -edge, right: edge, bottom: edge, ..Plan::default() };
    let mut kept = Memory { column: before.column.max(HUB), ..Memory::default() };
    let (group, orders) = sessions;
    for (side, (order, sign)) in orders.iter().zip([-1.0, 1.0]).enumerate() {
        let fan = group.fan(order, side, &before.seats, &before.sessions[side]);
        group.seated(side, order, &fan, &mut kept.seats);
        kept.sessions[side] = fan.side.clone();
        if order.is_empty() {
            continue;
        }
        kept.column = kept.column.max(fan.side.half + 6.0);
        for one in &fan.placed {
            lay_session(&mut plan, one, sign);
        }
        plan.reach([-fan.side.half, fan.side.far * sign]);
        plan.reach([fan.side.half, fan.side.far * sign]);
    }
    let (group, orders) = pipelines;
    group.way.start = kept.column;
    for (side, (order, sign)) in orders.iter().zip([-1.0, 1.0]).enumerate() {
        let fan = group.fan(order, side, &before.seats, &before.pipelines[side]);
        group.seated(side, order, &fan, &mut kept.seats);
        kept.pipelines[side] = fan.side.clone();
        if order.is_empty() {
            continue;
        }
        for one in &fan.placed {
            lay_pipeline(&mut plan, one, sign);
        }
        plan.reach([fan.side.far * sign, -fan.side.half]);
        plan.reach([fan.side.far * sign, fan.side.half]);
    }
    plan.memory = kept;
    plan
}

fn lay_session(plan: &mut Plan, one: &Placed<SessionBox>, side: f32) {
    let held = one.item;
    let turn = |curve: &Curve| curve.map(|[out, across]| [across, out * side]);
    let at = [one.across, (one.out + held.before) * side];
    let words = if held.of.label > 0.0 { Words::Under } else { Words::Hidden };
    plan.spots.insert(held.of.id.clone(), Spot { at, size: held.of.size(), words });
    let start = one.path[0][0];
    let inside = straight([0.0, start[1]], start);
    plan.wires.push(Wire { from: None, to: held.of.id.clone(), curves: std::iter::once(&inside).chain(&one.path).map(turn).collect() });
    if held.helpers.is_empty() {
        return;
    }
    for helper in &held.fan().placed {
        let Some(id) = &helper.item.0 else { continue };
        let spot = [at[0] + helper.across, at[1] + (helper.out + HELPER / 2.0) * side];
        plan.spots.insert(id.clone(), Spot { at: spot, size: HELPER, words: Words::Hidden });
        let curves = helper.path.iter().map(|curve| turn(curve).map(|[x, y]| [at[0] + x, at[1] + y])).collect();
        plan.wires.push(Wire { from: Some(held.of.id.clone()), to: id.clone(), curves });
    }
}

fn lay_pipeline(plan: &mut Plan, one: &Placed<PipelineBox>, side: f32) {
    let (held, stages) = (one.item, &one.item.of.stages);
    let turn = |curve: &Curve| curve.map(|[x, y]| [x * side, y]);
    let (edge, first) = (one.out + RUN, one.out + RUN + STEP / 2.0);
    for (at, stage) in stages.iter().enumerate() {
        for (place, step) in stage.iter().enumerate() {
            let across = row(place, stage.len());
            let words = if across < 0.0 { Words::Over } else { Words::Under };
            plan.spots.insert(step.id.clone(), Spot { at: [(first + held.along[at]) * side, one.across + across], size: STEP, words });
        }
    }
    let start = one.path[0][0];
    let (inside, arrives) = (straight([0.0, start[1]], start), straight([one.out, one.across], [first, one.across]));
    let curves = std::iter::once(&inside).chain(&one.path).chain([&arrives]).map(turn).collect();
    plan.wires.push(Wire { from: None, to: stages[0][0].id.clone(), curves });
    for (at, pair) in stages.windows(2).enumerate() {
        let (from, to) = (first + held.along[at], first + held.along[at + 1]);
        let (leaves, comes) = (from + held.clear[at], to - held.clear[at + 1]);
        let middle = [leaves + BEND, one.across];
        let many = pair[0].len() > 1 && pair[1].len() > 1;
        for (place, before) in pair[0].iter().enumerate() {
            let y = one.across + row(place, pair[0].len());
            for (next, after) in pair[1].iter().enumerate() {
                let end = one.across + row(next, pair[1].len());
                let out = straight([from, y], [leaves, y]);
                let into = straight([comes, end], [to, end]);
                let curves = if many { vec![out, bend([leaves, y], middle), bend(middle, [comes, end]), into] } else { vec![out, bend([leaves, y], [comes, end]), into] };
                plan.wires.push(Wire { from: Some(before.id.clone()), to: after.id.clone(), curves: curves.iter().map(turn).collect() });
            }
        }
    }
    plan.titles.insert(held.of.id.clone(), Title { at: [edge * side, one.across + held.title], rightward: side > 0.0 });
}

/// Everyone as `before` had them, the new ones among them; none when there is nothing to keep.
fn keep(scene: &Scene, [width, height]: Point, before: &Memory, places: &HashMap<String, Vec<Option<String>>>) -> Option<Plan> {
    let (sessions, mut pipelines) = (session_group(scene, places), pipeline_group(scene));
    if !sessions.ids.iter().chain(&pipelines.ids).any(|id| *id != NEW && before.seats.contains_key(*id)) {
        return None;
    }
    let narrow = height / width.max(1.0);
    let session_order = sessions.kept(&before.seats, &before.sessions, [narrow, 1.0], 0.0)?;
    pipelines.way.start = before.column;
    let tall = before.sessions[0].far.max(before.sessions[1].far);
    let pipeline_order = pipelines.kept(&before.seats, &before.pipelines, [1.0, narrow], tall)?;
    Some(build((&sessions, &session_order), (&mut pipelines, &pipeline_order), before))
}

/// Of the ways to lay everyone out anew, the largest on screen, then the most compact.
fn anew(scene: &Scene, view: Point, places: &HashMap<String, Vec<Option<String>>>) -> Plan {
    let (sessions, mut pipelines) = (session_group(scene, places), pipeline_group(scene));
    let ways = |count: usize, most: usize| 1..=count.clamp(1, most);
    let session_orders: Vec<Order> = ways(sessions.ids.len(), MOST_LAYERS).map(|layers| sessions.anew(layers)).collect();
    let pipeline_orders: Vec<Order> = ways(pipelines.ids.len(), 4).map(|layers| pipelines.anew(layers)).collect();
    let mut all: Vec<(f32, Plan)> = vec![];
    for pipeline_order in &pipeline_orders {
        for session_order in &session_orders {
            let plan = build((&sessions, session_order), (&mut pipelines, pipeline_order), &Memory::default());
            all.push((plan.fit(view), plan));
        }
    }
    let most = all.iter().map(|one| one.0).fold(0.0, f32::max);
    let good = all.into_iter().filter(|one| one.0 >= most * 0.97);
    good.min_by(|a, b| a.1.area().total_cmp(&b.1.area())).map(|one| one.1).unwrap_or_default()
}

/// Where everyone is in a view of this size. `before`: where they were, left alone as long as that shows them well.
pub fn layout(scene: &Scene, view: Point, before: Option<&Plan>) -> Plan {
    let kept = before.and_then(|plan| {
        let memory = if plan.memory.unnamed == scene.unnamed { plan.memory.clone() } else { plan.memory.closer() };
        let places = places(scene, &memory);
        Some((keep(scene, view, &memory, &places)?, places))
    });
    let places = places(scene, &Memory::default());
    let fresh = anew(scene, view, &places);
    let (mut plan, places) = match kept {
        Some(kept) if kept.0.fit(view).min(WHOLE) >= fresh.fit(view).min(WHOLE) * KEPT => kept,
        _ => (fresh, places),
    };
    (plan.memory.helpers, plan.memory.unnamed) = (places, scene.unnamed);
    plan
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f32 {
            self.0 = self.0 * 16_807 % 2_147_483_647;
            self.0 as f32 / 2_147_483_647.0
        }
        fn pick(&mut self, from: usize, to: usize) -> usize {
            from + (self.next() * (to - from + 1) as f32) as usize
        }
        fn size(&mut self, from: usize, to: usize) -> f32 {
            self.pick(from, to) as f32
        }
    }

    fn scene(random: &mut Random) -> Scene {
        let (big, mut id) = (random.next() < 0.25, 0);
        let mut named = || {
            id += 1;
            format!("n{id}")
        };
        let pipelines = (0..random.pick(0, if big { 20 } else { 8 }))
            .map(|at| Pipeline {
                id: format!("p{at}"),
                title: random.size(40, 170),
                calm: random.next() < 0.5,
                stages: (0..random.pick(1, 7))
                    .map(|stage| (0..if stage > 0 { random.pick(1, 4) } else { 1 }).map(|_| Step { id: named(), label: random.size(20, 120) }).collect())
                    .collect(),
            })
            .collect();
        let sessions = (0..random.pick(0, if big { 45 } else { 14 }))
            .map(|_| {
                let calm = random.next() < 0.5;
                let helpers = if calm { 0 } else { random.pick(0, 9) };
                Session { id: named(), label: random.size(40, 130), calm, helpers: (0..helpers).map(|_| named()).collect() }
            })
            .collect();
        Scene { pipelines, sessions, unnamed: false }
    }

    /// What nothing else may touch: a name, and its left, top, right and bottom.
    fn held(scene: &Scene, plan: &Plan) -> Vec<(String, bool, [f32; 4])> {
        let steps = scene.pipelines.iter().flat_map(|one| one.stages.iter().flatten()).map(|step| (step.id.as_str(), step.label));
        let labels: HashMap<&str, f32> = steps.chain(scene.sessions.iter().map(|one| (one.id.as_str(), one.label))).collect();
        let mut all = vec![];
        for (id, spot) in &plan.spots {
            let ([x, y], half) = (spot.at, spot.size / 2.0);
            all.push((id.clone(), true, [x - half, y - half, x + half, y + half]));
            let wide = labels.get(id.as_str()).copied().unwrap_or_default() / 2.0;
            match spot.words {
                Words::Under => all.push((id.clone(), false, [x - wide, y + half + 5.0, x + wide, y + half + 21.0])),
                Words::Over => all.push((id.clone(), false, [x - wide, y - half - 21.0, x + wide, y - half - 5.0])),
                Words::Hidden => {}
            }
        }
        for pipeline in &scene.pipelines {
            let Title { at: [x, y], rightward } = plan.titles[&pipeline.id];
            let (left, right) = if rightward { (x, x + pipeline.title) } else { (x - pipeline.title, x) };
            all.push((pipeline.id.clone(), false, [left, y - 14.0, right, y + 4.0]));
        }
        all
    }

    fn sampled(wire: &Wire) -> Vec<Point> {
        let at = |curve: &Curve, t: f32| {
            let left = 1.0 - t;
            std::array::from_fn(|axis| curve[0][axis] * left.powi(3) + 3.0 * curve[1][axis] * left * left * t + 3.0 * curve[2][axis] * left * t * t + curve[3][axis] * t.powi(3))
        };
        let points = wire.curves.iter().flat_map(|curve| (0..=12_u8).map(move |step| at(curve, f32::from(step) / 12.0)));
        points.filter(|[x, y]: &Point| wire.from.is_some() || x.hypot(*y) > HUB + 2.0).collect()
    }

    fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
        let side = |p: Point, q: Point, r: Point| f64::from(q[0] - p[0]) * f64::from(r[1] - p[1]) - f64::from(q[1] - p[1]) * f64::from(r[0] - p[0]);
        side(a, b, c) * side(a, b, d) < -1.0 && side(c, d, a) * side(c, d, b) < -1.0
    }

    fn bounds(points: &[Point]) -> [f32; 4] {
        points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[left, top, right, bottom], [x, y]| [left.min(*x), top.min(*y), right.max(*x), bottom.max(*y)])
    }

    fn apart(a: [f32; 4], b: [f32; 4], by: f32) -> bool {
        a[0] >= b[2] - by || b[0] >= a[2] - by || a[1] >= b[3] - by || b[1] >= a[3] - by
    }

    fn check(scene: &Scene, plan: &Plan, name: &str) {
        let held = held(scene, plan);
        let steps: usize = scene.pipelines.iter().flat_map(|one| &one.stages).map(Vec::len).sum();
        let helpers: usize = scene.sessions.iter().map(|one| one.helpers.len()).sum();
        assert_eq!(held.len(), 2 * steps + 2 * scene.sessions.len() + helpers + scene.pipelines.len(), "{name}: someone is missing");
        for (at, one) in held.iter().enumerate() {
            for other in &held[at + 1..] {
                assert!(apart(one.2, other.2, 0.5), "{name}: {} over {}", one.0, other.0);
            }
        }
        let lines: Vec<(&Wire, Vec<Point>, [f32; 4])> = plan.wires.iter().map(|wire| (wire, sampled(wire))).map(|(wire, points)| (wire, points.clone(), bounds(&points))).collect();
        for (wire, points, around) in &lines {
            for pair in wire.curves.windows(2) {
                let [x, y] = std::array::from_fn(|axis| pair[0][3][axis] - pair[1][0][axis]);
                assert!(f32::hypot(x, y) < 0.01, "{name}: a wire to {} is broken", wire.to);
            }
            for (id, node, rect) in held.iter().filter(|one| !apart(one.2, *around, 0.0)) {
                if *node && (*id == wire.to || wire.from.as_ref() == Some(id)) {
                    continue;
                }
                let inside = |[x, y]: &Point| *x > rect[0] && *x < rect[2] && *y > rect[1] && *y < rect[3];
                assert!(!points.iter().any(inside), "{name}: the wire from {:?} to {} goes behind {id}", wire.from, wire.to);
            }
        }
        for (at, one) in lines.iter().enumerate() {
            for other in lines[at + 1..].iter().filter(|other| !apart(one.2, other.2, 0.0)) {
                let crossed = one.1.windows(2).any(|a| other.1.windows(2).any(|b| crosses(a[0], a[1], b[0], b[1])));
                assert!(!crossed, "{name}: the wires to {} and {} cross", one.0.to, other.0.to);
            }
        }
    }

    #[test]
    fn nothing_crosses_nor_covers_anything_whatever_there_is() {
        let mut random = Random(7);
        for run in 0..300 {
            let scene = scene(&mut random);
            check(&scene, &layout(&scene, [1372.0, 787.0], None), &format!("scene {run}"));
        }
    }

    #[test]
    fn a_narrow_view_and_a_tall_one_hold_too() {
        let mut random = Random(11);
        for (run, view) in [[420.0, 800.0], [900.0, 500.0], [1080.0, 1920.0]].into_iter().cycle().take(60).enumerate() {
            let scene = scene(&mut random);
            check(&scene, &layout(&scene, view, None), &format!("scene {run} in {view:?}"));
        }
    }

    #[test]
    fn those_at_work_are_nearer_than_those_at_rest() {
        let session = |at: usize| Session { id: format!("s{at}"), label: 120.0, calm: at < 30, helpers: vec![] };
        let scene = Scene { sessions: (0..40).map(session).collect(), ..Scene::default() };
        let plan = layout(&scene, [1372.0, 787.0], None);
        let far = |from: usize, to: usize| (from..to).map(|at| plan.spots[&format!("s{at}")].at[1].abs()).sum::<f32>() / (to - from) as f32;
        assert!(far(30, 40) < far(0, 30));
    }

    /// How far those in both plans went, at the most and all together.
    fn moved(before: &Plan, after: &Plan) -> (f32, f32) {
        let far = before.spots.iter().filter_map(|(id, from)| after.spots.get(id).map(|to| (to.at[0] - from.at[0]).hypot(to.at[1] - from.at[1])));
        far.fold((0.0, 0.0), |(most, sum), far| (f32::max(most, far), sum + far))
    }

    #[test]
    fn as_they_come_and_go_nothing_crosses_and_who_stays_keeps_its_side() {
        let mut random = Random(23);
        let view = [1372.0, 787.0];
        let (mut kept, mut anew) = (0, 0);
        for run in 0..40 {
            let mut now = scene(&mut random);
            let mut plan = layout(&now, view, None);
            for step in 0..12 {
                let more = scene(&mut random);
                let named = |id: &str| format!("{run}-{step}-{id}");
                match random.pick(0, 4) {
                    0 if !now.sessions.is_empty() => drop(now.sessions.remove(random.pick(0, now.sessions.len() - 1))),
                    1 if !now.pipelines.is_empty() => drop(now.pipelines.remove(random.pick(0, now.pipelines.len() - 1))),
                    2 => now.pipelines.extend(more.pipelines.into_iter().take(1).map(|mut one| {
                        one.id = named(&one.id);
                        one.stages.iter_mut().flatten().for_each(|step| step.id = named(&step.id));
                        one
                    })),
                    3 => now.sessions.extend(more.sessions.into_iter().take(2).map(|one| Session {
                        id: named(&one.id),
                        helpers: one.helpers.iter().map(|id| named(id)).collect(),
                        ..one
                    })),
                    _ => {
                        for one in &mut now.sessions {
                            if random.next() < 0.4 {
                                let many = random.pick(0, 6);
                                one.helpers = (0..many).map(|at| format!("{}/{at}", one.id)).collect();
                            }
                        }
                    }
                }
                let next = layout(&now, view, Some(&plan));
                check(&now, &next, &format!("scene {run}, step {step}"));
                let stays = next.memory.seats.iter().all(|(id, seat)| plan.memory.seats.get(id).is_none_or(|old| (old.side, old.layer) == (seat.side, seat.layer)));
                (kept, anew) = if stays { (kept + 1, anew) } else { (kept, anew + 1) };
                plan = next;
            }
        }
        assert!(kept > anew * 9, "{kept} kept, {anew} anew");
    }

    #[test]
    fn who_leaves_moves_nobody_and_who_comes_takes_its_place() {
        let view = [1372.0, 787.0];
        let session = |at: usize| Session { id: format!("s{at}"), label: 110.0, calm: false, helpers: vec![] };
        let pipeline =
            |at: usize| Pipeline { id: format!("p{at}"), title: 90.0, calm: false, stages: (0..3).map(|stage| vec![Step { id: format!("p{at}/{stage}"), label: 92.0 }]).collect() };
        let all = Scene { sessions: (0..7).map(session).collect(), pipelines: (0..4).map(pipeline).collect(), ..Scene::default() };
        let first = layout(&all, view, None);
        let mut less = all.clone();
        less.sessions.remove(2);
        less.pipelines.remove(1);
        let second = layout(&less, view, Some(&first));
        assert!(moved(&first, &second).0 < 0.5, "{:?}", moved(&first, &second));
        less.sessions.push(session(20));
        less.pipelines.push(pipeline(20));
        let third = layout(&less, view, Some(&second));
        assert!(moved(&second, &third).0 < 0.5, "{:?}", moved(&second, &third));
        let at = |plan: &Plan, id: &str| plan.spots[id].at;
        let [x, y] = std::array::from_fn(|axis| at(&first, "p1/0")[axis] - at(&third, "p20/0")[axis]);
        assert!(x.hypot(y) < 20.0, "in its place");
        assert_eq!([first.left, first.top, first.right, first.bottom], [third.left, third.top, third.right, third.bottom]);
    }

    #[test]
    fn those_who_come_one_by_one_share_both_sides() {
        let view = [1568.0, 690.0];
        let pipeline = |at: usize| Pipeline {
            id: format!("p{at}"),
            title: 190.0,
            calm: false,
            stages: (0..6).map(|stage| vec![Step { id: format!("p{at}/{stage}"), label: 92.0 }]).collect(),
        };
        let session = |at: usize| Session { id: format!("s{at}"), label: 120.0, calm: false, helpers: vec![] };
        let mut plan = layout(&Scene { sessions: vec![session(0)], ..Scene::default() }, view, None);
        for many in 1..=8 {
            let scene = Scene { pipelines: (0..many).map(pipeline).collect(), sessions: (0..many).map(session).collect(), ..Scene::default() };
            plan = layout(&scene, view, Some(&plan));
            check(&scene, &plan, &format!("{many}"));
            let right = (0..many).filter(|at| plan.spots[&format!("p{at}/0")].at[0] > 0.0).count();
            let under = (0..many).filter(|at| plan.spots[&format!("s{at}")].at[1] > 0.0).count();
            assert!(right.abs_diff(many - right) <= 1 && under.abs_diff(many - under) <= 2, "{many}: {right} at the right, {under} under");
        }
    }

    #[test]
    fn sub_agents_come_and_go_with_nobody_moving() {
        let view = [1372.0, 787.0];
        let with = |helpers: [&[usize]; 3]| Scene {
            sessions: helpers
                .iter()
                .enumerate()
                .map(|(at, own)| Session { id: format!("s{at}"), label: 110.0, calm: false, helpers: own.iter().map(|one| format!("s{at}/{one}")).collect() })
                .collect(),
            ..Scene::default()
        };
        let mut plan = layout(&with([&[], &[], &[]]), view, None);
        for helpers in [[&[1][..], &[], &[]], [&[1, 2], &[1], &[]], [&[2, 3, 4], &[], &[7]], [&[4], &[2], &[7, 8, 9]], [&[], &[], &[]]] {
            let next = layout(&with(helpers), view, Some(&plan));
            assert!(moved(&plan, &next).0 < 0.01, "{helpers:?}: {:?}", moved(&plan, &next));
            plan = next;
        }
    }

    #[test]
    fn without_names_everyone_comes_closer() {
        let session = |at: usize, label: f32| Session { id: format!("s{at}"), label, calm: false, helpers: vec![] };
        let scene = |label: f32, unnamed: bool| Scene { sessions: (0..8).map(|at| session(at, label)).collect(), unnamed, ..Scene::default() };
        let view = [1372.0, 787.0];
        let named = layout(&scene(120.0, false), view, None);
        let bare = layout(&scene(0.0, true), view, Some(&named));
        assert!(bare.fit(view) > named.fit(view) * 1.05, "{} {}", bare.fit(view), named.fit(view));
        let sides = |plan: &Plan| (0..8).map(|at| plan.spots[&format!("s{at}")].at[1] > 0.0).collect::<Vec<_>>();
        assert_eq!(sides(&named), sides(&bare), "each on its side");
    }

    #[test]
    fn a_sub_agent_more_moves_no_session_to_another_side_nor_layer() {
        let session = |at: usize, helpers: usize| Session { id: format!("s{at}"), label: 110.0, calm: false, helpers: (0..helpers).map(|one| format!("s{at}/{one}")).collect() };
        let view = [1372.0, 787.0];
        let first = layout(&Scene { sessions: (0..14).map(|at| session(at, at % 3)).collect(), ..Scene::default() }, view, None);
        let then = layout(&Scene { sessions: (0..14).map(|at| session(at, (at + 1) % 4)).collect(), ..Scene::default() }, view, Some(&first));
        for at in 0..14 {
            let side = |plan: &Plan| plan.spots[&format!("s{at}")].at[1] > 0.0;
            assert_eq!(side(&first), side(&then), "s{at}");
        }
    }

    #[test]
    fn with_nobody_there_is_still_the_mark() {
        let plan = layout(&Scene::default(), [1372.0, 787.0], None);
        assert!(plan.spots.is_empty() && plan.fit([1372.0, 787.0]) > 1.0);
    }
}
