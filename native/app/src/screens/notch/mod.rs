//! The agents at hand above the other apps: in the notch of a Mac, or a pill at the top of the screen where there is
//! none. It answers what is short; the rest opens Snowkite.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rune::live::Live;
use rune::{ColorScheme, Display, Key, KeyEvent, SharedWindowSpec, TextEdit, Tx, WindowHandle};
use snowkite_core::protocol::{ClientMessage, NotchOpens, NotchSize, PermissionDecision};
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::rules::js;
use snowkite_core::state::list::status::Status;
use snowkite_core::state::{Change, store};

use crate::desktop::turning::{Circle, Turning};
use crate::desktop::{background, notify};
use crate::screens::new_session;
use crate::theme::Theme;
use crate::{MAIN, Place, Snowkite};

mod glide;
mod lines;
#[cfg(test)]
mod tests;
mod view;

use glide::Glide;
use lines::{Line, counts, every_line, lines};

pub const KEY: &str = "notch";
/// The one behind, always closed and never pointed at. The system shows a window it resizes elsewhere for a frame: the
/// one in front is empty by then, and this one is what is seen.
const BEHIND: &str = "notch-behind";

/// A request that just appeared answers nothing for this long, and an answer the server gave no news of may be given
/// again after the second.
const GUARD: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(3);
/// Opened by itself, it closes after the first; left by the pointer, after the second.
const SHOWN: Duration = Duration::from_secs(8);
const LEFT: Duration = Duration::from_millis(450);
/// The window gets smaller once what it shows did.
const FOLDS: Duration = Duration::from_millis(560);
/// What is drawn is on the screen by then: a window emptied, or one that has its size.
const DRAWN: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 50 });
/// How long it takes to open, and to close, in seconds.
const OPENS: f32 = 0.42;
const CLOSES: f32 = 0.36;
/// The height it opens with, before what it shows is measured.
const TALL: f32 = 440.0;

/// The screens are asked for again this often while they sleep.
const ASLEEP: Duration = Duration::from_secs(5);

/// Over the menu bar, which is at 24.
const LEVEL: isize = 26;
/// On every desktop, over a full screen app, left where it is by Mission Control, out of cmd + backtick.
const EVERYWHERE: usize = 1 | 1 << 4 | 1 << 6 | 1 << 8;

/// The ear is on the left of the notch: the icons of the menu bar go up to its right. Its sides, the logo, then for
/// each state a gap, its mark, a gap and a number.
const EAR_SIDE: f32 = 11.0;
const LOGO: f32 = 16.0;
const COUNT_GAP: f32 = 9.0;
const MARK: f32 = 14.0;
const NUMBER_GAP: f32 = 4.0;
const DIGIT: f32 = 7.5;
/// Four states of two digits.
const WIDEST_EAR: f32 = 2.0 * EAR_SIDE + LOGO + 4.0 * (COUNT_GAP + MARK + NUMBER_GAP + 2.0 * DIGIT);
/// Before it is given its own. A window without a screen is never given one.
const FIRST: (f32, f32) = if cfg!(test) { (600.0, 700.0) } else { (76.0, 26.0) };
/// The rounded corners that join it to the edge of the screen.
const SHOULDER: f32 = 8.0;
/// Round it, for its shadow while it is open.
const SHADE: f32 = 32.0;

/// How large it is, as the settings say.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    /// the width of the panel
    open: f32,
    /// how tall its list gets before it scrolls, and a message
    list: f32,
    message: f32,
    /// how tall it is where there is no notch
    pill: f32,
}

impl Scale {
    fn of(size: &NotchSize) -> Self {
        match size {
            NotchSize::Small => Self { open: 380.0, list: 196.0, message: 130.0, pill: 22.0 },
            NotchSize::Large => Self { open: 540.0, list: 420.0, message: 300.0, pill: 32.0 },
            _ => Self { open: 440.0, list: 288.0, message: 200.0, pill: 26.0 },
        }
    }
}

impl Default for Scale {
    fn default() -> Self {
        Self::of(&NotchSize::Medium)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum View {
    #[default]
    Closed,
    /// what this session asks
    Ask(String),
    List,
    Talk(String),
    New,
}

/// Where it is on the screen, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    center: f64,
    top: f64,
    /// the size of the notch it is round
    notch: Option<(f32, f32)>,
}

impl Spot {
    fn of(displays: &[Display]) -> Option<Self> {
        let round = displays.iter().find_map(|display| {
            let (left, right) = (display.auxiliary_top_left_area()?, display.auxiliary_top_right_area()?);
            Self::round(left, right, display.safe_area()[0])
        });
        round.or_else(|| {
            let display = displays.iter().find(|display| display.primary).or_else(|| displays.first())?;
            let scale = if display.scale > 0.0 { display.scale } else { 1.0 };
            let ((x, y), (width, _)) = if cfg!(target_os = "macos") { (display.position, display.size) } else { display.work_area() };
            Some(Self::at_top(f64::from(x) / scale, f64::from(y) / scale, f64::from(width) / scale))
        })
    }

    /// `left` and `right`: what the notch leaves of the menu bar.
    fn round(left: [f64; 4], right: [f64; 4], height: f32) -> Option<Self> {
        let (from, to) = (left[0] + left[2], right[0]);
        (to > from && height > 0.0).then(|| Self { center: f64::midpoint(from, to), top: left[1], notch: Some(((to - from) as f32, height)) })
    }

    fn at_top(x: f64, y: f64, width: f64) -> Self {
        Self { center: x + width / 2.0, top: y + if cfg!(target_os = "macos") { 0.0 } else { 6.0 }, notch: None }
    }

    /// Closed. Without an ear it is the notch itself, or no pill at all.
    fn size(self, ear: f32, scale: Scale) -> (f32, f32) {
        self.notch.map_or((ear, scale.pill), |(width, height)| (width + ear, height))
    }

    /// The left edge of its window. Closed it ends where the notch does, open it is in the middle.
    fn left(self, width: f32) -> f64 {
        let half = match self.notch {
            Some((notch, _)) if width <= notch + WIDEST_EAR + SHOULDER => f64::from(width) - f64::from(notch) / 2.0,
            _ => f64::from(width) / 2.0,
        };
        self.center - half
    }

    fn frame(self, (width, height): (f32, f32)) -> ((f64, f64), (f32, f32)) {
        ((self.left(width), self.top), (width, height.ceil()))
    }
}

/// How wide and tall what is drawn is, and how far its left edge is from where the widest one starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shape {
    width: f32,
    height: f32,
    inward: f32,
}

/// The shape as it moves. Its own, stepped at each frame: one the engine moves stays half way when the pointer moves in
/// the frame it starts.
struct Moves {
    opened: Glide,
    height: Glide,
    drawn: [Live<f32>; 3],
}

impl Default for Moves {
    fn default() -> Self {
        Self { opened: Glide::default(), height: Glide::default(), drawn: [0.0; 3].map(Live::new) }
    }
}

#[derive(Default)]
pub struct Notch {
    window: Option<WindowHandle>,
    behind: Option<WindowHandle>,
    spot: Option<Spot>,
    view: View,
    scale: Scale,
    /// what it is drawn in: always dark, as the notch is
    theme: Theme,
    hovered: bool,
    /// it sent the user to Snowkite: the pointer has to leave it before it opens under it again
    dismissed: bool,
    /// its window moved its sides since the pointer last moved: where the pointer is in it is no longer known
    shifted: bool,
    /// what it shows was asked for, or pointed at: opened by itself, it may not have been read
    looked_at: bool,
    /// it has the keyboard of the system
    focused: bool,
    /// the other window of Snowkite the user is in
    elsewhere: Option<String>,
    folds_at: Option<Instant>,
    /// as tall as what it shows
    height: f32,
    /// the size its window was last given
    size: Option<(f32, f32)>,
    behind_size: Option<(f32, f32)>,
    shrinks_at: Option<Instant>,
    /// it draws something: not once closed, the one behind is seen through it
    drawn: bool,
    moves: Moves,
    /// where the mark of those at work is in the one behind
    under_way: Option<[f32; 2]>,
    turning: Turning,
    /// the system or the settings want no motion
    still: Cell<bool>,
    /// when it draws, or no longer does
    turns_at: Option<Instant>,
    /// the requests there were already; none before the server spoke
    known: Option<HashSet<String>>,
    /// every request and end it opened for, or that the user had before their eyes: it opens once for each
    told: HashSet<String>,
    /// the ends the user opened from here: they no longer say they are done
    read: HashSet<String>,
    /// the time, in milliseconds
    now: f64,
    /// how wide its ear is; none for a pill while the user is in Snowkite, which it would cover
    ear: f32,
    /// until when the buttons of a request answer nothing
    held: HashMap<String, Instant>,
    /// the answers that left, whose buttons show it
    answered: HashSet<String>,
    /// what is typed, by session, and under "" for a new one
    typed: HashMap<String, TextEdit>,
    folder: Option<String>,
}

impl Notch {
    pub fn displays_changed(&mut self) {
        self.spot = None;
    }

    fn is_open(&self) -> bool {
        self.view != View::Closed
    }

    fn writing(&self) -> bool {
        let of = match &self.view {
            View::Ask(id) | View::Talk(id) => id.as_str(),
            View::New => "",
            View::Closed | View::List => return false,
        };
        self.focused && self.typed.get(of).is_some_and(|edit| !js::trim(&edit.text).is_empty())
    }

    /// How wide the panel is: no narrower than the closed one it covers, which goes further on the left.
    fn open_width(&self, spot: Spot) -> f32 {
        spot.notch.map_or(self.scale.open, |(notch, _)| self.scale.open.max(notch + 2.0 * self.ear))
    }

    /// Its top line, open.
    fn head(&self, spot: Spot) -> f32 {
        spot.size(self.ear, self.scale).1.max(32.0)
    }

    /// The window around what is open.
    fn around(&self, spot: Spot) -> (f32, f32) {
        let height = if self.drawn { self.height } else { self.height.max(TALL) };
        (self.open_width(spot) + 2.0 * SHADE, self.head(spot) + height + SHADE)
    }

    /// `opened`: from 0, closed, to 1.
    fn shape(&self, spot: Spot, opened: f32, height: f32) -> Shape {
        let (closed, _) = spot.size(self.ear, self.scale);
        let open = self.open_width(spot);
        // closed, it ends where the notch does
        let half = spot.notch.map_or(closed / 2.0, |(notch, _)| closed - notch / 2.0);
        Shape { width: closed + (open - closed) * opened, height, inward: (open / 2.0 - half) * (1.0 - opened) }
    }

    /// Takes what is drawn nearer to what it has to be. True while it moves.
    fn glide(&mut self, clock: f64) -> bool {
        let Some(spot) = self.spot else { return false };
        let shown = self.is_open() && self.drawn;
        let (opened, height) = if shown { (1.0, self.head(spot) + self.height) } else { (0.0, spot.size(self.ear, self.scale).1) };
        let pace = if shown { OPENS } else { CLOSES };
        // an empty one has nowhere to come from
        if self.still.get() || !self.drawn {
            self.moves.opened.land(opened);
            self.moves.height.land(height);
        } else {
            self.moves.opened.step(opened, pace, 0.001, clock);
            self.moves.height.step(height, pace, 0.1, clock);
        }
        let shape = self.shape(spot, self.moves.opened.at, self.moves.height.at);
        for (live, value) in self.moves.drawn.iter().zip([shape.width, shape.height, shape.inward]) {
            live.set(value);
        }
        self.moves.opened.moves() || self.moves.height.moves()
    }

    fn closed(&self, spot: Spot, ear: f32) -> (f32, f32) {
        let (width, height) = spot.size(ear, self.scale);
        ((width + if spot.notch.is_some() && ear > 0.0 { SHOULDER } else { 0.0 }).max(1.0), height + if spot.notch.is_some() { 0.0 } else { 4.0 })
    }

    /// Gives its windows the size and the place of what they show. True when what is drawn changes.
    fn fit(&mut self, now: Instant) -> bool {
        let Some(spot) = self.spot else { return false };
        // as wide as it gets, whatever it says: it lets clicks through, and one that is resized shows elsewhere for a frame
        let closed = self.closed(spot, WIDEST_EAR);
        if self.behind_size != Some(closed)
            && let Some(behind) = &self.behind
        {
            let (place, size) = spot.frame(closed);
            behind.set_outer_frame(place, size);
            self.behind_size = Some(closed);
        }
        let drawn = self.drawn;
        let size = self.step(spot, now);
        if let Some(size) = size
            && let Some(window) = &self.window
        {
            let (place, size) = spot.frame(size);
            window.set_outer_frame(place, size);
        }
        drawn != self.drawn
    }

    /// The size to give the window now, if any. Its sides only move while it is empty.
    fn step(&mut self, spot: Spot, now: Instant) -> Option<(f32, f32)> {
        let around = self.around(spot);
        let due = self.turns_at.is_some_and(|at| at <= now);
        match (self.is_open(), self.drawn) {
            (true, true) => {
                self.turns_at = None;
                self.resize(around, now)
            }
            (true, false) if self.size.is_none_or(|size| size.0 < around.0 || size.1 < around.1) => {
                (self.size, self.turns_at, self.shifted) = (Some(around), Some(now + DRAWN), true);
                self.size
            }
            (true, false) => {
                if due || self.turns_at.is_none() {
                    (self.drawn, self.turns_at) = (true, None);
                }
                None
            }
            (false, true) => {
                self.shrinks_at = None;
                if due {
                    (self.drawn, self.turns_at) = (false, Some(now + DRAWN));
                } else if self.turns_at.is_none() {
                    self.turns_at = Some(now + FOLDS);
                }
                None
            }
            (false, false) => {
                let closed = self.closed(spot, self.ear);
                if self.turns_at.is_some() && !due || self.size == Some(closed) {
                    return None;
                }
                (self.size, self.turns_at) = (Some(closed), None);
                self.size
            }
        }
    }

    /// The size to give the window now, if any: larger at once, smaller once its edge moved in.
    fn resize(&mut self, wants: (f32, f32), now: Instant) -> Option<(f32, f32)> {
        let has = self.size.unwrap_or_default();
        if has == wants {
            self.shrinks_at = None;
            return None;
        }
        let most = (has.0.max(wants.0), has.1.max(wants.1));
        if most == has {
            if now < *self.shrinks_at.get_or_insert(now + FOLDS) {
                return None;
            }
            self.shrinks_at = None;
            self.size = Some(wants);
        } else {
            self.shrinks_at = None;
            self.size = Some(most);
        }
        self.size
    }
}

impl Place for Notch {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if let Change::Store(store::Change::Sessions | store::Change::Session(_)) = change {
            news(app, tx);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key().is_none_or(|key| key == MAIN) && !background::headless() {
            follow_setting(app, tx);
        }
        false
    }
}

fn line<'a>(app: &'a Snowkite, id: &str) -> Option<Line<'a>> {
    every_line(app).into_iter().find(|line| line.id == id)
}

/// Opens and closes its window as the setting says.
fn follow_setting(app: &mut Snowkite, tx: &mut Tx) {
    let wanted = app.state.store.onboarded() && app.state.store.preferences().is_some_and(|preferences| AppPreferences::of(preferences).notch);
    if wanted && app.notch.window.is_none() {
        app.notch.behind = Some(tx.open_shared_window(behind()));
        let window = tx.open_shared_window(spec());
        app.notch.spot = Spot::of(&rune::displays());
        app.notch.window = Some(window);
        app.notch.fit(Instant::now());
    } else if !wanted && let Some(window) = app.notch.window.take() {
        window.close();
        if let Some(behind) = app.notch.behind.take() {
            behind.close();
        }
        app.notch = Notch { known: app.notch.known.take(), told: std::mem::take(&mut app.notch.told), elsewhere: app.notch.elsewhere.take(), ..Notch::default() };
    }
}

fn behind() -> SharedWindowSpec<Snowkite> {
    let mut spec = dressed(SharedWindowSpec::new(BEHIND, "Snowkite", FIRST, view::behind));
    spec.options.click_through = true;
    spec.macos_window = std::mem::take(&mut spec.macos_window).level(LEVEL - 1);
    spec
}

fn spec() -> SharedWindowSpec<Snowkite> {
    let mut spec = dressed(SharedWindowSpec::new(KEY, "Snowkite", FIRST, view::view));
    spec.poll = Some(poll);
    // never in front, it would move by jerks as the other windows do behind an app
    spec.unfocused_period = Some(None);
    spec.on_key = Some(key);
    spec.on_focus = Some(|app, focused, tx| {
        app.notch.focused = focused;
        if !focused && app.notch.is_open() && !app.notch.hovered {
            fold(app, LEFT, tx);
        }
    });
    spec.on_open_failed = Some(|app, why, _| {
        eprintln!("Snowkite could not open its notch: {why}");
        app.notch.view = View::Closed;
    });
    spec
}

fn dressed(mut spec: SharedWindowSpec<Snowkite>) -> SharedWindowSpec<Snowkite> {
    spec.min_size = Some((0.0, 0.0));
    spec.color_scheme = ColorScheme::Dark;
    spec.options.transparent = true;
    spec.options.borderless = true;
    spec.options.resizable = false;
    spec.options.always_on_top = true;
    spec.options.min_size = Some((0.0, 0.0));
    spec.macos_window = std::mem::take(&mut spec.macos_window).nonactivating_panel(true).shadow(false).level(LEVEL).collection_behavior(EVERYWHERE);
    spec.windows_window.tool_window = true;
    spec.windows_window.skip_taskbar = true;
    spec.windows_window.undecorated_shadow = Some(false);
    spec.linux_window.skip_taskbar = true;
    spec
}

fn poll(app: &mut Snowkite, clock: f64, tx: &mut Tx) -> bool {
    let now = Instant::now();
    let mut changed = false;
    if app.notch.spot.is_none() {
        app.notch.spot = Spot::of(&rune::displays());
        (app.notch.size, app.notch.behind_size, app.notch.drawn, app.notch.turns_at) = (None, None, false, None);
        changed = true;
        // none while the screens sleep
        if app.notch.spot.is_none() {
            tx.wake_after(ASLEEP);
        }
    }
    if app.notch.folds_at.is_some_and(|at| at <= now) {
        app.notch.folds_at = None;
        if !app.notch.hovered && !app.notch.writing() {
            close(app, tx);
            changed = true;
        }
    }
    let scale = app.state.store.preferences().map_or_else(Scale::default, |preferences| Scale::of(&AppPreferences::of(preferences).notch_size));
    changed |= scale != app.notch.scale;
    app.notch.scale = scale;
    // the numbers may change while it is open, or on its way back: its sides stay
    let ear = if app.notch.drawn { app.notch.ear } else { ear(app) };
    changed |= ear != app.notch.ear;
    app.notch.ear = ear;
    app.notch.now = tx.unix_ms() as f64;
    let lingers = every_line(app).iter().filter_map(|line| line.lingers(app)).fold(f64::INFINITY, f64::min);
    if lingers.is_finite() {
        tx.wake_after(Duration::from_secs_f64(lingers / 1000.0 + 0.1));
    }
    let held = app.notch.held.len();
    app.notch.held.retain(|_, until| *until > now);
    let Notch { held: holds, answered, .. } = &mut app.notch;
    answered.retain(|request| holds.contains_key(request));
    changed |= held != app.notch.held.len();
    // what it showed is gone
    if let View::Ask(id) | View::Talk(id) = &app.notch.view {
        let line = line(app, id);
        let gone = line.is_none_or(|line| matches!(app.notch.view, View::Ask(_)) && line.need.is_none());
        if gone {
            next(app, tx);
            changed = true;
        }
    }
    changed |= app.notch.fit(now);
    let works = app.connected && !app.notch.still.get() && counts(&lines(app)).iter().any(|(status, ..)| *status == Status::Working);
    let circle = app.notch.under_way.filter(|_| works).map(|at| Circle { at, size: MARK, color: app.notch.theme.colors.working });
    if !app.notch.turning.show(circle, LEVEL - 1) {
        tx.wake_after(DRAWN);
    }
    if app.notch.glide(clock) {
        tx.wake_after(Duration::ZERO);
    }
    let due = app.notch.held.values().copied().chain(app.notch.folds_at).chain(app.notch.shrinks_at).chain(app.notch.turns_at).min();
    if let Some(due) = due {
        tx.wake_after(due.saturating_duration_since(now) + Duration::from_millis(1));
    }
    changed
}

/// As wide as the logo and the numbers beside it.
fn ear(app: &Snowkite) -> f32 {
    if app.notch.elsewhere.is_some() && app.notch.spot.is_some_and(|spot| spot.notch.is_none()) {
        return 0.0;
    }
    let all = if app.connected { counts(&lines(app)) } else { vec![] };
    let numbers = all.iter().map(|(_, count, _)| COUNT_GAP + MARK + NUMBER_GAP + number_width(*count));
    2.0 * EAR_SIDE + LOGO + numbers.sum::<f32>()
}

/// Two digits at most: it stops at 99.
fn number_width(count: usize) -> f32 {
    if count > 9 { 2.0 * DIGIT } else { DIGIT }
}

fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let closes = event.key == Key::Escape && app.notch.is_open();
    if closes {
        close(app, tx);
    }
    closes
}

const ENDS: [Status; 2] = [Status::Finished, Status::Error];

fn end(status: Status, line: &Line) -> String {
    format!("{status:?} {} {}", line.id, line.session.turns)
}

/// Something came: it shows by itself, unless the user is in Snowkite, uses the notch, or does not want it to.
fn news(app: &mut Snowkite, tx: &mut Tx) {
    app.notch.now = tx.unix_ms() as f64;
    let mut there = HashSet::new();
    let mut resumed = vec![];
    let mut new = vec![];
    for line in lines(app) {
        let ended = line.status.filter(|status| matches!(status, Status::Finished | Status::Error)).map(|status| end(status, &line));
        if line.status == Some(Status::Working) {
            resumed.extend(ENDS.map(|status| end(status, &line)));
        }
        let request = line.session.permissions.first().map(|prompt| prompt.request_id.clone());
        for key in request.iter().chain(&ended) {
            if app.notch.known.as_ref().is_some_and(|known| !known.contains(key)) && !app.notch.told.contains(key) {
                new.push((line.id.to_owned(), request.clone()));
            }
            there.insert(key.clone());
        }
    }
    app.notch.told.retain(|key| !resumed.contains(key));
    app.notch.told.extend(there.iter().cloned());
    // before the server spoke, there was nothing to compare to
    if app.notch.known.replace(there).is_none() {
        return;
    }
    let opens = app.state.store.preferences().map(|preferences| AppPreferences::of(preferences).notch_opens);
    let found = new.into_iter().find(|(_, request)| match opens {
        Some(NotchOpens::All) => true,
        Some(NotchOpens::Asks) => request.is_some(),
        _ => false,
    });
    let Some((line, request)) = found else { return };
    if app.notch.window.is_none() || app.notch.is_open() || app.notch.elsewhere.is_some() {
        return;
    }
    app.notch.view = if let Some(request) = request {
        hold(app, &request, GUARD);
        // a card that only sends to Snowkite says no more than its line
        if self::line(app, &line).is_some_and(|line| line.opens_snowkite()) { View::List } else { View::Ask(line) }
    } else {
        View::Talk(line)
    };
    app.notch.looked_at = false;
    tx.animated();
    fold(app, SHOWN, tx);
    if let Some(wake) = &app.waker {
        wake();
    }
}

/// One of the other windows takes the keyboard, or leaves it.
pub fn window_focus(app: &mut Snowkite, focused: bool, tx: &mut Tx) {
    let window = tx.window_key().unwrap_or(MAIN);
    if focused {
        app.notch.elsewhere = Some(window.to_owned());
    } else if app.notch.elsewhere.as_deref() == Some(window) {
        app.notch.elsewhere = None;
        let asked = app.state.sessions().iter().flat_map(|session| &session.permissions).map(|prompt| prompt.request_id.clone());
        let ended = every_line(app).into_iter().filter(|line| line.status != Some(Status::Working)).flat_map(|line| ENDS.map(|status| end(status, &line)));
        let left: Vec<String> = asked.chain(ended).collect();
        app.notch.told.extend(left);
    } else {
        return;
    }
    // a pill leaves, or comes back
    if let Some(wake) = &app.waker {
        wake();
    }
}

fn fold(app: &mut Snowkite, after: Duration, tx: &mut Tx) {
    app.notch.folds_at = Some(Instant::now() + after);
    tx.wake_after(after);
}

fn hold(app: &mut Snowkite, request: &str, during: Duration) {
    app.notch.held.insert(request.to_owned(), Instant::now() + during);
}

fn answered(app: &mut Snowkite, request: &str) {
    hold(app, request, RETRY);
    app.notch.answered.insert(request.to_owned());
}

fn is_held(app: &Snowkite, request: &str) -> bool {
    app.notch.held.contains_key(request)
}

fn show(app: &mut Snowkite, view: View, tx: &mut Tx) {
    let field = match &view {
        View::Talk(_) => Some(view::REPLY),
        View::New => Some(view::TASK),
        _ => None,
    };
    if let View::Ask(id) | View::Talk(id) = &view
        && let Some(request) = line(app, id).and_then(|line| line.session.permissions.first()).map(|prompt| prompt.request_id.clone())
    {
        hold(app, &request, GUARD);
    }
    tx.animated();
    app.notch.folds_at = None;
    if app.notch.view != view {
        leave(app, tx);
    }
    app.notch.view = view;
    app.notch.looked_at = true;
    if let Some(field) = field {
        tx.focus_when_shown(field, false);
    }
}

/// The user opened this line, or what it is of.
fn read(app: &mut Snowkite, of: &str) {
    let ends: Vec<String> = every_line(app).iter().filter(|line| line.id == of || line.sessions().iter().any(|session| session.id == of)).map(Line::end).collect();
    app.notch.read.extend(ends);
}

/// What was read is seen once it is no longer in sight: it would leave the list under the eyes of the user.
fn leave(app: &mut Snowkite, tx: &mut Tx) {
    let View::Talk(id) = std::mem::take(&mut app.notch.view) else { return };
    if !app.notch.looked_at {
        return;
    }
    read(app, &id);
    let seen: Vec<String> = line(app, &id).iter().flat_map(Line::sessions).map(|session| session.id.clone()).collect();
    for id in seen {
        let effects = app.state.mark_seen(&id, true);
        app.apply(effects, tx);
    }
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.notch.folds_at = None;
    leave(app, tx);
    tx.animated();
    tx.blur();
}

/// The others while some wait, or nothing more.
fn next(app: &mut Snowkite, tx: &mut Tx) {
    if app.notch.hovered && lines(app).iter().any(Line::asks) {
        show(app, View::List, tx);
    } else {
        close(app, tx);
    }
}

/// It may grow under a pointer that stays still, or that is long gone: only one that moves points at it.
fn moved(app: &mut Snowkite, tx: &mut Tx) {
    app.notch.shifted = false;
    if !app.notch.hovered && !app.notch.dismissed {
        pointed(app, true, tx);
    }
}

fn left(app: &mut Snowkite, over: bool, tx: &mut Tx) {
    if !over {
        app.notch.dismissed = false;
        pointed(app, false, tx);
    }
}

/// The pointer is on it, or left it.
fn pointed(app: &mut Snowkite, over: bool, tx: &mut Tx) {
    app.notch.hovered = over;
    if !over {
        if app.notch.is_open() {
            fold(app, if app.notch.shifted { SHOWN } else { LEFT }, tx);
        }
        return;
    }
    app.notch.folds_at = None;
    app.notch.looked_at = true;
    if !app.notch.is_open() {
        show(app, View::List, tx);
    }
}

/// Snowkite comes forward on this session.
fn open(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    app.notch.dismissed = app.notch.hovered;
    app.notch.hovered = false;
    read(app, session);
    close(app, tx);
    notify::bring(app, Some(session), None, tx);
}

fn decide(app: &mut Snowkite, session: &str, request: &str, decision: PermissionDecision, tx: &mut Tx) {
    let now = tx.unix_ms() as f64;
    if !is_held(app, request) && app.act(tx, |desk| desk.answer_permission(session, request, decision, now)) {
        answered(app, request);
    }
}

fn choose(app: &mut Snowkite, session: &str, request: &str, question: &str, said: &str, tx: &mut Tx) -> bool {
    let now = tx.unix_ms() as f64;
    let answers = [(question.to_owned(), said.to_owned())].into();
    let sent = !is_held(app, request) && app.act(tx, |desk| desk.answer_questions(session, request, answers, now));
    if sent {
        answered(app, request);
    }
    sent
}

fn typed(app: &Snowkite, of: &str) -> String {
    app.notch.typed.get(of).map(|edit| js::trim(&edit.text).to_owned()).unwrap_or_default()
}

/// Sends what is typed. What cannot leave stays in its field.
fn send(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    let text = typed(app, session);
    if text.is_empty() {
        return;
    }
    let message = ClientMessage::Send { session_id: session.to_owned(), text, images: None, files: None, when: None };
    if app.act(tx, |desk| desk.send(&message)) {
        app.notch.typed.remove(session);
    }
}

fn start(app: &mut Snowkite, folder: &str, tx: &mut Tx) {
    let text = typed(app, "");
    if !text.is_empty() && !folder.is_empty() && new_session::start_in(app, folder, &text, tx) {
        app.notch.typed.remove("");
        show(app, View::List, tx);
    }
}
