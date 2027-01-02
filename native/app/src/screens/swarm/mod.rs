//! The Swarm page: every agent at work, live, around the mark of Snowkite. It is to be looked at, and filmed: nobody is
//! placed by hand. Everyone is drawn at their place once, then moved with no page built again. An agent pressed opens its session over the page, in the panel that slides from the right.

pub mod film;
mod paint;
#[cfg(test)]
mod tests;
mod view;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, Drag, El, Key, KeyEvent, Live, MagnifyEvent, Phase, Tx, WheelEvent};
use snowkite_core::state::desk::{SwarmPanel, View};
use snowkite_core::state::store::Connection;
use snowkite_core::state::swarm::layout::{Plan, Point, Scene, Spot, WHOLE, layout};
use snowkite_core::state::swarm::people::{self, Agent, People, flights, people};
use snowkite_core::state::{Change, desk};

use crate::screens::conversation::thread;
use crate::screens::pipelines::graph;
use crate::{MAIN, Place, Snowkite, keys};
use paint::{Painting, Stage};

pub use view::panel_buttons;

/// How much closer than the whole of it one may look.
const CLOSER: f32 = 2.0;
const CLOSEST: f32 = 1.9;
/// How close it comes to the agent whose session is open.
const AT_AGENT: f32 = 1.35;
const READ: f32 = 0.95;
/// Kept free under the whole of it, for the count.
const FOOT: f32 = 44.0;
/// With nobody there, for what is said of it.
const EMPTY_FOOT: f32 = 110.0;
/// In seconds: how long the server has to say who is there before nobody is said to be.
const SURE: f64 = 0.6;
/// Less than this is a click.
const CLICK: f32 = 4.0;
/// In seconds: between two looks at who is there, between two images, and how long the button that leaves the full screen
/// stays once the pointer rests.
const LOOK: f64 = 0.25;
const AGAIN: f64 = 20.0;
const PACE: f64 = 1.0 / 60.0;
/// In seconds: as the page opens, what the server says comes in parts: everyone is simply there. Then, with nobody at
/// work, how long between two lights.
const OPENS: f64 = 1.5;
const STROLL: f64 = 3.2;
const BUTTON: f64 = 2.5;
/// Where it is looked from changes only when the whole of it no longer fits, or would be this much larger.
const LARGER: f32 = 1.2;
/// How fast the camera comes, and the agents go to their new places.
const COMES: f32 = 6.5;
const GLIDES: f32 = 7.5;
/// In seconds: a new agent appears once those it moves made room.
const ROOM: f64 = 0.3;

/// What is looked at: the point in the middle, and how large a point is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Camera {
    at: Point,
    zoom: f32,
}

impl Camera {
    fn to_screen(self, [x, y]: Point, [width, height]: Point) -> Point {
        [(x - self.at[0]) * self.zoom + width / 2.0, (y - self.at[1]) * self.zoom + height / 2.0]
    }

    /// Another zoom, what is under `pointer` staying there.
    fn zoomed(self, pointer: Point, zoom: f32, [width, height]: Point) -> Self {
        let away = [pointer[0] - width / 2.0, pointer[1] - height / 2.0];
        let keep = |axis: usize| self.at[axis] + away[axis] / self.zoom - away[axis] / zoom;
        Self { at: [keep(0), keep(1)], zoom }
    }

    /// Whether all of `plan` is in a view of this size.
    fn shows(self, plan: &Plan, size: Point, foot: f32) -> bool {
        let ([left, top], [right, bottom]) = (self.to_screen([plan.left, plan.top], size), self.to_screen([plan.right, plan.bottom], size));
        left >= 0.0 && top >= 0.0 && right <= size[0] && bottom <= size[1] - foot / 2.0
    }

    fn near(self, other: Self) -> bool {
        let far = (self.at[0] - other.at[0]).hypot(self.at[1] - other.at[1]) * other.zoom;
        far < 0.3 && (self.zoom / other.zoom - 1.0).abs() < 0.001
    }
}

/// A spring that never goes past where it goes: sent elsewhere on its way, it turns without a stop.
#[derive(Clone, Copy)]
struct Spring {
    rate: f32,
    since: f32,
    left: f32,
}

impl Spring {
    fn new(rate: f32, since: f32) -> Self {
        Self { rate, since, left: (-rate * since).exp() }
    }

    fn toward(self, at: &mut f32, speed: &mut f32, to: f32) {
        let away = *at - to;
        let pull = *speed + self.rate * away;
        *at = to + (away + pull * self.since) * self.left;
        *speed = (*speed - self.rate * pull * self.since) * self.left;
    }

    /// True once it is there.
    fn step(self, at: &mut Point, speed: &mut Point, to: Point) -> bool {
        for axis in 0..2 {
            self.toward(&mut at[axis], &mut speed[axis], to[axis]);
        }
        let there = (at[0] - to[0]).hypot(at[1] - to[1]) < 0.05 && speed[0].hypot(speed[1]) < 1.0;
        if there {
            (*at, *speed) = (to, [0.0; 2]);
        }
        there
    }
}

/// Where an agent, or the name of a pipeline, is drawn.
struct Spotted {
    at: Point,
    speed: Point,
    to: Point,
    shown: Live<Point>,
    /// when it appears, for a new one, and how much of it is seen
    comes: Option<f64>,
    seen: Live<f32>,
    grown: Live<f32>,
}

impl Spotted {
    fn new(at: Point, comes: Option<f64>) -> Self {
        let seen = if comes.is_some() { 0.0 } else { 1.0 };
        Self { at, speed: [0.0; 2], to: at, shown: Live::new(at), comes, seen: Live::new(seen), grown: Live::new(1.0) }
    }
}

/// One who just left, where it was, while it fades with its wire.
struct Gone {
    agent: Agent,
    spot: Spot,
    place: Spotted,
    since: f64,
}

#[derive(Default)]
pub struct Swarm {
    people: People,
    scene: Scene,
    plan: Rc<Plan>,
    /// its room on screen, once laid out
    size: Point,
    /// the part no panel covers
    middle: Point,
    laid: Point,
    /// what the server said since it was last looked at
    stale: bool,
    looked: Option<f64>,
    /// since when the server speaks, the page open
    opened: Option<f64>,
    /// nobody is there: the places of those to come are shown
    awaits: bool,
    strolled: (usize, f64),
    camera: Option<Camera>,
    speed: ([f32; 2], f32),
    /// where the whole of it is looked from, in the room there was
    held: Option<(Camera, Point)>,
    pan: Option<Live<Point>>,
    zoom: Option<Live<f32>>,
    /// where the place of something new is seen
    plus: Option<Live<[f32; 4]>>,
    /// where the user went by hand
    own: Option<Camera>,
    grabbed: Option<(Camera, bool)>,
    /// it goes to the agent whose session was just opened, until the user goes elsewhere
    centers: bool,
    /// the agent whose session is open
    chosen: Option<String>,
    spotted: HashMap<String, Spotted>,
    gone: Vec<Gone>,
    /// where those who are no longer placed were
    left: HashMap<String, Point>,
    last: Option<f64>,
    unnamed: bool,
    full: bool,
    pointed: f64,
    still: Cell<bool>,
    /// the page asked the system for the full screen: it gives it back
    spread: bool,
    system_full: Cell<bool>,
    stage: Rc<Stage>,
}

fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

fn on_screen(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.view == View::Swarm && ui.mod_page.is_none() && !ui.settings_open
}

/// Whether it takes the whole window.
pub fn fills(app: &Snowkite) -> bool {
    app.swarm.full && on_screen(app)
}

fn now_there(app: &Snowkite, now: f64) -> People {
    let opens = app.swarm.opened.is_none_or(|opened| now - opened < OPENS);
    people(&app.state, |run| graph::plan(&app.state, run), clock(), (!opens).then_some(&app.swarm.people))
}

impl Swarm {
    /// The part of its room no panel covers.
    fn free(&self, panel: Option<f32>) -> Point {
        [(self.size[0] - panel.unwrap_or_default()).max(160.0), self.size[1]]
    }

    fn foot(&self) -> f32 {
        if self.awaits { EMPTY_FOOT } else { FOOT }
    }

    fn whole(&self, free: Point) -> Camera {
        let zoom = self.plan.fit([free[0], (free[1] - self.foot()).max(80.0)]).min(WHOLE);
        let [x, y] = self.plan.middle();
        Camera { at: [x, y + self.foot() / 2.0 / zoom], zoom }
    }

    /// Where the whole of it is looked from: the same while it can be.
    fn hold(&mut self, free: Point) -> Camera {
        let whole = self.whole(free);
        let held = self.held.filter(|(held, room)| *room == free && held.shows(&self.plan, free, self.foot()) && whole.zoom < held.zoom * LARGER).map_or(whole, |held| held.0);
        self.held = Some((held, free));
        held
    }

    /// What it goes to by itself.
    fn aim(&mut self, free: Point) -> Camera {
        let whole = self.hold(free);
        let chosen = self.chosen.as_ref().and_then(|id| self.plan.spots.get(id));
        match (chosen, self.own) {
            // read well enough from there, everyone stays in sight
            (Some(spot), _) if self.centers && whole.zoom < READ => Camera { at: spot.at, zoom: AT_AGENT },
            (Some(_), _) if self.centers => whole,
            (_, Some(own)) => own,
            _ => whole,
        }
    }

    fn closer(&mut self, pointer: Point, by: f32, free: Point) {
        let Some(camera) = self.camera else { return };
        self.centers = false;
        let whole = self.hold(free);
        let zoom = (camera.zoom * by).clamp(whole.zoom, CLOSEST.max(whole.zoom * CLOSER));
        if zoom <= whole.zoom * 1.001 {
            self.own = None;
            return;
        }
        let camera = camera.zoomed(pointer, zoom, free);
        (self.camera, self.own) = (Some(camera), Some(camera));
    }

    /// Those of `before` who are no longer there fade where they were.
    fn part(&mut self, before: &People, spots: &HashMap<String, Spot>, now: f64) {
        for agent in before.agents().filter(|agent| !self.plan.spots.contains_key(&agent.id)) {
            let Some((spot, at)) = spots.get(&agent.id).copied().and_then(|spot| Some((spot, self.left.remove(&agent.id)?))) else { continue };
            self.gone.push(Gone { agent: agent.clone(), spot, place: Spotted::new(at, Some(now)), since: now });
        }
        self.left.clear();
    }

    /// Lays everyone out again when who is there, or the room, changed. True when it did.
    fn lay(&mut self, now: f64) -> bool {
        let scene = if self.awaits { people::to_come() } else { self.people.scene(self.unnamed, !self.full && !self.people.is_empty()) };
        if scene == self.scene && self.size == self.laid {
            return false;
        }
        let opens = self.opened.is_none_or(|opened| now - opened < OPENS);
        let known = !self.plan.spots.is_empty() && !opens;
        let plan = layout(&scene, [self.size[0], (self.size[1] - self.foot()).max(80.0)], known.then_some(&*self.plan));
        if opens || scene.unnamed != self.scene.unnamed {
            self.held = None;
        }
        let glides = (known || self.awaits) && !self.still.get();
        let places = plan.spots.iter().map(|(id, spot)| (id.clone(), spot.at));
        let titles = plan.titles.iter().map(|(id, title)| (title_key(id), title.at));
        let places: Vec<(String, Point)> = places.chain(titles).collect();
        let far = |(id, to): &(String, Point)| self.spotted.get(id).is_some_and(|one| (one.to[0] - to[0]).hypot(one.to[1] - to[1]) > 8.0);
        let comes = now + if places.iter().any(far) { ROOM } else { 0.0 };
        let mut before = std::mem::take(&mut self.spotted);
        for (id, to) in places {
            let one = match before.remove(&id) {
                Some(one) if glides => Spotted { to, ..one },
                _ => Spotted::new(to, glides.then_some(comes)),
            };
            self.spotted.insert(id, one);
        }
        self.left = before.into_iter().map(|(id, one)| (id, one.at)).collect();
        (self.plan, self.scene, self.laid) = (Rc::new(plan), scene, self.size);
        self.draw();
        true
    }

    fn draw(&self) {
        self.stage.wires(&self.plan, &self.people, &self.scene, |id| self.spotted.get(id).and_then(|one| one.comes));
    }

    /// Everyone goes on to their place. True while someone is not there.
    fn glide(&mut self, now: f64, since: f32) -> bool {
        let spring = Spring::new(GLIDES, since);
        let mut moves = !self.gone.is_empty();
        for one in &self.gone {
            one.place.seen.set(paint::faded(Some(one.since), now));
        }
        for one in self.spotted.values_mut() {
            if !spring.step(&mut one.at, &mut one.speed, one.to) {
                moves = true;
            }
            one.shown.set(one.at);
            if one.comes.is_some() {
                let seen = paint::appeared(one.comes, now);
                one.seen.set(seen);
                one.grown.set(0.8 + 0.2 * seen);
                moves = true;
            }
        }
        moves
    }

    /// Those new ones who are there now are like the others. True when there were some.
    fn arrive(&mut self, now: f64) -> bool {
        let many = self.gone.len();
        self.gone.retain(|one| now < one.since + paint::FADES);
        let mut some = self.gone.len() != many;
        for one in self.spotted.values_mut().filter(|one| one.comes.is_some_and(|since| paint::is_there(since, now))) {
            (one.comes, some) = (None, true);
        }
        some
    }

    /// Goes on to `aim`. True while it is not there.
    fn follow(&mut self, aim: Camera, since: f32) -> bool {
        let before = self.camera;
        let opens = self.opened.is_none_or(|opened| self.last.is_none_or(|last| last - opened < OPENS));
        let next = match before {
            Some(mut camera) if !opens && !self.still.get() && self.grabbed.is_none() && !camera.near(aim) => {
                let spring = Spring::new(COMES, since);
                for axis in 0..2 {
                    spring.toward(&mut camera.at[axis], &mut self.speed.0[axis], aim.at[axis]);
                }
                let mut zoom = camera.zoom.ln();
                spring.toward(&mut zoom, &mut self.speed.1, aim.zoom.ln());
                Camera { zoom: zoom.exp(), ..camera }
            }
            _ => {
                self.speed = Default::default();
                aim
            }
        };
        self.camera = Some(next);
        if let (Some(pan), Some(zoom)) = (&self.pan, &self.zoom) {
            pan.set(next.to_screen([0.0; 2], self.middle));
            zoom.set(next.zoom);
        }
        before != Some(next)
    }
}

fn title_key(run: &str) -> String {
    format!("run:{run}")
}

/// The agent whose session is the one open.
fn chosen(app: &Snowkite) -> Option<String> {
    if app.state.desk.ui().swarm_panel() != Some(SwarmPanel::Session) {
        return None;
    }
    let opened = app.state.opened()?;
    let of = |agent: &&Agent| agent.session.as_deref() == Some(opened);
    let kept = app.swarm.chosen.as_ref().and_then(|id| app.swarm.people.agents().find(|agent| agent.id == *id)).filter(of);
    kept.or_else(|| app.swarm.people.agents().find(of)).map(|agent| agent.id.clone())
}

/// Opens the session of an agent over the page.
fn open(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(agent) = app.swarm.people.everyone().find(|agent| agent.id == id).cloned() else { return };
    let Some(session) = agent.session else { return };
    // the lead of a pipeline is the way in to what they all say
    let led = app.swarm.people.runs.iter().find(|run| run.stages.first().is_some_and(|stage| stage.iter().any(|lead| lead.id == id)));
    if let Some(run) = led.map(|run| run.id.clone()) {
        open_run(app, &run, tx);
        return;
    }
    (app.swarm.chosen, app.swarm.centers) = (Some(id.to_owned()), true);
    app.act(tx, |desk| desk.show_in_swarm(&session, false));
    thread::show_agent(app, &session, agent.helper.as_deref());
}

/// Opens what the agents of a pipeline say together.
fn open_run(app: &mut Snowkite, run: &str, tx: &mut Tx) {
    let Some(lead) = app.swarm.people.runs.iter().find(|one| one.id == run).and_then(|one| one.lead.clone()) else { return };
    app.swarm.chosen = None;
    app.act(tx, |desk| desk.show_in_swarm(&lead, true));
}

fn close_panel(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_swarm_panel(None));
}

fn fill(app: &mut Snowkite, full: bool, tx: &mut Tx) {
    if app.swarm.full == full {
        return;
    }
    app.swarm.full = full;
    app.swarm.pointed = tx.clock();
    lay_again(app, tx);
    if full && !app.swarm.system_full.get() {
        app.swarm.spread = true;
        tx.set_full_screen(true);
    } else if !full && std::mem::take(&mut app.swarm.spread) {
        tx.set_full_screen(false);
    }
}

/// Zooms on what is under `pointer`; the page is built again only when it says something else from there.
fn look_closer(app: &mut Snowkite, pointer: Point, by: f32, tx: &mut Tx) {
    let free = app.swarm.free(view::covered(app));
    let me = &mut app.swarm;
    let before = (me.own.is_some(), me.camera.is_some_and(view::is_far));
    me.closer(pointer, by, free);
    if before == (me.own.is_some(), me.camera.is_some_and(view::is_far)) {
        tx.live_only();
    }
    tx.request_poll();
}

fn wheel(app: &mut Snowkite, event: WheelEvent, tx: &mut Tx) -> bool {
    look_closer(app, [event.x, event.y], (event.dy.clamp(-60.0, 60.0) * 0.004).exp(), tx);
    true
}

fn pinch(app: &mut Snowkite, event: MagnifyEvent, tx: &mut Tx) -> bool {
    look_closer(app, [event.x, event.y], 1.0 + event.delta, tx);
    true
}

/// The ground is pulled, or pressed: that closes the panel.
fn pull(app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx) {
    match drag.phase {
        Phase::Down => app.swarm.grabbed = app.swarm.camera.map(|camera| (camera, false)),
        Phase::Move => {
            let Some((from, moved)) = app.swarm.grabbed else { return };
            if !moved && drag.dx.hypot(drag.dy) < CLICK {
                return;
            }
            let camera = Camera { at: [from.at[0] - drag.dx / from.zoom, from.at[1] - drag.dy / from.zoom], ..from };
            if moved && app.swarm.own.is_some() {
                tx.live_only();
            }
            app.swarm.grabbed = Some((from, true));
            (app.swarm.camera, app.swarm.own, app.swarm.centers) = (Some(camera), Some(camera), false);
            tx.request_poll();
        }
        Phase::Up => {
            if app.swarm.grabbed.take().is_some_and(|(_, moved)| !moved) {
                close_panel(app, tx);
            }
        }
    }
}

/// Who is there is read again, and what passed between them since takes off. True when it is not the same.
fn look(app: &mut Snowkite, now: f64) -> bool {
    let there = now_there(app, now);
    let me = &mut app.swarm;
    (me.stale, me.looked) = (false, Some(now));
    let other = there != me.people;
    if other {
        // at first everyone is simply there
        if !me.people.is_empty() && !me.still.get() && me.opened.is_some_and(|opened| now - opened > OPENS) {
            let (flights, finished) = flights(&me.people, &there);
            me.stage.take_off(flights, finished, now);
        }
    }
    let before = if other { std::mem::replace(&mut me.people, there) } else { People::default() };
    let plan = me.plan.clone();
    let laid = me.lay(now);
    if other && laid && !me.still.get() {
        me.part(&before, &plan.spots, now);
    }
    if other && !laid {
        me.draw();
    }
    other || laid
}

/// Names and the full screen change who has room: everyone is laid out again at once.
fn lay_again(app: &mut Snowkite, tx: &mut Tx) {
    app.swarm.laid = [0.0; 2];
    tx.request_poll();
}

/// Away, it forgets who was there: nothing takes off for what happened meanwhile.
fn rest(app: &mut Snowkite, tx: &mut Tx) {
    if app.swarm.full {
        fill(app, false, tx);
    }
    let me = &mut app.swarm;
    (me.opened, me.awaits) = (None, false);
    if me.looked.take().is_some() {
        (me.people, me.camera, me.held, me.own, me.chosen, me.grabbed, me.last) = (People::default(), None, None, None, None, None, None);
        (me.scene, me.plan, me.laid) = (Scene::default(), Rc::default(), [0.0; 2]);
        me.spotted.clear();
        me.gone.clear();
        me.stage.clear();
    }
}

impl Place for Swarm {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        view::page(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        let tells = matches!(change, Change::Store(_) | Change::Teams(_) | Change::Thread(_) | Change::Desk(desk::Change::Shown | desk::Change::Pages | desk::Change::Views));
        app.swarm.stale |= tells;
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_some_and(|key| key != MAIN) {
            return false;
        }
        if !on_screen(app) {
            rest(app, tx);
            return false;
        }
        if app.swarm.size[0] <= 0.0 {
            return false;
        }
        let mut changed = false;
        if app.state.store.connection() == Connection::Live {
            app.swarm.opened.get_or_insert(now);
        }
        let sure = app.swarm.opened.is_some_and(|opened| now - opened >= SURE);
        let awaits = sure && app.swarm.people.is_empty();
        if awaits != app.swarm.awaits {
            app.swarm.awaits = awaits;
            changed = app.swarm.lay(now);
        } else if !sure {
            tx.wake_after(Duration::from_secs_f64(SURE));
        }
        let since = app.swarm.looked.map(|looked| now - looked);
        let due = since.is_none_or(|since| since >= AGAIN || app.swarm.stale && since >= LOOK);
        if due || app.swarm.size != app.swarm.laid {
            changed |= look(app, now);
        } else if app.swarm.stale {
            tx.wake_after(Duration::from_secs_f64(LOOK));
        }
        if app.swarm.pan.is_none() {
            (app.swarm.pan, app.swarm.zoom) = (Some(Live::new([0.0; 2])), Some(Live::new(1.0)));
            app.swarm.plus = Some(Live::new([0.0; 4]));
            changed = true;
        }
        let (opened, free) = (chosen(app), app.swarm.free(view::covered(app)));
        let me = &mut app.swarm;
        if me.grabbed.is_none() && me.chosen != opened {
            // a click goes there, then the user looks where they want
            me.centers = opened.is_some();
            (me.chosen, changed) = (opened, true);
        }
        me.middle = free;
        let last = me.last.replace(now).unwrap_or(now);
        let since = (now - last).clamp(0.0, 0.05) as f32;
        let glides = me.glide(now, since);
        changed |= me.arrive(now);
        let (first, far) = (me.camera.is_none(), me.camera.map(view::is_far));
        let aim = me.aim(free);
        let moves = me.follow(aim, since);
        changed |= first || far != me.camera.map(view::is_far);

        let painting = Painting { camera: me.camera.unwrap_or_default(), size: me.size, middle: free, now, since };
        let lives = me.stage.paint(painting, |id| me.spotted.get(id).map(|one| one.at));
        if me.full && now - me.pointed < BUTTON {
            tx.wake_at(me.pointed + BUTTON + 0.01);
        } else if me.full && last - me.pointed < BUTTON {
            changed = true;
        }
        if !tx.window_visible() {
            return changed;
        }
        if moves || glides || lives && !me.still.get() {
            me.strolled.1 = now;
            tx.wake_at(now + PACE);
        } else if me.still.get() || me.plan.spots.is_empty() {
            tx.wake_after(Duration::from_secs_f64(AGAIN));
        } else if now - me.strolled.1 > STROLL {
            me.strolled.0 += 1;
            me.stage.stroll(me.strolled.0, now);
            tx.wake_at(now + PACE);
        } else {
            tx.wake_at(me.strolled.1 + STROLL + 0.01);
        }
        changed
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.key != Key::Escape || tx.window_key().is_some_and(|key| key != MAIN) || !on_screen(app) || app.menus.is_open() || keys::dialog(app) {
            return false;
        }
        if app.state.desk.ui().swarm_panel().is_some() {
            close_panel(app, tx);
        } else if app.swarm.own.take().is_none() {
            if !app.swarm.full {
                return false;
            }
            fill(app, false, tx);
        }
        true
    }
}
