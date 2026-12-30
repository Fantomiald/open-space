//! The page of one browser of a session as its pictures come, and the user's clicks, drags, scrolls, keys and accents
//! over it sent back: `BrowserScreen` and `DriverOverlay` of `src/command/BrowserView.tsx`. The stream, the decoding and
//! where the pointer is on the page are in `snowkite_core::state::workspace::picture`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use rune::{
    Align, Color, Curve, Cx, Drag, Easing, El, Key, KeyEvent, MagnifyEvent, Mods, Phase, PhysicalInput, Pixels, PointerButton, PointerEvent, SurfaceFit, TextStyle, Transition, Tx,
    WheelEvent, col, el, row, text,
};
use serde_json::{Value, json};
use snowkite_core::protocol::{BrowserFormat, BrowserState, Session, SubagentInfo};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::layout::{Point, Size};
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::lanes::{CHROME_LANE, SHARED_LANE, Zoom, browser_action_of, browser_tool, launched_by_looking, modifiers_of, zoom_at};
use snowkite_core::state::workspace::picture::{Button as Pressed, Hands, Seen, Source, Stage, Watch, watch};
use snowkite_core::state::workspace::reach_of;
use snowkite_core::words::t;

use super::pointing;
use crate::Snowkite;
use crate::icons;
use crate::kit::Button;
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::shared::marks::{away_note, can};
use crate::theme::{sizes, tags};

/// Where a browser is seen: in its session's window, floating over the windows, or in a window of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Seat {
    Panel,
    Pip,
    Out,
}

/// One browser seen in one place. Each has its own picture, hands and zoom.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    pub seat: Seat,
    pub session: String,
    pub lane: u64,
}

impl Spot {
    pub fn new(seat: Seat, session: &str, lane: u64) -> Self {
        Self { seat, session: session.to_owned(), lane }
    }

    /// The key of the element that shows the page and has the keyboard.
    pub fn key(&self) -> String {
        let seat = match self.seat {
            Seat::Panel => "panel",
            Seat::Pip => "pip",
            Seat::Out => "out",
        };
        format!("browser-{seat}-{}-{}", self.session, self.lane)
    }
}

/// What a browser on screen keeps, from the moment it shows until it no longer does.
#[derive(Default)]
pub(super) struct View {
    live: Option<Live>,
    said: Status,
    hands: Hands,
    /// the size the page was last laid out at, in points
    area: (f64, f64),
    /// the keyboard goes to the page
    pub focused: bool,
    pub window: Option<String>,
    since: Option<Instant>,
    /// none: the page as it is
    zoom: Option<Zoom>,
    /// it was seen running: closed since, it comes back on demand only
    seen: bool,
    /// how many times the agent clicked there, and when the last one was told
    clicks: u64,
    ring: Option<Instant>,
}

/// One picture being watched. Its own pixels and words: one left behind writes to nobody.
struct Live {
    source: Source,
    /// which connection to the session's computer it came through
    reach: u64,
    pixels: Pixels,
    heard: Arc<Mutex<Option<Status>>>,
    _watch: Watch,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Status {
    #[default]
    Waiting,
    Shown,
    Ended,
}

impl View {
    /// The size of the picture shown.
    pub fn size(&self) -> (u32, u32) {
        self.live.as_ref().map_or((0, 0), |live| live.pixels.size())
    }

    fn stage(&self, area: (f32, f32)) -> Stage {
        Stage { area: (f64::from(area.0), f64::from(area.1)), picture: self.size() }
    }

    fn now(&mut self) -> f64 {
        self.since.get_or_insert_with(Instant::now).elapsed().as_secs_f64()
    }

    /// What the stream said since the last frame, and the end of a click's ring: true when the view changed.
    pub fn poll(&mut self) -> bool {
        let heard = self.live.as_ref().and_then(|live| live.heard.lock().unwrap_or_else(PoisonError::into_inner).take());
        let over = self.ring.is_some_and(|at| at.elapsed().as_secs_f32() > RING);
        if over {
            self.ring = None;
        }
        if let Some(status) = heard {
            self.said = status;
        }
        over || heard.is_some()
    }

    #[cfg(all(test, feature = "tooling"))]
    pub fn pixels(&self) -> Option<&Pixels> {
        self.live.as_ref().map(|live| &live.pixels)
    }

    pub fn zoom(&self) -> Zoom {
        self.zoom.unwrap_or(Zoom::NONE)
    }
}

/// How long the ring of an agent's click grows, in seconds; it fades as it ends.
pub const RING: f32 = 0.35;

/// What stands in place of the page, or nothing: the page.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stand {
    /// the session's machine does not answer
    Away,
    /// no Chrome on the session's computer
    Missing,
    Closed,
    Page,
}

pub(super) fn session_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

pub(super) fn machine_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a str> {
    session_of(app, id)?.machine.as_deref()
}

pub(super) fn browser_of<'a>(app: &'a Snowkite, session: &str, lane: u64) -> Option<&'a BrowserState> {
    app.state.workspace.browsers.get(session, lane)
}

/// The page a browser shows.
pub(super) fn tab_of(browser: &BrowserState) -> Option<&snowkite_core::protocol::BrowserTab> {
    browser.tabs.iter().find(|tab| Some(&tab.id) == browser.active.as_ref())
}

fn stand(app: &Snowkite, spot: &Spot, seen: bool, said: Status) -> Stand {
    let machine = machine_of(app, &spot.session);
    if reach_of(&app.state.store, machine).is_none() {
        Stand::Away
    } else if !app.state.store.home(machine).browser_available {
        Stand::Missing
    } else if said == Status::Ended || ((seen || !launched_by_looking(spot.lane)) && browser_of(app, &spot.session, spot.lane).is_none()) {
        Stand::Closed
    } else {
        Stand::Page
    }
}

/// It is on screen: its picture is asked for, which starts the session's own browser.
pub(super) fn mount(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    app.browser.views.insert(spot.clone(), View { window: tx.window_key().map(str::to_owned), ..View::default() });
    follow(app);
}

/// It is no longer: what is held on the page is let go of, and the picture left.
pub(super) fn unmount(app: &mut Snowkite, spot: &Spot) {
    app.browser.pointing.take_if(|pointing| pointing.spot == *spot);
    let_go(app, spot);
    app.browser.views.remove(spot);
}

/// Watches what is on screen and can be, once, and nothing else. A picture that ended is not asked again by itself.
pub(super) fn follow(app: &mut Snowkite) {
    let spots: Vec<Spot> = app.browser.views.keys().cloned().collect();
    for spot in spots {
        let running = browser_of(app, &spot.session, spot.lane);
        let clicks = running.and_then(|browser| browser.pointer.as_ref()).map_or(0, |pointer| pointer.clicks);
        let running = running.is_some();
        let reach = reach_of(&app.state.store, machine_of(app, &spot.session));
        let Some(view) = app.browser.views.get_mut(&spot) else { continue };
        // the first count told is of clicks made before
        if view.seen && clicks > view.clicks {
            view.ring = Some(Instant::now());
        }
        view.clicks = clicks;
        view.seen |= running;
        let seen = view.seen;
        let live = view.live.as_ref().map(|live| live.reach);
        if stand(app, &spot, seen, Status::Waiting) != Stand::Page {
            if live.is_some() {
                leave(app, &spot);
            }
        } else if live != reach {
            start(app, &spot, reach.unwrap_or_default());
        }
    }
}

fn leave(app: &mut Snowkite, spot: &Spot) {
    let_go(app, spot);
    if let Some(view) = app.browser.views.get_mut(spot) {
        view.live = None;
        view.said = Status::Waiting;
        view.zoom = None;
    }
}

fn start(app: &mut Snowkite, spot: &Spot, reach: u64) {
    leave(app, spot);
    let (Some(link), Ok(lane)) = (app.link.clone(), u32::try_from(spot.lane)) else { return };
    let source = Source::Browser { session: spot.session.clone(), lane };
    let pixels = Pixels::new();
    let heard: Arc<Mutex<Option<Status>>> = Arc::default();
    let (drawn, told, waker) = (pixels.clone(), heard.clone(), app.waker.clone());
    let mut last = Status::Waiting;
    let watch = watch(link, source.clone(), move |seen| {
        let (status, spare) = match seen {
            // drawn by the next frame, without the view being built again
            Seen::Picture(frame) => (Status::Shown, drawn.replace(frame.width, frame.height, frame.rgba)),
            // the one before stays, and the next one follows
            Seen::Unreadable => return Vec::new(),
            Seen::Ended(_) => (Status::Ended, Vec::new()),
        };
        if status != last {
            last = status;
            *told.lock().unwrap_or_else(PoisonError::into_inner) = Some(status);
            if let Some(wake) = &waker {
                wake();
            }
        }
        spare
    });
    if let Some(view) = app.browser.views.get_mut(spot) {
        view.live = Some(Live { source, reach, pixels, heard, _watch: watch });
    }
}

/// Asked for again by the user.
fn reopen(app: &mut Snowkite, spot: &Spot) {
    leave(app, spot);
    if let Some(view) = app.browser.views.get_mut(spot) {
        view.seen = false;
    }
    follow(app);
}

/// Sends what the user did to the page: nothing is kept for later. Only a press, a key or words say why they cannot.
pub(super) fn send(app: &mut Snowkite, spot: &Spot, input: impl IntoIterator<Item = Value>, tx: &mut Tx) {
    if !can(&app.state.store, "browserInput", machine_of(app, &spot.session)) {
        return;
    }
    for one in input {
        if app.state.store.connection() != Connection::Live {
            if one["type"] == "mousePressed" || one["type"] == "keyDown" || one["kind"] == "text" {
                app.warn(t().common.notices.not_connected, tx);
            }
            continue;
        }
        if let Some(message) = app.browser.views.get(spot).and_then(|view| view.live.as_ref()?.source.input(one)) {
            app.outbox.send(&message);
        }
    }
}

/// Releases what is held on the page. Said to nobody when the server is gone.
fn let_go(app: &mut Snowkite, spot: &Spot) {
    let Some(view) = app.browser.views.get_mut(spot) else { return };
    let held = view.hands.let_go();
    let Some(live) = &view.live else { return };
    for message in held.into_iter().filter_map(|one| live.source.input(one)) {
        app.outbox.send(&message);
    }
}

/// The key as a browser names it (KeyboardEvent.key and .code); None for one a page has no use for. The code is the one
/// of a US keyboard, empty for what is neither a letter nor a digit: it counts only when Rune gives no physical key.
pub fn named(key: &Key) -> Option<(String, String)> {
    let typed = |text: String| {
        let mut letters = text.chars();
        let code = match (letters.next(), letters.next()) {
            (Some(' '), None) => "Space".to_owned(),
            (Some(letter), None) if letter.is_ascii_alphabetic() => format!("Key{}", letter.to_ascii_uppercase()),
            (Some(digit), None) if digit.is_ascii_digit() => format!("Digit{digit}"),
            _ => String::new(),
        };
        Some((text, code))
    };
    let name = match key {
        Key::Text(text) => return typed(text.clone()),
        Key::Command(letter) => return typed(letter.to_string()),
        Key::Function(number) => return Some((format!("F{number}"), format!("F{number}"))),
        Key::Enter => "Enter",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Insert => "Insert",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        _ => return None,
    };
    Some((name.to_owned(), name.to_owned()))
}

pub(super) fn modifiers(mods: Mods) -> u8 {
    // off macOS `cmd` is the Control key, which `ctrl` says already
    modifiers_of(mods.alt, mods.ctrl, mods.logo || (mods.cmd && !mods.ctrl), mods.shift)
}

/// Quit, close, hide and minimise stay the app's; paste comes back as the text of the clipboard.
pub fn kept_by_app(event: &KeyEvent) -> bool {
    event.mods.cmd && matches!(event.key, Key::Command('q' | 'w' | 'h' | 'm' | 'v'))
}

fn key_down(app: &mut Snowkite, spot: &Spot, event: &KeyEvent, tx: &mut Tx) -> bool {
    if kept_by_app(event) {
        return false;
    }
    if pointing::is_on(app, spot) {
        return pointing::key(app, event);
    }
    let (Some((name, code)), Some(view)) = (named(&event.key), app.browser.views.get_mut(spot)) else { return false };
    let code = tx.physical_key().and_then(rune::dom_code).unwrap_or(&code);
    let input = view.hands.key_down(&name, code, modifiers(event.mods));
    send(app, spot, [input], tx);
    true
}

/// The release of a physical key. `on_key_up` alone would miss some: a key let go after shift can come up as a dead one,
/// which has no name.
fn physical(app: &mut Snowkite, spot: &Spot, event: &PhysicalInput, tx: &mut Tx) -> bool {
    let PhysicalInput::Key { key, mods, pressed: false, .. } = event else { return false };
    let Some(code) = rune::dom_code(*key) else { return false };
    let input = app.browser.views.get_mut(spot).and_then(|view| view.hands.key_up("", code, modifiers(*mods)));
    let taken = input.is_some();
    send(app, spot, input, tx);
    taken
}

/// The release of a key Rune gives no physical code for.
fn key_up(app: &mut Snowkite, spot: &Spot, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((name, code)) = named(&event.key) else { return false };
    let input = app.browser.views.get_mut(spot).and_then(|view| view.hands.key_up(&name, &code, modifiers(event.mods)));
    let taken = input.is_some();
    send(app, spot, input, tx);
    taken
}

fn drag(app: &mut Snowkite, spot: &Spot, drag: &mut Drag, tx: &mut Tx) {
    let held = modifiers(tx.mods());
    let at = (f64::from(drag.x), f64::from(drag.y));
    if pointing::is_on(app, spot) {
        if drag.phase == Phase::Up && !drag.cancelled() {
            pointing::ask(app, spot, (f64::from(drag.w), f64::from(drag.h)), at, true, tx);
        }
        return;
    }
    let Some(view) = app.browser.views.get_mut(spot) else { return };
    // its own points, whatever the zoom draws it at
    let stage = view.stage((drag.w, drag.h));
    let input = match drag.phase {
        Phase::Down => {
            tx.focus(spot.key(), false);
            let button = match tx.button() {
                PointerButton::Secondary => Pressed::Right,
                PointerButton::Middle => Pressed::Middle,
                _ => Pressed::Left,
            };
            view.hands.press(&stage, at, button, drag.clicks, held)
        }
        Phase::Move => {
            let now = view.now();
            view.hands.drag(&stage, at, held, now)
        }
        Phase::Up => view.hands.release(&stage, at, drag.clicks, held),
    };
    send(app, spot, input, tx);
}

fn hover(app: &mut Snowkite, spot: &Spot, pointer: PointerEvent, tx: &mut Tx) {
    if pointing::is_on(app, spot) {
        return pointing::ask(app, spot, (f64::from(pointer.w), f64::from(pointer.h)), (f64::from(pointer.x), f64::from(pointer.y)), false, tx);
    }
    let held = modifiers(tx.mods());
    if let Some(view) = app.browser.views.get_mut(spot) {
        let (stage, now) = (view.stage((pointer.w, pointer.h)), view.now());
        let input = view.hands.hover(&stage, (f64::from(pointer.x), f64::from(pointer.y)), held, now);
        send(app, spot, input, tx);
    }
    // nothing of the window changes
    tx.live_only();
}

fn wheel(app: &mut Snowkite, spot: &Spot, wheel: WheelEvent, tx: &mut Tx) -> bool {
    // Rune says where the content goes, a browser where the page scrolls to
    let delta = (0.0 - f64::from(wheel.dx), 0.0 - f64::from(wheel.dy));
    let Some(view) = app.browser.views.get(spot).filter(|_| delta != (0.0, 0.0)) else { return true };
    let stage = Stage { area: view.area, picture: view.size() };
    let input = view.hands.wheel(&stage, (f64::from(wheel.x), f64::from(wheel.y)), delta);
    send(app, spot, input, tx);
    true
}

/// A pinch, or the wheel with Ctrl: it zooms the view around the pointer instead of scrolling the page.
fn pinch(app: &mut Snowkite, spot: &Spot, pinch: MagnifyEvent, tx: &mut Tx) -> bool {
    if let Some(view) = app.browser.views.get_mut(spot).filter(|view| view.live.is_some()) {
        let size = Size { width: view.area.0, height: view.area.1 };
        let at = Point { x: f64::from(pinch.x), y: f64::from(pinch.y) };
        let zoom = view.zoom();
        view.zoom = Some(zoom_at(zoom, zoom.scale * (1.0 + f64::from(pinch.delta)), at, size, Point { x: 0.0, y: 0.0 }));
        tx.instant();
    }
    true
}

/// Who works in a browser and with which Playwright tool: its view outlines the page and shows its cursor.
struct Driver<'a> {
    name: &'a str,
    tool: &'a str,
}

/// Who works in the browser of `lane` right now: the session's agent in its own or the shared one, a tester in its own.
fn driver<'a>(app: &'a Snowkite, spot: &Spot) -> Option<Driver<'a>> {
    let session = session_of(app, &spot.session).filter(|session| is_running(session))?;
    if spot.lane == CHROME_LANE {
        return None;
    }
    let events = app.state.store.log(&session.id)?.events();
    if spot.lane == 0 || spot.lane == SHARED_LANE {
        return Some(Driver { name: &session.name, tool: browser_tool(events, None)? });
    }
    let of_lane = |agent: &&SubagentInfo| agent.r#type == format!("browser-tester-{}", spot.lane);
    let tester = session.subagents.iter().find(of_lane)?;
    Some(Driver { name: &tester.name, tool: browser_tool(events, Some(&tester.id))? })
}

/// The agent at work in the page: an outline in its colour round the page, and its cursor gliding to each point its
/// mouse goes to, with what it does next to it.
fn overlay(app: &Snowkite, view: &View, browser: Option<&BrowserState>, driver: &Driver) -> El {
    let ink = Color::srgb(tags::dark_enough_for_white(tags::color(driver.name)).packed());
    let [left, top, width, height] = page_box(view, browser);
    let em = (width * 15.0 / 1568.0).clamp(10.0, 15.0);
    let mut stage = el().key("stage").absolute(left, top).size(width, height).border(2.0, ink).a11y_hidden();
    if let Some(pointer) = browser.and_then(|browser| browser.pointer.as_ref()) {
        let words = &t().session.browser;
        let action = words.actions.get(browser_action_of(driver.tool)).unwrap_or(words.acting);
        let at = (pointer.x as f32 * width, pointer.y as f32 * height);
        stage = stage.child(agent_cursor(app, ink, em, at, view.ring.map(|_| view.clicks), action));
    }
    stage
}

/// The picture's own box in the area that shows it: its left, top, width and height.
fn page_box(view: &View, browser: Option<&BrowserState>) -> [f32; 4] {
    let phone = browser.is_some_and(|browser| browser.format == BrowserFormat::Mobile);
    let page = browser.and_then(|browser| browser.size.as_ref()).map_or(if phone { (390.0, 844.0) } else { (1920.0, 1080.0) }, |size| (size.width, size.height));
    let ratio = page.0 / page.1;
    // the outline goes round the page, the cursor lands on it
    let width = view.area.0.min(view.area.1 * ratio);
    let height = if ratio > 0.0 { width / ratio } else { 0.0 };
    [(view.area.0 - width) / 2.0, (view.area.1 - height) / 2.0, width, height].map(|side| side as f32)
}

/// The cursor of an agent gliding to each point it goes to, `at`, with what it does next to it. `ring`: the number of the
/// click it just made.
pub fn agent_cursor(app: &Snowkite, ink: Color, em: f32, at: (f32, f32), ring: Option<u64>, action: &str) -> El {
    let ring = ring.map(|click| {
        let side = 1.87 * em * 1.6;
        el().key(format!("ring-{click}"))
            .absolute(-side / 2.0, -side / 2.0)
            .size(side, side)
            .radius(side / 2.0)
            .border(2.0, ink)
            .transition(Transition::scale(0.19))
            .transition_motion(Curve::tween(0.6, Easing::EASE_OUT), Curve::tween(0.25, Easing::EASE_OUT))
    });
    let arrow = el().absolute(-0.23 * em, -0.23 * em).child(icons::sized(icons::cursor(), 1.4 * em).color(ink));
    let said = text(action.to_owned()).font(TextStyle::new(0.8 * em, sizes::SEMIBOLD).lh(0.8 * em * sizes::LEADING)).color(Color::WHITE).nowrap();
    let shade = app.look.theme.colors.shade_2;
    let said = row().key("action").absolute(1.17 * em + 2.0, 0.93 * em).px(0.44 * em).py(0.12 * em).radius(0.32 * em).fill(ink).shadow(2.0, 8.0, shade).child(said);
    let cursor = el().key("cursor").absolute(0.0, 0.0).offset(at.0, at.1).offset_motion(Curve::tween(0.45, Easing::cubic(0.3, 0.7, 0.2, 1.0))).animated_changes();
    cursor.children(ring).child(arrow).child(said)
}

/// Words in the middle of the page's place, with what can be done about it.
pub(super) fn note(key: &str, words: El, action: Option<El>) -> El {
    let body = col().key(key.to_owned()).max_w(448.0).padding(16.0).gap(12.0).items_center().child(words).children(action);
    col().absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().child(body)
}

pub(super) fn said(app: &Snowkite, words: &str) -> El {
    text(words.to_owned()).font(sizes::BODY).color(app.look.theme.colors.text_muted).wrap().align(Align::Center).role("status")
}

/// What stands in place of the page.
fn instead(app: &Snowkite, spot: &Spot, stand: Stand) -> El {
    let (theme, words) = (&app.look.theme, &t().session.browser);
    let machine = machine_of(app, &spot.session);
    let name = || machine.map(|id| app.state.store.machine(id).map_or(id, |machine| machine.listed.name.as_str()));
    match stand {
        Stand::Away => note("note", away_note("away", machine, None, &app.state.store, theme).unwrap_or_else(el), None),
        Stand::Missing => note("note", said(app, &name().map_or(words.missing.to_owned(), |name| (t().focus.machine_no_chrome)(name))), None),
        _ => {
            // a tester's browser is only ever launched by the tester; one still running is only watched again
            let comes_back = spot.lane == 0 || browser_of(app, &spot.session, spot.lane).is_some();
            let back = spot.clone();
            let button = comes_back.then(|| Button::new("reopen", words.reopen).on_press(move |app: &mut Snowkite, _: &mut Tx| reopen(app, &back)).build(theme));
            note("note", said(app, words.closed), button)
        }
    }
}

/// Calls `act` with the spot the element is of.
macro_rules! on_spot {
    ($spot:expr, $act:path $(, $arg:ident: $kind:ty)*) => {{
        let spot = $spot.clone();
        move |app: &mut Snowkite $(, $arg: $kind)*, tx: &mut Tx| $act(app, &spot $(, $arg)*, tx)
    }};
}

/// The page, `corners` rounded, or what stands in its place. It has the keyboard once clicked: the keys go to the page.
pub(super) fn screen(app: &Snowkite, spot: &Spot, corners: [f32; 4], cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let (c, words) = (&theme.colors, &t().session.browser);
    let view = app.browser.views.get(spot);
    let browser = browser_of(app, &spot.session, spot.lane);
    let tab = browser.and_then(tab_of);
    let stand = stand(app, spot, view.is_some_and(|view| view.seen), view.map_or(Status::Waiting, |view| view.said));
    let (left, area, focus) = (spot.clone(), spot.clone(), spot.clone());
    let mut screen = el()
        .key(spot.key())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .corners(corners)
        .clip_corners(corners)
        .fill(if spot.seat == Seat::Panel { Color::TRANSPARENT } else { c.canvas })
        .role("application")
        .label(words.view)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.accent)
        .on_mount(on_spot!(spot, mount))
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| unmount(app, &left))
        .on_layout(move |app: &mut Snowkite, [_, _, width, height]| {
            if let Some(view) = app.browser.views.get_mut(&area) {
                view.area = (f64::from(width), f64::from(height));
            }
        })
        // heard whatever it shows: a stopped picture must still learn that the keyboard left
        .on_focus_change(move |app: &mut Snowkite, focused, _: &mut Tx| {
            if let Some(view) = app.browser.views.get_mut(&focus) {
                view.focused = focused;
            }
            if !focused {
                let_go(app, &focus);
            }
        });
    if stand != Stand::Page {
        return screen.child(instead(app, spot, stand));
    }
    let blank = tab.is_none_or(|tab| tab.url == "about:blank");
    screen = screen
        .on_magnify(on_spot!(spot, pinch, event: MagnifyEvent))
        .on_key(on_spot!(spot, key_down, event: &KeyEvent))
        .on_key_up(on_spot!(spot, key_up, event: &KeyEvent))
        .on_physical_input(on_spot!(spot, physical, event: &PhysicalInput));
    if let Some(view) = view {
        let zoom = view.zoom();
        let title = tab.map(|tab| tab.title.clone()).unwrap_or_default();
        let mut page = el()
            .key("page")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .offset(zoom.x as f32, zoom.y as f32)
            .scale(zoom.scale as f32)
            .origin(0.0, 0.0)
            .instant_changes()
            .role("image")
            .label(title)
            .pointer_buttons([PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle])
            .on_drag(on_spot!(spot, drag, event: &mut Drag))
            .on_pointer_move_local(on_spot!(spot, hover, event: PointerEvent))
            .on_wheel(on_spot!(spot, wheel, event: WheelEvent));
        if let Some(live) = view.live.as_ref().filter(|_| !blank) {
            page = page.pixels_fit(&live.pixels, SurfaceFit::Fit);
        }
        let cursor_shown = app.state.store.preferences().and_then(|preferences| preferences.agent_cursor).unwrap_or(true);
        if let Some(driver) = driver(app, spot).filter(|_| cursor_shown && !pointing::is_on(app, spot)) {
            page = page.child(overlay(app, view, browser, &driver));
        }
        if pointing::is_on(app, spot) {
            page = page.child(pointing::overlay(app, page_box(view, browser))).cursor(rune::Cursor::Crosshair);
        }
        screen = screen.child(page);
        if zoom.scale > 1.0 {
            let back = spot.clone();
            let unzoom = Button::new("unzoom", format!("{:.0} %", zoom.scale * 100.0)).help(words.reset_zoom).on_press(move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(view) = app.browser.views.get_mut(&back) {
                    view.zoom = None;
                }
            });
            let ground = el().pin(None, Some(8.0), Some(8.0), None).radius(sizes::RADIUS_MD).fill(c.floor.alpha(0.82)).shadow(2.0, 10.0, c.shade_2);
            screen = screen.child(ground.child(unzoom.build(theme)));
        }
        // turns the input method on, for dead keys and compositions
        if view.focused {
            screen = screen.child(el().absolute(0.0, 0.0).size(1.0, 1.0).ime_cursor());
        }
    }
    if blank {
        let (icon, key) = (icons::globe(), format!("{}-blank", spot.key()));
        let said = match browser {
            None => empty_in_halo(app, &key, icon, words.starting, None, true, cx),
            Some(_) => empty_in_halo(app, &key, icon, words.blank_title, Some(words.blank_text), false, cx),
        };
        let ground = if spot.seat == Seat::Panel { Color::TRANSPARENT } else { c.nav };
        screen = screen.child(col().key("blank").absolute(0.0, 0.0).w_full().h_full().items_center().justify_center().padding(16.0).fill(ground).child(said));
    }
    screen
}

/// What the user pasted, or composed with a dead key or an input method, while a page of this window has the keyboard.
pub(super) fn typed(app: &mut Snowkite, words: &str, tx: &mut Tx) -> bool {
    let window = tx.window_key().map(str::to_owned);
    let Some(spot) = app.browser.views.iter().find(|(_, view)| view.focused && view.window == window).map(|(spot, _)| spot.clone()) else { return false };
    if !words.is_empty() {
        send(app, &spot, [json!({ "kind": "text", "text": words })], tx);
    }
    true
}

/// What a zoom shortcut is typed with: Command on a Mac, Control elsewhere.
pub(super) fn zoom_modifiers(mac: bool) -> u8 {
    modifiers_of(false, !mac, mac, false)
}

/// A zoom shortcut the app took (`=`, `-` or `0`), handed to the page that has the keyboard: false when none has
/// it, and the shortcut stays the app's.
pub(crate) fn zoom_page(app: &mut Snowkite, key: &str, tx: &mut Tx) -> bool {
    let code = match key {
        "=" => "Equal",
        "-" => "Minus",
        _ => "Digit0",
    };
    // not the window asked: a menu pick always runs in the main one, whichever has the keyboard
    let away = &app.browser.away;
    let held = |view: &View| view.focused && !away.contains(&view.window) && view.said != Status::Ended && view.live.is_some();
    let Some((spot, view)) = app.browser.views.iter_mut().find(|(_, view)| held(view)) else { return false };
    let spot = spot.clone();
    let typed_with = zoom_modifiers(cfg!(target_os = "macos"));
    let down = view.hands.key_down(key, code, typed_with);
    let up = view.hands.key_up(key, code, typed_with);
    send(app, &spot, [Some(down), up].into_iter().flatten(), tx);
    true
}

/// The name of a session as it is read.
pub(super) fn name_of<'a>(app: &'a Snowkite, id: &str) -> &'a str {
    session_of(app, id).map_or("", |session| display_name(&session.name, session.title.as_deref()))
}
