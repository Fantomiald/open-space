//! The screen of a device as its pictures come, and the user's hand and keyboard over it: `LivePicture`,
//! `SimulatorScreen` and `SimulatorStage` of `src/command/SimulatorView.tsx`. It is a video (`video`) where the system
//! decodes one, else its pictures one after the other (`snowkite_core::state::workspace::picture`).

use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rune::{Color, Cursor, Cx, Drag, El, KeyEvent, Mods, NativeSurface, Phase, Pixels, PointerEvent, SurfaceFit, Tx, WheelEvent, el};
use snowkite_core::net::video::Told;
use snowkite_core::protocol::{ClientMessage, DeviceFamily, SimulatorInput, SimulatorOrientation, SimulatorPhase, SimulatorState, TouchType};
use snowkite_core::rules::simulator::session_of_simulator;
use snowkite_core::state::simulator::pick::{Held, key_input, pinches, screen_fraction, text_pieces};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::picture::{Seen, Source, Watch, watch};
use snowkite_core::words::t;

use super::notes;
use super::{chooses, name_of, together};
use crate::screens::browser::{RING, agent_cursor, kept_by_app, named};
use crate::screens::shared::marks::can;
use crate::screens::simulator::{eyes, video};
use crate::theme::{sizes, tags};
use crate::{Snowkite, icons};

/// Where a device's screen is seen: in its session's panel, floating over the windows, or in a window of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Seat {
    Panel,
    Pip,
    Out,
}

/// One device's screen seen in one place. Each has its own picture and hand.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    pub seat: Seat,
    /// of the device
    pub id: String,
}

impl Spot {
    pub fn new(seat: Seat, id: &str) -> Self {
        Self { seat, id: id.to_owned() }
    }

    /// The key of the element that has the keyboard.
    pub fn key(&self) -> String {
        let seat = match self.seat {
            Seat::Panel => "panel",
            Seat::Pip => "pip",
            Seat::Out => "out",
        };
        format!("simulator-{seat}-{}", self.id)
    }

    /// The key of the screen itself, inside.
    pub fn stage(&self) -> String {
        format!("{}-stage", self.key())
    }
}

/// How many times a picture that ended is asked again by itself, and the wait before each.
const TRIES: u32 = 3;
const AGAIN: Duration = Duration::from_secs(1);
/// A picture seen this long was a good one: the tries are counted anew.
const LASTED: Duration = Duration::from_secs(10);
/// The host sends one at once: past this, none will come.
const FIRST: Duration = Duration::from_secs(10);
/// The moves of a finger are sent at most this often.
const MOVE_EVERY: Duration = Duration::from_millis(16);

/// A device, and when it started: the same one started again has another picture.
type Version = (String, u64);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Shown,
    Ended,
    /// the video cannot be shown here
    NoVideo,
}

/// Where the picture of a view stands.
#[derive(Default)]
enum Live {
    /// not asked: nobody sees it, or there is none
    #[default]
    Off,
    /// asked, since when; `shown` once a picture came
    On { heard: Arc<Mutex<Option<Status>>>, since: Instant, shown: Option<Instant>, _watch: Watch },
    /// it ended: asked again then
    Again(Instant),
    /// it ended too many times
    Cut,
}

struct Finger {
    pinch: bool,
    /// where it was last, in fractions of the screen as shown
    at: (f64, f64),
}

/// What a screen shown keeps, from the moment it shows until it no longer does.
#[derive(Default)]
pub(super) struct View {
    pub window: Option<String>,
    /// its window is covered, minimised or hidden
    hidden: bool,
    version: Option<Version>,
    live: Live,
    tries: u32,
    /// its pictures are shown, one after the other: this system plays no video, or this one did not show
    pictures: bool,
    video: NativeSurface,
    pixels: Pixels,
    finger: Option<Finger>,
    moved: Option<Instant>,
    pub focused: bool,
    /// the keyboard came by the keyboard
    ringed: bool,
    /// how many times the agent touched it, and when the last one was told
    touches: Option<u64>,
    ring: Option<Instant>,
}

impl View {
    #[cfg(test)]
    pub fn size(&self) -> (u32, u32) {
        self.pixels.size()
    }

    #[cfg(all(test, target_os = "macos"))]
    pub fn video_size(&self) -> Option<[u32; 2]> {
        self.video.latest_transfer_and_display_size().map(|(_, size)| size)
    }

    /// A picture is on the screen, and more are to come.
    pub fn shows(&self) -> bool {
        matches!(self.live, Live::On { shown: Some(_), .. })
    }

    pub fn cut(&self) -> bool {
        matches!(self.live, Live::Cut)
    }

    /// What changed by itself since the last look, and when to look again.
    fn advance(&mut self) -> (bool, Option<Instant>) {
        let mut changed = false;
        let mut next = None;
        if let Some(at) = self.ring {
            let over = at + Duration::from_secs_f32(RING);
            if Instant::now() >= over {
                self.ring = None;
                changed = true;
            } else {
                next = Some(over);
            }
        }
        if let Live::On { heard, since, shown, .. } = &mut self.live {
            let said = heard.lock().unwrap_or_else(PoisonError::into_inner).take();
            if said == Some(Status::Shown) {
                *shown = Some(Instant::now());
                changed = true;
            }
            // a video says by itself that none came
            let late = *since + FIRST;
            let waits = shown.is_none() && self.pictures;
            if said == Some(Status::NoVideo) {
                (self.pictures, self.live) = (true, Live::Off);
                changed = true;
            } else if said == Some(Status::Ended) || (waits && Instant::now() >= late) {
                if shown.is_some_and(|shown| shown.elapsed() >= LASTED) {
                    self.tries = 0;
                }
                self.live = if self.tries < TRIES { Live::Again(Instant::now() + AGAIN) } else { Live::Cut };
                self.tries += 1;
                changed = true;
            } else if waits {
                next = Some(next.map_or(late, |next| next.min(late)));
            }
        }
        if let Live::Again(at) = self.live {
            next = Some(next.map_or(at, |next| next.min(at)));
        }
        (changed, next)
    }
}

/// The device `id` when its screen can be seen.
fn live<'a>(app: &'a Snowkite, id: &str) -> Option<&'a SimulatorState> {
    app.state.simulators.all().get(id).filter(|simulator| simulator.phase == SimulatorPhase::Live && simulator.size.is_some())
}

/// It is on screen: its picture is asked for.
fn mount(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    let pictures = !video::PLAYS;
    #[cfg(test)]
    let pictures = pictures || app.simulator.pictures_only;
    let view = View { window: tx.window_key().map(str::to_owned), hidden: !tx.window_visible(), pictures, ..View::default() };
    app.simulator.views.insert(spot.clone(), view);
    follow(app, tx);
}

/// It is no longer: the finger is lifted, and the picture left.
fn unmount(app: &mut Snowkite, spot: &Spot) {
    let_go(app, spot);
    if spot.seat == Seat::Panel {
        eyes::pointing::stop(app, &spot.id);
    }
    app.simulator.views.remove(spot);
}

/// Watches the screens someone can see, and nothing else, since the host draws each of their pictures for whoever asks.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let connected = app.state.store.connection() == Connection::Live;
    let spots: Vec<Spot> = app.simulator.views.keys().cloned().collect();
    for spot in spots {
        let device = live(app, &spot.id);
        let version = device.map(|device| (device.udid.clone(), device.since.to_bits()));
        let touches = device.and_then(|device| device.pointer.as_ref()).map_or(0, |pointer| pointer.touches);
        let Some(view) = app.simulator.views.get_mut(&spot) else { continue };
        // the first count told is of touches made before
        if view.touches.replace(touches).is_some_and(|before| touches > before) {
            view.ring = Some(Instant::now());
        }
        let wanted = version.filter(|_| connected && !view.hidden);
        if wanted.is_none() && view.version.is_some() {
            let_go(app, &spot);
        }
        let Some(view) = app.simulator.views.get_mut(&spot) else { continue };
        if view.version != wanted {
            if wanted.is_some() {
                (view.pixels, view.video) = (Pixels::new(), NativeSurface::new());
            }
            (view.version, view.live, view.tries) = (wanted, Live::Off, 0);
        }
        let due = match view.live {
            Live::Off => view.version.is_some(),
            Live::Again(at) => Instant::now() >= at,
            _ => false,
        };
        if due {
            start(app, &spot);
        }
        tx.wake_after(Duration::ZERO);
    }
}

fn start(app: &mut Snowkite, spot: &Spot) {
    let Some(link) = app.link.clone() else { return };
    let waker = app.waker.clone();
    let Some(view) = app.simulator.views.get_mut(spot) else { return };
    let heard: Arc<Mutex<Option<Status>>> = Arc::default();
    let (told, wake, mut last) = (heard.clone(), waker.clone(), None);
    let mut tell = move |status| {
        if last != Some(status) {
            last = Some(status);
            *told.lock().unwrap_or_else(PoisonError::into_inner) = Some(status);
            if let Some(wake) = &wake {
                wake();
            }
        }
    };
    let watch = if view.pictures {
        let drawn = view.pixels.clone();
        watch(link, Source::Simulator { id: spot.id.clone() }, move |seen| {
            let (status, spare) = match seen {
                // drawn by the next frame, without the view being built again
                Seen::Picture(frame) => (Status::Shown, drawn.replace(frame.width, frame.height, frame.rgba)),
                // the one before stays, and the next one follows
                Seen::Unreadable => return Vec::new(),
                Seen::Ended(_) => (Status::Ended, Vec::new()),
            };
            tell(status);
            spare
        })
    } else {
        if let Some(waker) = waker {
            view.video.set_waker(waker);
        }
        let told = move |told| tell(if told == Told::Shown { Status::Shown } else { Status::NoVideo });
        let Some(watch) = video::start(link, spot.id.clone(), view.video.clone(), told) else { return };
        watch
    };
    view.live = Live::On { heard, since: Instant::now(), shown: None, _watch: watch };
}

/// Asked for again by the user.
fn ask_again(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    if let Some(view) = app.simulator.views.get_mut(spot) {
        (view.live, view.tries) = (Live::Off, 0);
    }
    follow(app, tx);
}

/// Once a frame of each window: whether its screens are still seen, and what their pictures became.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let (window, hidden) = (tx.window_key().map(str::to_owned), !tx.window_visible());
    let mut changed = false;
    let mut next: Option<Instant> = None;
    for view in app.simulator.views.values_mut() {
        if view.window == window && view.hidden != hidden {
            view.hidden = hidden;
            changed = true;
        }
        let (moved, then) = view.advance();
        changed |= moved || then.is_some_and(|then| then <= Instant::now());
        next = match (next, then) {
            (Some(next), Some(then)) => Some(next.min(then)),
            (next, then) => next.or(then),
        };
    }
    if changed {
        follow(app, tx);
    } else if let Some(next) = next {
        tx.wake_after(next.saturating_duration_since(Instant::now()));
    }
    changed
}

/// Sends what the user did to the device, or to all those of the session: nothing is kept for later. Only a press, a key
/// or words say why they cannot.
fn send(app: &mut Snowkite, spot: &Spot, input: SimulatorInput, tx: &mut Tx) {
    if !can(&app.state.store, "simulatorInput", None) {
        return;
    }
    if app.state.store.connection() != Connection::Live {
        if !matches!(
            input,
            SimulatorInput::Wheel { .. }
                | SimulatorInput::Touch { r#type: TouchType::Move | TouchType::End, .. }
                | SimulatorInput::Pinch { r#type: TouchType::Move | TouchType::End, .. }
        ) {
            app.warn(t().common.notices.not_connected, tx);
        }
        return;
    }
    leave(app, spot, input);
}

fn leave(app: &Snowkite, spot: &Spot, input: SimulatorInput) {
    let all = spot.seat == Seat::Panel && together(app, session_of_simulator(&spot.id));
    let message = ClientMessage::SimulatorInput { session_id: spot.id.clone(), input, all };
    app.outbox.send(&serde_json::to_value(message).unwrap_or_default());
}

fn touch(pinch: bool, r#type: TouchType, (x, y): (f64, f64)) -> SimulatorInput {
    if pinch { SimulatorInput::Pinch { r#type, x, y } } else { SimulatorInput::Touch { r#type, x, y } }
}

/// Lifts the finger where it was: the screen goes while it is pressed. Said to nobody when the server is gone.
fn let_go(app: &mut Snowkite, spot: &Spot) {
    if let Some(finger) = app.simulator.views.get_mut(spot).and_then(|view| view.finger.take()) {
        leave(app, spot, touch(finger.pinch, TouchType::End, finger.at));
    }
}

fn held(mods: Mods) -> Held {
    // off macOS `cmd` is the Control key, which `ctrl` says already
    Held { meta: mods.logo || (mods.cmd && !mods.ctrl), ctrl: mods.ctrl, alt: mods.alt, shift: mods.shift }
}

const MAC: bool = cfg!(target_os = "macos");

/// The key held to touch with two fingers.
pub(super) const PINCH_KEY: &str = if MAC { "⌥" } else { "Ctrl" };

fn points(app: &Snowkite, spot: &Spot) -> bool {
    spot.seat == Seat::Panel && eyes::pointing::is_on(app, &spot.id)
}

fn hover(app: &mut Snowkite, spot: &Spot, pointer: PointerEvent, tx: &mut Tx) {
    if points(app, spot) {
        eyes::pointing::ask(app, &spot.id, (f64::from(pointer.w), f64::from(pointer.h)), (f64::from(pointer.x), f64::from(pointer.y)), false, tx);
    }
}

fn drag(app: &mut Snowkite, spot: &Spot, drag: &mut Drag, tx: &mut Tx) {
    if points(app, spot) {
        if drag.phase == Phase::Up && !drag.cancelled() {
            eyes::pointing::ask(app, &spot.id, (f64::from(drag.w), f64::from(drag.h)), (f64::from(drag.x), f64::from(drag.y)), true, tx);
        }
        return;
    }
    let at = screen_fraction((f64::from(drag.w), f64::from(drag.h)), (f64::from(drag.x), f64::from(drag.y)));
    if drag.phase == Phase::Down {
        tx.focus(spot.key(), false);
        if spot.seat == Seat::Panel {
            chooses(app, &spot.id);
        }
    }
    let Some(view) = app.simulator.views.get_mut(spot) else { return };
    let input = match drag.phase {
        Phase::Down => {
            let pinch = pinches(held(tx.mods()), MAC);
            (view.finger, view.moved) = (Some(Finger { pinch, at }), None);
            touch(pinch, TouchType::Begin, at)
        }
        Phase::Move => {
            let Some(finger) = &mut view.finger else { return };
            finger.at = at;
            if view.moved.is_some_and(|moved| moved.elapsed() < MOVE_EVERY) {
                return;
            }
            view.moved = Some(Instant::now());
            touch(finger.pinch, TouchType::Move, at)
        }
        Phase::Up => {
            let Some(finger) = view.finger.take() else { return };
            touch(finger.pinch, TouchType::End, if drag.cancelled() { finger.at } else { at })
        }
    };
    send(app, spot, input, tx);
}

fn wheel(app: &mut Snowkite, spot: &Spot, wheel: WheelEvent, size: (f32, f32), tx: &mut Tx) -> bool {
    let side = (f64::from(size.0), f64::from(size.1));
    if (wheel.dx, wheel.dy) != (0.0, 0.0) && side.0 > 0.0 && side.1 > 0.0 {
        let (x, y) = screen_fraction(side, (f64::from(wheel.x), f64::from(wheel.y)));
        // Rune says where the content goes, a browser where the page scrolls to
        let (dx, dy) = (0.0 - f64::from(wheel.dx) / side.0, 0.0 - f64::from(wheel.dy) / side.1);
        send(app, spot, SimulatorInput::Wheel { x, y, dx, dy }, tx);
        if points(app, spot) {
            eyes::pointing::moved(app, &spot.id, (x, y), tx);
        }
    }
    true
}

fn key(app: &mut Snowkite, spot: &Spot, event: &KeyEvent, tx: &mut Tx) -> bool {
    if points(app, spot) && !kept_by_app(event) {
        eyes::pointing::key(app, &spot.id, event);
        return true;
    }
    if kept_by_app(event) || !can(&app.state.store, "simulatorInput", None) {
        return false;
    }
    let Some(input) = named(&event.key).and_then(|(name, _)| key_input(&name, held(event.mods), MAC)) else { return false };
    send(app, spot, input, tx);
    true
}

/// What the user pasted, or composed with a dead key or an input method, while a screen of this window has the keyboard.
pub(super) fn typed(app: &mut Snowkite, words: &str, tx: &mut Tx) -> bool {
    let window = tx.window_key().map(str::to_owned);
    let Some(spot) = app.simulator.views.iter().find(|(_, view)| view.focused && view.window == window).map(|(spot, _)| spot.clone()) else { return false };
    if points(app, &spot) {
        return true;
    }
    for text in text_pieces(words) {
        send(app, &spot, SimulatorInput::Text { text: text.into() }, tx);
    }
    true
}

/// The device as it is now: its start, its failure, its screen, or that there is none (a window of its own outlives it).
/// `alone`: it has the whole of its place.
pub(super) fn stage(app: &Snowkite, spot: &Spot, alone: bool, cx: &mut Cx<Snowkite>) -> El {
    let Some(simulator) = app.state.simulators.all().get(&spot.id) else { return notes::none_here(app, spot, cx) };
    match simulator.phase {
        SimulatorPhase::Starting => notes::starting(app, spot, simulator, cx),
        SimulatorPhase::Failed => notes::failed(app, spot, simulator),
        _ => screen(app, spot, simulator, alone, cx),
    }
}

/// The black of the edge of a device, whatever the theme.
const FRAME: u32 = 0x05_05_06;

/// The device's screen, live: a press touches it, a drag swipes, the wheel scrolls, and the keys typed while it has the
/// focus go to it.
fn screen(app: &Snowkite, spot: &Spot, simulator: &SimulatorState, alone: bool, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let drives = can(&app.state.store, "simulatorInput", None);
    let view = app.simulator.views.get(spot);
    let covered = spot.seat == Seat::Panel && eyes::player(app, &spot.id, cx).is_some();
    let (left, on, to) = (spot.clone(), spot.clone(), spot.clone());
    let at = spot.clone();
    let mut place = el()
        .key(spot.key())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_corners([0.0; 4])
        .fill(c.canvas)
        .role("application")
        .label(if drives { words.view } else { words.watched })
        .on_mount(move |app: &mut Snowkite, tx: &mut Tx| mount(app, &at, tx))
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| unmount(app, &left));
    if view.is_some_and(View::cut) {
        return place.child(notes::cut(app, simulator, move |app: &mut Snowkite, tx: &mut Tx| ask_again(app, &on, tx)));
    }
    if !covered {
        place = place.focusable(true).on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| key(app, &on, event, tx)).on_focus_change(
            move |app: &mut Snowkite, focused, tx: &mut Tx| {
                if let Some(view) = app.simulator.views.get_mut(&to) {
                    (view.focused, view.ringed) = (focused, focused && tx.focus_visible());
                }
            },
        );
    }
    let (Some(size), Some([width, height])) = (&simulator.size, cx.layout_size(&spot.key())) else { return place };
    let turned = simulator.orientation == SimulatorOrientation::LandscapeLeft;
    let upright = size.width.max(1) as f32 / size.height.max(1) as f32;
    let ratio = if turned { 1.0 / upright } else { upright };
    let edge = if alone && spot.seat == Seat::Panel { 20.0 } else { 12.0 };
    let long = (width - 2.0 * edge).min((height - 2.0 * edge) * ratio).max(0.0);
    let tall = long / ratio;
    let short = if turned { tall } else { long };
    let round = short * if simulator.family == DeviceFamily::Ipad { 0.035 } else { 0.15 };
    let frame = short * 0.025;
    let around = |out: f32, color: Color| el().absolute(-out, -out).size(long + 2.0 * out, tall + 2.0 * out).radius(round + out).fill(color).a11y_hidden();

    let cursor_shown = app.state.store.preferences().and_then(|preferences| preferences.agent_cursor).unwrap_or(true);
    let act = simulator.act.as_ref().filter(|_| cursor_shown && !points(app, spot));
    let ink = Color::srgb(tags::dark_enough_for_white(tags::color(name_of(app, session_of_simulator(&spot.id)))).packed());
    let mut body = el().key(format!("{}-body", spot.key())).absolute((width - long) / 2.0, (height - tall) / 2.0).size(long, tall);
    if view.is_some_and(|view| view.focused && view.ringed) {
        let out = frame + if act.is_some() { 9.0 } else { 2.0 };
        body = body.child(around(out, c.accent.alpha(0.55)));
        if act.is_some() {
            body = body.child(around(frame + 7.0, c.canvas));
        }
    }
    body = if act.is_some() { body.child(around(frame + 5.0, ink)).child(around(frame + 3.0, c.canvas)) } else { body.child(around(frame + 1.0, c.line)) };
    body = body.child(around(frame, Color::srgb(FRAME)));

    // what an iPhone turned shows still comes upright; an Android device turns its own
    let lies = turned && simulator.platform.is_none();
    let (wide, high) = if lies { (tall, long) } else { (long, tall) };
    let picture =
        el().key("picture").absolute((long - wide) / 2.0, (tall - high) / 2.0).size(wide, high).rotate(if lies { FRAC_PI_2 } else { 0.0 }).instant_changes().a11y_hidden();
    let picture = match view {
        Some(view) if view.pictures => picture.pixels(&view.pixels),
        Some(view) => picture.native_surface(&view.video, SurfaceFit::Stretch),
        None => picture,
    };
    let mut shown = el()
        .key(spot.stage())
        .absolute(0.0, 0.0)
        .size(long, tall)
        .radius(round)
        .clip_rounded(round)
        .fill(Color::srgb(FRAME))
        .role("image")
        .label(simulator.name.clone())
        .child(picture);
    if !covered {
        let (touched, scrolled, hovered) = (spot.clone(), spot.clone(), spot.clone());
        shown = shown
            .on_pointer_move_local(move |app: &mut Snowkite, pointer: PointerEvent, tx: &mut Tx| hover(app, &hovered, pointer, tx))
            .on_drag(move |app: &mut Snowkite, dragged: &mut Drag, tx: &mut Tx| drag(app, &touched, dragged, tx))
            .on_wheel(move |app: &mut Snowkite, event: WheelEvent, tx: &mut Tx| wheel(app, &scrolled, event, (long, tall), tx));
    }
    body = body.child(shown);
    if !view.is_some_and(View::shows) {
        let waits = icons::sized(icons::starting(), sizes::ICON_LG).color(Color::WHITE.alpha(0.7));
        body = body.child(el().key("waits").absolute(0.0, 0.0).w_full().h_full().center().role("status").label(words.steps.picture).child(waits));
    }
    body = body.children(eyes::marks(app, &spot.id, (long, tall), round).filter(|_| spot.seat == Seat::Panel));
    if points(app, spot) {
        body = body.children(eyes::pointing::overlay(app, &spot.id, (long, tall)).map(|over| over.radius(round).clip_rounded(round))).cursor(Cursor::Crosshair);
    }
    if let Some(finger) = view.and_then(|view| view.finger.as_ref()).filter(|finger| finger.pinch) {
        let (x, y) = (finger.at.0 as f32, finger.at.1 as f32);
        let mark = |name: &str, x: f32, y: f32| {
            let mark = el().key(name.to_owned()).absolute(x * long - 17.0, y * tall - 17.0).size(34.0, 34.0).radius(17.0);
            mark.border(2.0, c.accent).fill(c.accent.alpha(0.18)).a11y_hidden()
        };
        body = body.child(mark("finger-own", x, y)).child(mark("finger-other", 1.0 - x, 1.0 - y));
    }
    if let Some(act) = act {
        let (x, y) = simulator.pointer.as_ref().map_or((0.5, 0.5), |pointer| (pointer.x as f32, pointer.y as f32));
        let ring = view.filter(|view| view.ring.is_some()).and_then(|view| view.touches);
        let said = words.acts.get(act.as_str()).unwrap_or_default();
        body = body.child(el().key("driver").absolute(0.0, 0.0).a11y_hidden().child(agent_cursor(app, ink, sizes::TEXT_MD, (x * long, y * tall), ring, said)));
    }
    place = place.child(body);
    // turns the input method on, for dead keys and compositions
    if drives && view.is_some_and(|view| view.focused) {
        place = place.child(el().absolute(0.0, 0.0).size(1.0, 1.0).ime_cursor());
    }
    place
}
