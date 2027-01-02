//! The devices of the sessions: booted, shown, touched, filmed and shut down.
//!
//! All runs on the server's one thread: what is read and written between two awaits cannot change meanwhile, and after
//! each await the device is looked for again (`is_current`), since a stop or another start may have taken its place.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use futures_util::future::{LocalBoxFuture, Shared, join_all};
use futures_util::{FutureExt, SinkExt, Stream, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use shared::lists::simulator::is_udid;
use shared::types::{
    Num, ScreenElement, ScreenSize, SimulatorAct, SimulatorAction, SimulatorDevice, SimulatorFailure, SimulatorFailureReason, SimulatorFamily, SimulatorFilm, SimulatorFold,
    SimulatorInput, SimulatorOrientation, SimulatorPhase, SimulatorPointer, SimulatorState, SimulatorStep, SimulatorSupport, SimulatorVideo, TouchType,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::sleep;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::devices::{
    Listed, MAX_SIMULATORS, copy_name, display_shown, fold_at, parse_devices, place_of_simulator, session_of_simulator, simulator_id, simulators_of, upright_delta, upright_point,
};
use super::elements::{screen_elements, told_change, told_elements, told_target};
use super::film::{Film, turn_file};
use super::host::{Address, Host, Lateness, LightHost, started};
use super::keys::{KeyEvent, layout_of, named_events, shortcut_events, text_events, us};
use super::{Ask, Run, RunOptions, Tell};
use crate::base::stored_file::write_whole;

const XCRUN: &str = "/usr/bin/xcrun";
const BOOT: Duration = Duration::from_secs(180);
const PICTURE_MS: i64 = 20_000;
/// how often the devices shown are checked to be still on (closed from Xcode, say)
const WATCH: Duration = Duration::from_secs(10);
const KEYBOARD_MS: i64 = 3000;
const ACT: Duration = Duration::from_secs(4);
const KEY_GAP: Duration = Duration::from_millis(12);
const SWIPE_STEP: Duration = Duration::from_millis(16);
const FOLD_MS: u32 = 5000;
/// from half open to flat, whose screen is given last
const FOLDED: Duration = Duration::from_millis(1500);
/// how long serve-sim takes to see that a foldable turned
const TURN: Duration = Duration::from_millis(3500);
/// a touch that starts this low goes to the home indicator (serve-sim's own band)
const HOME_BAND: f64 = 0.93;
const BOTTOM_EDGE: u8 = 3;
const LEFT_EDGE: u8 = 1;
/// the longest side of the picture given to the agent
const AGENT_PICTURE: f64 = 1000.0;
/// how long the screen may take to be still after a touch, and iOS to tell what is on it once an app opens
const SETTLE_MS: u64 = 5000;
const ELEMENTS_MS: i64 = 10_000;
const ELEMENTS_AGAIN: Duration = Duration::from_millis(700);
/// the longest answer about the screen worth reading
const MAX_TOLD: usize = 5_000_000;
/// the longest film, stopped there on its own
const MAX_FILM_MS: i64 = 10 * 60_000;
/// a film is given to the next message, whose files weigh 200 MB at most
const MAX_FILM_BYTES: u64 = 180 * 1024 * 1024;
const WATCH_FILM: Duration = Duration::from_secs(2);
/// Closes the video of a page that falls behind, which then asks for the light one.
const TOO_LATE_CODE: u16 = 4001;

const TOUCH: u8 = 0x03;
const BUTTON: u8 = 0x04;
const PINCH: u8 = 0x05;
const KEY: u8 = 0x06;
const ORIENTATION: u8 = 0x07;
const SCROLL: u8 = 0x0b;
const FOLD: u8 = 0x0e;
/// what serve-sim says when the screen shown changes: its size, and the angle of a foldable's hinge
const CONFIG: u8 = 0x82;

const NOT_LIVE: &str = "no simulator is live in this session";
const HOST_WORD: &str = "serve-sim";

/// Why an element the agent names cannot be touched: gone, out of the screen, or iOS tells none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ElementWhy {
    Gone,
    Offscreen,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    Element(ElementWhy),
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Element(ElementWhy::Gone) => formatter.write_str("gone"),
            Self::Element(ElementWhy::Offscreen) => formatter.write_str("offscreen"),
            Self::Element(ElementWhy::None) => formatter.write_str("none"),
            Self::Failed(why) => formatter.write_str(why),
        }
    }
}

impl From<String> for Error {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl From<&str> for Error {
    fn from(why: &str) -> Self {
        Self::Failed(why.to_owned())
    }
}

/// How sharp a page wants its picture: `Auto` is sharp until the page falls behind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quality {
    Auto,
    Sharp,
    Light,
}

/// The screen as shown, small enough for the agent.
pub struct Picture {
    /// in base64
    pub data: String,
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Runs a program that outlives Snowkite.
pub type RunDetached = Box<dyn Fn(&str, &[String])>;
/// Films a device's screen into a file.
pub type FilmMaker = Box<dyn Fn(&str, &Path, Option<&str>) -> Film>;
/// What happened, and what a program or the system said of it.
pub type Log = Box<dyn Fn(&str, Option<&str>)>;

pub struct Deps {
    /// `std::env::consts::OS` and `ARCH`
    pub os: &'static str,
    pub arch: &'static str,
    /// where the devices Snowkite booted are written down, to shut them down after a crash
    pub file: PathBuf,
    pub host: Rc<dyn Host>,
    /// the one of the light picture
    pub light_host: Rc<dyn Host>,
    pub run: Run,
    pub run_detached: RunDetached,
    pub film: FilmMaker,
    /// another engine has a device under this name: its place is taken, and one may be put beside it
    pub held: Ask<bool>,
    /// None: the device left the session
    pub on_state: Tell<Option<SimulatorState>>,
    pub on_support: Box<dyn Fn(&SimulatorSupport)>,
    pub log: Log,
    pub now: Box<dyn Fn() -> i64>,
}

struct Filming {
    stop: Box<dyn Fn()>,
    folder: PathBuf,
    /// how long the device was turned so far, counted up to `turned_at`
    sideways: Cell<i64>,
    turned_at: Cell<i64>,
    asked: Cell<bool>,
    watch: RefCell<Option<AbortHandle>>,
    /// once it is kept or thrown away; Err when it was to be kept and is not whole
    over: OnceCell<Shared<LocalBoxFuture<'static, Result<(), String>>>>,
}

/// A device a session has.
struct Live {
    state: RefCell<SimulatorState>,
    /// what goes to the device, and which connection it is
    input: RefCell<Option<(u64, mpsc::UnboundedSender<Vec<u8>>)>>,
    /// true once the device left: what watches it stops
    gone: watch::Sender<bool>,
    /// one thing at a time in a device, in order
    queue: tokio::sync::Mutex<()>,
    /// text typed and not sent yet, so that a burst of it goes at once
    typed: RefCell<String>,
    booted_at: RefCell<Option<String>>,
    /// the name of its keyboard, and when it was read
    keyboard: RefCell<Option<(String, i64)>>,
    acting: RefCell<Option<AbortHandle>>,
    film: RefCell<Option<Rc<Filming>>>,
    /// the folder of the last film
    video: RefCell<Option<PathBuf>>,
    /// the screen in the points of the elements last given to the agent
    points: Cell<Option<(f64, f64)>>,
    /// its screens as simctl lists them, to tell it which one of a foldable's is shown
    screens: RefCell<String>,
    /// a foldable just turned by us: what serve-sim says of its orientation meanwhile may be from before
    turning: RefCell<Option<AbortHandle>>,
    /// the last it said of its screen
    told: RefCell<Option<String>>,
}

impl Live {
    fn udid(&self) -> String {
        self.state.borrow().udid.clone()
    }

    fn phase(&self) -> SimulatorPhase {
        self.state.borrow().phase.clone()
    }
}

#[derive(Default)]
struct Saved {
    owned: Vec<(String, i64)>,
    last: Option<String>,
}

fn read_saved(file: &Path) -> Saved {
    let Some(saved) = fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) else { return Saved::default() };
    let owned = saved["owned"]
        .as_array()
        .into_iter()
        .flatten()
        // only a device's identifier ever becomes an argument of a command
        .filter_map(|each| Some((each["udid"].as_str().filter(|udid| is_udid(udid))?.to_owned(), each["at"].as_f64()? as i64)))
        .collect();
    Saved { owned, last: saved["last"].as_str().filter(|last| !last.is_empty()).map(str::to_owned) }
}

/// Since the computer started, in ms, the time it slept counted.
#[cfg(unix)]
fn uptime_ms() -> i64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime writes into the struct it is given
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    #[allow(clippy::useless_conversion)] // 32 bits on some systems
    let ms = i64::from(time.tv_sec) * 1000 + i64::from(time.tv_nsec) / 1_000_000;
    ms
}

/// No simulator runs on Windows.
#[cfg(not(unix))]
fn uptime_ms() -> i64 {
    0
}

/// How what a screen shows is turned, among the two ways it is drawn here.
fn turned_as(told: &Value) -> SimulatorOrientation {
    if told == "landscape_left" || told == "landscape_right" { SimulatorOrientation::LandscapeLeft } else { SimulatorOrientation::Portrait }
}

/// How a device is held for its screen to show this: the inner screen of an iPhone Duo is a quarter turn away from it.
fn held_for(orientation: &SimulatorOrientation, fold: Option<&SimulatorFold>) -> &'static str {
    let portrait = *orientation == SimulatorOrientation::Portrait;
    match fold {
        None | Some(SimulatorFold::Closed) if portrait => "portrait",
        None | Some(SimulatorFold::Closed) => "landscape_left",
        _ if portrait => "landscape_right",
        _ => "portrait",
    }
}

/// The size of the screen shown, upright, in what serve-sim says of it.
fn size_in(config: &Value) -> Option<(f64, f64)> {
    let (width, height) = (config["width"].as_f64()?, config["height"].as_f64()?);
    (width > 0.0 && height > 0.0).then(|| (width.min(height), width.max(height)))
}

/// A request to serve-sim on this computer: its answer, and what keeps the connection, which closes once dropped.
struct Connected(AbortHandle);

impl Drop for Connected {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Never says the address: it is the secret that lets serve-sim answer.
async fn request(url: &str, body: Option<String>) -> Result<(hyper::Response<Incoming>, Connected), String> {
    const FAILED: &str = "serve-sim does not answer";
    let url = url::Url::parse(url).map_err(|_| FAILED)?;
    let port = url.port().filter(|_| url.host_str() == Some("127.0.0.1")).ok_or(FAILED)?;
    let stream = TcpStream::connect(("127.0.0.1", port)).await.map_err(|_| FAILED)?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(|_| FAILED)?;
    let connected = Connected(spawn_local(connection).abort_handle());
    let target = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_owned(),
    };
    let method = if body.is_some() { hyper::Method::POST } else { hyper::Method::GET };
    let request = hyper::Request::builder()
        .method(method)
        .uri(target)
        .header(hyper::header::HOST, format!("127.0.0.1:{port}"))
        .header(hyper::header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .map_err(|_| FAILED)?;
    let answer = sender.send_request(request).await.map_err(|_| FAILED)?;
    Ok((answer, connected))
}

/// The status and the whole text of an answer, read within `limit`.
async fn fetch(url: &str, body: Option<String>, limit: Duration) -> Result<(u16, String), String> {
    let asked = async {
        let (answer, _connected) = request(url, body).await?;
        let status = answer.status().as_u16();
        let body = Limited::new(answer.into_body(), MAX_TOLD).collect().await.map_err(|_| "serve-sim does not answer")?;
        Ok((status, String::from_utf8_lossy(&body.to_bytes()).into_owned()))
    };
    tokio::time::timeout(limit, asked).await.map_err(|_| "serve-sim does not answer".to_owned())?
}

/// The frames of an answer's body as they come.
fn pieces(body: Incoming, connected: Connected) -> impl Stream<Item = Bytes> {
    futures_util::stream::unfold((body, connected), async |(mut body, connected)| {
        loop {
            match body.frame().await? {
                Ok(frame) => {
                    if let Ok(data) = frame.into_data() {
                        return Some((data, (body, connected)));
                    }
                }
                Err(_) => return None,
            }
        }
    })
}

/// An answer of serve-sim about the screen.
struct Told {
    ok: bool,
    text: String,
    json: Value,
}

/// Why serve-sim did not do it, for the agent; its own words when it is none of the usual reasons.
fn refusal(told: &Told) -> Error {
    let why = match told.json["error"].as_str().unwrap_or_default() {
        "offscreen" => ElementWhy::Offscreen,
        "stale_ref" | "unknown_ref" | "no_snapshot" | "invalid_ref" => ElementWhy::Gone,
        "ax_unavailable" => ElementWhy::None,
        _ => {
            let words: String = told.json["message"].as_str().unwrap_or_default().chars().take(300).collect();
            return Error::Failed(if words.is_empty() { "serve-sim does not answer".to_owned() } else { words });
        }
    };
    Error::Element(why)
}

type Off = Shared<LocalBoxFuture<'static, ()>>;

pub struct Simulators {
    deps: Deps,
    me: Weak<Simulators>,
    live: RefCell<BTreeMap<String, Rc<Live>>>,
    /// what each session was last asked, a start or a stop: an older start still under way gives up
    turns: RefCell<HashMap<String, u64>>,
    stops: RefCell<HashMap<String, u64>>,
    /// the devices going down, which `simctl` still lists as on
    going_off: RefCell<HashMap<String, (u64, Off)>>,
    /// the places beside a session's own that a device is on its way to
    joining: RefCell<HashSet<String>>,
    saved: RefCell<Saved>,
    supported: RefCell<SimulatorSupport>,
    host: RefCell<Option<(u64, Address)>>,
    light: Rc<LightHost>,
    /// numbers the hosts, the connections, the shutdowns and the films
    numbers: Cell<u64>,
    /// where the films are, emptied at each start
    films: PathBuf,
    watching: RefCell<Option<AbortHandle>>,
}

impl Simulators {
    pub fn new(deps: Deps) -> Rc<Self> {
        let supported = match (deps.os, deps.arch) {
            ("macos", "aarch64") => SimulatorSupport::NoXcode,
            ("macos", _) => SimulatorSupport::Intel,
            _ => SimulatorSupport::NotMac,
        };
        let mut films = deps.file.with_extension("").into_os_string();
        films.push("-films");
        let saved = read_saved(&deps.file);
        let light = LightHost::new(deps.light_host.clone());
        Rc::new_cyclic(|me| Self {
            saved: RefCell::new(saved),
            supported: RefCell::new(supported),
            films: films.into(),
            light,
            deps,
            me: me.clone(),
            live: RefCell::default(),
            turns: RefCell::default(),
            stops: RefCell::default(),
            going_off: RefCell::default(),
            joining: RefCell::default(),
            host: RefCell::default(),
            numbers: Cell::default(),
            watching: RefCell::default(),
        })
    }

    pub fn support(&self) -> SimulatorSupport {
        self.supported.borrow().clone()
    }

    pub fn has(&self, id: &str) -> bool {
        self.live.borrow().contains_key(id)
    }

    pub fn states(&self) -> Vec<(String, SimulatorState)> {
        self.live.borrow().iter().map(|(id, live)| (id.clone(), live.state.borrow().clone())).collect()
    }

    pub fn state(&self, id: &str) -> Option<SimulatorState> {
        self.live.borrow().get(id).map(|live| live.state.borrow().clone())
    }

    fn now(&self) -> i64 {
        (self.deps.now)()
    }

    fn rc(&self) -> Rc<Self> {
        self.me.upgrade().expect("called on the Rc it was made in")
    }

    fn number(&self) -> u64 {
        self.numbers.replace(self.numbers.get() + 1)
    }

    fn get(&self, id: &str) -> Option<Rc<Live>> {
        self.live.borrow().get(id).cloned()
    }

    fn entries(&self) -> Vec<(String, Rc<Live>)> {
        self.live.borrow().iter().map(|(id, live)| (id.clone(), live.clone())).collect()
    }

    /// Whether the session still has this very device.
    fn is_current(&self, id: &str, live: &Rc<Live>) -> bool {
        self.live.borrow().get(id).is_some_and(|own| Rc::ptr_eq(own, live))
    }

    async fn run(&self, program: &str, args: &[&str], options: RunOptions) -> super::Ran {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        (self.deps.run)(program, &args, options).await
    }

    async fn simctl(&self, args: &[&str]) -> super::Ran {
        let all: Vec<&str> = std::iter::once("simctl").chain(args.iter().copied()).collect();
        self.run(XCRUN, &all, RunOptions::default()).await
    }

    /// Looks for Xcode, then shuts down what a Snowkite that crashed left on since the computer started.
    pub async fn init(&self) {
        if self.check().await != SimulatorSupport::Ready {
            return;
        }
        let started = self.now() - uptime_ms();
        let recent: Vec<(String, i64)> = self.saved.borrow().owned.iter().filter(|(_, at)| *at > started).cloned().collect();
        let all = if recent.is_empty() { Vec::new() } else { self.list().await.unwrap_or_default() };
        // one booted again since we did is the user's
        let booted_after = |udid: &str, at: i64| {
            let booted = all.iter().find(|each| each.udid == udid).and_then(|each| each.booted_at.parse::<jiff::Timestamp>().ok());
            booted.is_some_and(|booted| booted.as_millisecond() > at)
        };
        let left: Vec<String> = recent.into_iter().filter(|(udid, at)| !booted_after(udid, *at)).map(|(udid, _)| udid).collect();
        self.save(|saved| saved.owned.clear());
        self.clear_films().await;
        join_all(left.iter().map(|udid| self.turn_off(udid))).await;
    }

    /// Whether simulators run here. `xcode-select -p` goes first: without any developer tools, `xcrun` opens a window of
    /// macOS asking to install them.
    pub async fn check(&self) -> SimulatorSupport {
        if matches!(self.support(), SimulatorSupport::NotMac | SimulatorSupport::Intel) {
            return self.support();
        }
        let tools = self.run("/usr/bin/xcode-select", &["-p"], RunOptions::default()).await;
        let found = tools.code == 0 && self.run(XCRUN, &["--find", "simctl"], RunOptions::default()).await.code == 0;
        let support = if found { SimulatorSupport::Ready } else { SimulatorSupport::NoXcode };
        if support != self.support() {
            *self.supported.borrow_mut() = support.clone();
            (self.deps.on_support)(&support);
        }
        support
    }

    pub async fn devices(&self) -> Result<Vec<SimulatorDevice>, Error> {
        let all = self.list().await?;
        let holders: HashMap<String, String> = self.entries().into_iter().map(|(id, live)| (live.udid(), session_of_simulator(&id).to_owned())).collect();
        let going_off = self.going_off.borrow();
        let last = self.saved.borrow().last.clone();
        Ok(all
            .into_iter()
            .map(|device| SimulatorDevice {
                booted: device.booted && !going_off.contains_key(&device.udid),
                session_id: holders.get(&device.udid).cloned(),
                last: last.as_ref() == Some(&device.udid),
                udid: device.udid,
                name: device.name,
                version: device.version,
                platform: None,
                family: device.family,
                broken: None,
            })
            .collect())
    }

    /// The user's buttons, but the list of devices and the elements, answered apart.
    pub async fn act(&self, id: &str, action: SimulatorAction) -> Result<(), Error> {
        use SimulatorAction as A;
        let button = match action {
            A::Start { udid, beside: true } => return self.start_beside(id, &udid, false).await.map(|_| ()),
            A::Start { udid, .. } => return self.start(id, &udid).await,
            A::Copy { udid, beside: true } => return self.start_beside(id, &udid, true).await.map(|_| ()),
            A::Copy { udid, .. } => return self.start_copy(id, &udid).await,
            A::Stop => {
                self.stop(id).await;
                return Ok(());
            }
            A::Home => return self.home(id),
            A::Rotate { to } => return self.rotate(id, to),
            A::Fold { to } => return self.fold(id, to),
            A::Check => {
                self.check().await;
                return Ok(());
            }
            A::Back | A::Devices | A::Elements | A::Point { .. } => return Ok(()),
            A::Film => return self.start_film(id).await,
            A::Cut => return self.cut_film(id).await,
            A::DropVideo => {
                self.drop_video(id);
                return Ok(());
            }
            A::Lock => json!({ "button": "lock" }),
            A::AppSwitcher => json!({ "button": "app_switcher" }),
            // their codes on a keyboard (HID, the consumer page)
            A::VolumeUp => json!({ "page": 0x0c, "usage": 0xe9 }),
            A::VolumeDown => json!({ "page": 0x0c, "usage": 0xea }),
        };
        let live = self.shown(id)?;
        self.send_to(&live, BUTTON, &button);
        Ok(())
    }

    fn next_turn(&self, id: &str) -> u64 {
        let mut turns = self.turns.borrow_mut();
        let turn = turns.entry(id.to_owned()).or_default();
        *turn += 1;
        *turn
    }

    fn turn(&self, id: &str) -> u64 {
        self.turns.borrow().get(id).copied().unwrap_or_default()
    }

    /// Shows a device in a session, booted if it is off; the one it had goes first. Resolves once it is live or has
    /// failed, the session's state saying which, or once a later start or stop of the session took its place. Refused when
    /// another session holds the device: from the check to the reservation nothing waits, so two sessions never get the
    /// same one.
    pub async fn start(&self, id: &str, udid: &str) -> Result<(), Error> {
        if self.support() != SimulatorSupport::Ready {
            return Err(format!("no simulator here: {}", self.support().as_str()).into());
        }
        let session = session_of_simulator(id);
        let place = place_of_simulator(id).filter(|place| *place < MAX_SIMULATORS).ok_or("unknown device")?;
        if place > 0 && !self.holds(session) {
            return Err("this session has no device to put another one beside".into());
        }
        let turn = self.next_turn(id);
        let all = self.list().await?;
        if self.turn(id) != turn {
            return Ok(());
        }
        let device = all.into_iter().find(|each| each.udid == udid).ok_or("unknown device")?;
        let holder = self.entries().into_iter().find(|(_, live)| live.udid() == udid).map(|(holder, _)| holder);
        if let Some(holder) = holder.filter(|holder| holder != id) {
            let beside = session_of_simulator(&holder) == session;
            return Err(if beside { "this device is already beside" } else { "this device is used by another session" }.into());
        }
        let before = self.get(id);
        let before_state = before.as_ref().map(|live| live.state.borrow().clone());
        let again = before_state.as_ref().is_some_and(|state| state.udid == udid);
        if again && before_state.as_ref().is_some_and(|state| state.phase != SimulatorPhase::Failed) {
            return Ok(());
        }
        let going_off = self.going_off.borrow().get(udid).map(|(_, off)| off.clone());
        let booted = device.booted && going_off.is_none();
        let owned = (again && before_state.is_some_and(|state| state.owned)) || !booted;
        if let Some(before) = before {
            self.release(id, &before, again);
        }

        let live = Rc::new(Live {
            state: RefCell::new(SimulatorState {
                udid: udid.to_owned(),
                name: device.name,
                version: device.version,
                platform: None,
                family: device.family,
                phase: SimulatorPhase::Starting,
                step: if booted { SimulatorStep::Picture } else { SimulatorStep::Boot },
                since: Num(self.now() as f64),
                owned,
                failure: None,
                orientation: SimulatorOrientation::Portrait,
                fold: None,
                size: None,
                pointer: None,
                act: None,
                film: None,
                video: None,
            }),
            input: RefCell::default(),
            gone: watch::Sender::new(false),
            queue: tokio::sync::Mutex::default(),
            typed: RefCell::default(),
            booted_at: RefCell::default(),
            keyboard: RefCell::default(),
            acting: RefCell::default(),
            film: RefCell::default(),
            video: RefCell::default(),
            points: Cell::default(),
            screens: RefCell::default(),
            turning: RefCell::default(),
            told: RefCell::default(),
        });
        self.live.borrow_mut().insert(id.to_owned(), live.clone());
        let now = self.now();
        self.save(|saved| {
            if place == 0 {
                saved.last = Some(udid.to_owned());
            }
            if owned {
                saved.owned.retain(|(own, _)| own != udid);
                saved.owned.push((udid.to_owned(), now));
            }
        });
        self.tell(id, &live);

        if !booted {
            if let Some(going_off) = going_off {
                going_off.await;
            }
            if !self.is_current(id, &live) {
                return Ok(());
            }
            let failed = self.boot(udid).await;
            if !self.is_current(id, &live) {
                // stopped before simctl had begun to boot it: its shutdown came too early
                if !self.entries().iter().any(|(_, each)| each.udid() == udid) {
                    self.turn_off(udid).await;
                }
                return Ok(());
            }
            let now = self.now();
            self.save(|saved| saved.owned.iter_mut().filter(|(own, _)| own == udid).for_each(|(_, at)| *at = now));
            if let Some((reason, detail)) = failed {
                self.fail(id, &live, reason, &detail);
                return Ok(());
            }
            self.change(id, &live, |state| state.step = SimulatorStep::Picture);
        }
        match self.connect(id, &live).await {
            Ok((width, height)) => {
                if self.is_current(id, &live) {
                    self.change(id, &live, |state| {
                        state.phase = SimulatorPhase::Live;
                        state.size = Some(ScreenSize { width: Num(width), height: Num(height) });
                    });
                    self.watch_devices();
                }
            }
            Err(why) => {
                if self.is_current(id, &live) {
                    self.fail(id, &live, SimulatorFailureReason::Picture, &why);
                }
            }
        }
        Ok(())
    }

    /// The session's live device, started if it has none: the last one used, else the newest iPhone that is off. Err: why
    /// it cannot.
    pub async fn ensure(&self, id: &str) -> Result<String, Error> {
        let shown = self.state(id);
        if shown.as_ref().is_none_or(|state| state.phase != SimulatorPhase::Live) {
            let stops = self.stops.borrow().get(id).copied();
            let free: Vec<SimulatorDevice> =
                self.devices().await?.into_iter().filter(|device| !device.booted && device.session_id.as_deref().is_none_or(|holder| holder == id)).collect();
            let picked = || free.iter().find(|each| each.last).or_else(|| free.iter().find(|each| each.family == SimulatorFamily::Iphone)).or(free.first());
            let udid = shown.map(|state| state.udid).or_else(|| picked().map(|device| device.udid.clone()));
            if self.stops.borrow().get(id).copied() != stops {
                return Err("the simulator was stopped".into());
            }
            let udid = udid.ok_or("no device to start")?;
            self.start(id, &udid).await?;
            // a start asked just before by someone else: the same one is waited for
            for _ in 0..BOOT.as_millis() / 250 {
                if self.state(id).is_none_or(|state| state.phase != SimulatorPhase::Starting) {
                    break;
                }
                sleep(Duration::from_millis(250)).await;
            }
        }
        match self.state(id) {
            Some(state) if state.phase == SimulatorPhase::Live => Ok(state.udid),
            state => {
                let failure = state.and_then(|state| state.failure);
                Err(failure
                    .map(|failure| if failure.detail.is_empty() { failure.reason.as_str().to_owned() } else { failure.detail })
                    .unwrap_or_else(|| "the simulator was stopped".to_owned())
                    .into())
            }
        }
    }

    /// Has a device under this name, or is about to.
    pub fn holding(&self, id: &str) -> bool {
        self.has(id) || self.joining.borrow().contains(id)
    }

    fn holds(&self, id: &str) -> bool {
        self.has(id) || (self.deps.held)(id)
    }

    /// A device put beside a session's own, in the first place free, held from now on; None when there is none. Says which
    /// one it is.
    pub async fn start_beside(&self, id: &str, udid: &str, copy: bool) -> Result<Option<String>, Error> {
        let owner = session_of_simulator(id);
        let free = (1..MAX_SIMULATORS).map(|place| simulator_id(owner, place)).find(|each| !self.holds(each) && !self.joining.borrow().contains(each));
        let Some(free) = free.filter(|_| self.holds(owner)) else { return Ok(None) };
        self.joining.borrow_mut().insert(free.clone());
        let started = if copy { self.start_copy(&free, udid).await } else { self.start(&free, udid).await };
        self.joining.borrow_mut().remove(&free);
        started.map(|()| Some(free))
    }

    /// The devices of a session that are live, its own first.
    pub fn live_of(&self, session_id: &str) -> Vec<String> {
        let live = self.live.borrow();
        let mut found = simulators_of(live.keys(), session_id);
        found.retain(|id| live.get(id).is_some_and(|live| live.phase() == SimulatorPhase::Live));
        found
    }

    /// Every device of a session leaves it.
    pub async fn stop_all(&self, session_id: &str) {
        let known: Vec<String> = self.live.borrow().keys().chain(self.turns.borrow().keys()).cloned().collect();
        let mut ids: HashSet<String> = simulators_of(known.iter(), session_id).into_iter().collect();
        ids.insert(session_id.to_owned());
        join_all(ids.iter().map(|id| self.stop_one(id, false))).await;
    }

    /// The device leaves the session, shut down if Snowkite booted it; a start still under way is called off. Those put beside
    /// it leave with the session's own.
    pub async fn stop(&self, id: &str) {
        if place_of_simulator(id) == Some(0) {
            self.stop_all(id).await;
        } else {
            self.stop_one(id, false).await;
        }
    }

    /// The device leaves at once; what it answers ends once it is down. `quietly`: another device takes its place at
    /// once, whose state says so.
    pub fn stop_one(&self, id: &str, quietly: bool) -> LocalBoxFuture<'static, ()> {
        self.next_turn(id);
        *self.stops.borrow_mut().entry(id.to_owned()).or_default() += 1;
        let Some(live) = self.get(id) else { return futures_util::future::ready(()).boxed_local() };
        self.release(id, &live, false);
        if !quietly {
            (self.deps.on_state)(id, None);
        }
        if self.live.borrow().is_empty() {
            self.stop_host();
        }
        let going_off = self.going_off.borrow().get(&live.udid()).map(|(_, off)| off.clone());
        going_off.map_or_else(|| futures_util::future::ready(()).boxed_local(), FutureExt::boxed_local)
    }

    /// The session's device made blank, then started again; only one Snowkite turned on, which it may turn off. It stays the
    /// session's meanwhile.
    pub async fn erase(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        let (udid, owned) = (live.udid(), live.state.borrow().owned);
        if !owned {
            return Err("this device was turned on elsewhere".into());
        }
        self.next_turn(id);
        self.close(&live);
        let since = Num(self.now() as f64);
        self.change(id, &live, |state| {
            state.phase = SimulatorPhase::Starting;
            state.step = SimulatorStep::Erase;
            state.since = since;
            (state.size, state.pointer, state.act, state.film, state.video) = (None, None, None, None, None);
        });
        self.simctl(&["shutdown", &udid]).await;
        if !self.is_current(id, &live) {
            return Ok(());
        }
        let erased = self.simctl(&["erase", &udid]).await;
        if !self.is_current(id, &live) {
            return Ok(());
        }
        live.state.borrow_mut().phase = SimulatorPhase::Failed;
        self.start(id, &udid).await?;
        match erased.code {
            0 => Ok(()),
            _ if erased.stderr.is_empty() => Err("simctl erase".into()),
            _ => Err(erased.stderr.into()),
        }
    }

    /// At once, without waiting: the session no longer has the device, which starts going down if it was ours (`keep_on`:
    /// it is shown again).
    fn release(&self, id: &str, live: &Rc<Live>, keep_on: bool) {
        self.live.borrow_mut().remove(id);
        self.close(live);
        if live.state.borrow().owned && !keep_on {
            // it goes down on its own, waited for or not
            drop(self.turn_off(&live.udid()));
        }
    }

    fn turn_off(&self, udid: &str) -> Off {
        let number = self.number();
        let (simulators, device) = (self.rc(), udid.to_owned());
        let off = spawn_local(async move {
            let done = simulators.simctl(&["shutdown", &device]).await;
            let still_on = done.code != 0 && simulators.list().await.map_or(true, |all| all.iter().any(|each| each.udid == device && each.booted));
            if simulators.going_off.borrow().get(&device).is_none_or(|(own, _)| *own != number) {
                return;
            }
            simulators.going_off.borrow_mut().remove(&device);
            if still_on {
                (simulators.deps.log)(&format!("cannot shut the simulator {device} down"), Some(&done.stderr));
                return;
            }
            if !simulators.entries().iter().any(|(_, each)| each.udid() == device) {
                simulators.save(|saved| saved.owned.retain(|(own, _)| *own != device));
            }
        });
        let off: Off = async move { drop(off.await) }.boxed_local().shared();
        self.going_off.borrow_mut().insert(udid.to_owned(), (number, off.clone()));
        off
    }

    /// A blank device of the same model, for the session; deleted if the session was stopped while it was made.
    async fn start_copy(&self, id: &str, udid: &str) -> Result<(), Error> {
        let turn = self.next_turn(id);
        let made = self.copy(udid).await?;
        if self.turn(id) == turn {
            self.start(id, &made).await
        } else {
            self.simctl(&["delete", &made]).await;
            Ok(())
        }
    }

    /// Snowkite stops: the devices it booted go down on their own, without making it wait.
    pub fn shutdown(&self) {
        let owned: Vec<String> = self.saved.borrow().owned.iter().map(|(udid, _)| udid.clone()).collect();
        // written down as gone: the user may turn one on themselves before the next launch, which must then leave it alone
        self.save(|saved| saved.owned.clear());
        for (_, live) in self.entries() {
            self.close(&live);
        }
        self.live.borrow_mut().clear();
        self.stop_host();
        for udid in owned {
            (self.deps.run_detached)(XCRUN, &["simctl".to_owned(), "shutdown".to_owned(), udid]);
        }
    }

    /// The live screen as a video (H.264), passed on from the host while the page watches. By a WebSocket: a browser opens
    /// six other connections at most to one address, which six screens would hold for good.
    pub async fn stream<S: AsyncRead + AsyncWrite + Unpin>(&self, id: &str, mut socket: WebSocketStream<S>, quality: Quality) {
        let live = self.get(id).filter(|live| live.phase() == SimulatorPhase::Live);
        let Some(live) = live else {
            let _ = socket.close(None).await;
            return;
        };
        let watching = (quality == Quality::Light).then(|| self.light.enter());
        let lighter = match &watching {
            Some(watching) => watching.address.clone().await.ok(),
            None => None,
        };
        // without its device, asking for the sharp one would start its process again for nobody
        let base = match lighter {
            _ if !self.is_current(id, &live) => None,
            Some(lighter) => Some(lighter),
            None => self.address().await.ok(),
        };
        let video = match base.filter(|_| self.is_current(id, &live)) {
            Some(base) => request(&format!("{base}/helper/{}/stream.avcc", live.udid()), None).await.ok().filter(|(answer, _)| answer.status() == 200),
            None => None,
        };
        let Some((answer, connected)) = video else {
            let _ = socket.close(None).await;
            return;
        };
        let video = pieces(answer.into_body(), connected);
        let mut video = std::pin::pin!(video);
        let mut gone = live.gone.subscribe();
        let (mut to_page, mut from_page) = socket.split();
        let mut late = Lateness::default();
        let mut too_late = false;
        let watched = async {
            while let Some(piece) = video.next().await {
                late.stopped(self.now());
                if to_page.send(Message::Binary(piece)).await.is_err() {
                    return;
                }
                if late.resumed(self.now()) && quality == Quality::Auto {
                    too_late = true;
                    return;
                }
            }
        };
        let left = async { while from_page.next().await.is_some_and(|said| said.is_ok_and(|said| !said.is_close())) {} };
        tokio::select! {
            () = watched => {}
            () = left => {}
            _ = gone.wait_for(|gone| *gone) => {}
        }
        let frame = too_late.then(|| CloseFrame { code: CloseCode::from(TOO_LATE_CODE), reason: "".into() });
        // a page that takes nothing any more is not waited for
        let _ = tokio::time::timeout(ELEMENTS_AGAIN, to_page.send(Message::Close(frame))).await;
    }

    /// The same as pictures (MJPEG), for a browser that decodes no video: their type, and the pictures until the device
    /// leaves. Ok(None): no live device.
    pub async fn watch(&self, id: &str) -> Result<Option<(String, LocalBoxFuture<'static, ()>, std::pin::Pin<Box<dyn Stream<Item = Bytes>>>)>, Error> {
        let Some(live) = self.get(id).filter(|live| live.phase() == SimulatorPhase::Live) else { return Ok(None) };
        let base = self.address().await?;
        let (answer, connected) = request(&format!("{base}/helper/{}/stream.mjpeg", live.udid()), None).await?;
        if answer.status() != 200 {
            return Err("serve-sim does not answer".into());
        }
        let kind = answer.headers().get(hyper::header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or("application/octet-stream").to_owned();
        let mut gone = live.gone.subscribe();
        let left = async move { drop(gone.wait_for(|gone| *gone).await) }.boxed_local();
        Ok(Some((kind, left, Box::pin(pieces(answer.into_body(), connected)))))
    }

    /// What the user does over the picture.
    pub async fn input(&self, id: &str, input: SimulatorInput) -> Result<(), Error> {
        let live = self.shown(id)?;
        let orientation = live.state.borrow().orientation.clone();
        match input {
            SimulatorInput::Touch { r#type, x, y } => self.touch_at(&live, &r#type, x.0, y.0),
            SimulatorInput::Pinch { r#type, x, y } => {
                let (x1, y1) = upright_point(&orientation, x.0, y.0);
                let (x2, y2) = upright_point(&orientation, 1.0 - x.0, 1.0 - y.0);
                self.send_to(&live, PINCH, &json!({ "type": r#type.as_str(), "x1": Num(x1), "y1": Num(y1), "x2": Num(x2), "y2": Num(y2) }));
            }
            SimulatorInput::Wheel { x, y, dx, dy } => {
                let (x, y) = upright_point(&orientation, x.0, y.0);
                let (dx, dy) = upright_delta(&orientation, dx.0, dy.0);
                self.send_to(&live, SCROLL, &json!({ "x": Num(x), "y": Num(y), "dx": Num(dx), "dy": Num(dy) }));
            }
            SimulatorInput::Key { key } => {
                let _turn = live.queue.lock().await;
                self.press(&live, &named_events(&key)).await;
            }
            SimulatorInput::Shortcut { letter } => {
                let _turn = live.queue.lock().await;
                self.shortcut(&live, &letter).await;
            }
            SimulatorInput::Text { text } => self.type_text(&live, &text).await?,
        }
        Ok(())
    }

    pub fn home(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        self.send_to(&live, BUTTON, &json!({ "button": "home" }));
        Ok(())
    }

    /// Turned to a side given, or to the other one.
    pub fn rotate(&self, id: &str, to: Option<SimulatorOrientation>) -> Result<(), Error> {
        let live = self.shown(id)?;
        let (current, fold) = {
            let state = live.state.borrow();
            (state.orientation.clone(), state.fold.clone())
        };
        if to.as_ref() == Some(&current) {
            return Ok(());
        }
        let orientation = to.unwrap_or(if current == SimulatorOrientation::Portrait { SimulatorOrientation::LandscapeLeft } else { SimulatorOrientation::Portrait });
        self.send_to(&live, ORIENTATION, &json!({ "orientation": held_for(&orientation, fold.as_ref()) }));
        if fold.is_some() {
            self.wait_turn(id, &live);
        }
        if let Some(film) = live.film.borrow().as_ref() {
            self.count_sideways(&live, film);
        }
        live.points.set(live.points.get().map(|(width, height)| (height, width)));
        self.change(id, &live, |state| {
            state.orientation = orientation;
            state.pointer = None;
        });
        Ok(())
    }

    /// Folds an iPhone Duo, whose other screen then shows: the size of the picture changes once it does (reshape).
    pub fn fold(&self, id: &str, to: SimulatorFold) -> Result<(), Error> {
        let live = self.shown(id)?;
        let fold = live.state.borrow().fold.clone().ok_or("this device does not fold")?;
        if to != fold {
            self.send_to(&live, FOLD, &json!({ "pose": to.as_str() }));
        }
        Ok(())
    }

    /// The same for the agent, whose touches wait for the other screen.
    pub async fn fold_and_wait(&self, id: &str, to: SimulatorFold) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Fold, None)?;
        self.fold(id, to.clone())?;
        let folded = || live.state.borrow().fold.as_ref() == Some(&to);
        for _ in 0..FOLD_MS / 100 {
            if folded() {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        if !folded() {
            return Err("the device did not fold".into());
        }
        sleep(FOLDED).await;
        Ok(())
    }

    /// The agent's touch, held `held`, its pointer shown to the user.
    pub async fn touch(&self, id: &str, x: f64, y: f64, held: Duration) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Touch, Some((x, y)))?;
        let _turn = live.queue.lock().await;
        self.touch_at(&live, &TouchType::Begin, x, y);
        sleep(held).await;
        self.touch_at(&live, &TouchType::End, x, y);
        Ok(())
    }

    pub async fn swipe(&self, id: &str, from: (f64, f64), to: (f64, f64), over: Duration) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Swipe, Some(from))?;
        {
            let _turn = live.queue.lock().await;
            let steps = (over.as_millis() as f64 / SWIPE_STEP.as_millis() as f64).round().max(2.0);
            self.touch_at(&live, &TouchType::Begin, from.0, from.1);
            for step in 1..=steps as u32 {
                sleep(SWIPE_STEP).await;
                let done = f64::from(step) / steps;
                self.touch_at(&live, &TouchType::Move, from.0 + (to.0 - from.0) * done, from.1 + (to.1 - from.1) * done);
            }
            self.touch_at(&live, &TouchType::End, to.0, to.1);
        }
        self.acting(id, SimulatorAct::Swipe, Some(to))?;
        Ok(())
    }

    pub async fn write(&self, id: &str, text: &str) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Type, None)?;
        self.type_text(&live, text).await
    }

    /// Home, as the agent.
    pub fn agent_home(&self, id: &str) -> Result<(), Error> {
        self.acting(id, SimulatorAct::Home, None)?;
        self.home(id)
    }

    /// Rotate, as the agent.
    pub fn agent_rotate(&self, id: &str) -> Result<(), Error> {
        self.acting(id, SimulatorAct::Rotate, None)?;
        self.rotate(id, None)
    }

    /// The screen as shown, in full (a PNG), for the user's message.
    pub async fn capture(&self, id: &str) -> Result<Vec<u8>, Error> {
        let live = self.shown(id)?;
        self.picture(&live, &["-s", "format", "png"], "png").await
    }

    /// The screen as shown, small enough for the agent, whose touches are then given in its pixels.
    pub async fn look(&self, id: &str) -> Result<Picture, Error> {
        let live = self.acting(id, SimulatorAct::Screenshot, None)?;
        let side = format!("{AGENT_PICTURE}");
        let data = self.picture(&live, &["-Z", &side, "-s", "format", "jpeg", "-s", "formatOptions", "80"], "jpg").await?;
        let (width, height) = self.agent_size(id)?;
        Ok(Picture { data: STANDARD.encode(data), media_type: "image/jpeg", width, height })
    }

    /// What is on the screen, for the page; None while iOS does not tell.
    pub async fn elements(&self, id: &str) -> Result<(String, Option<Vec<ScreenElement>>), Error> {
        let live = self.shown(id)?;
        let (udid, family) = (live.udid(), live.state.borrow().family.clone());
        let answer = self.ask(id, &live, "/ax", None).await?;
        Ok((udid, answer.ok.then(|| screen_elements(&answer.text, &family)).flatten()))
    }

    /// The same for the agent, each with the name it is touched by. An app just opened tells nothing for a few seconds:
    /// asked again meanwhile.
    pub async fn list_elements(&self, id: &str) -> Result<String, Error> {
        let asked = self.acting(id, SimulatorAct::Elements, None)?;
        let told = self.patiently(id, &asked, "/ax/snapshot").await?;
        let live = self.shown(id)?;
        if let (Some(width), Some(height)) = (told["screen"]["width"].as_f64(), told["screen"]["height"].as_f64())
            && width > 0.0
            && height > 0.0
        {
            live.points.set(Some((width, height)));
        }
        Ok(told_elements(&told["nodes"]))
    }

    /// The agent's touch of an element, by its name: where it is now, or not at all; then what it changed, once the screen
    /// is still.
    pub async fn touch_element(&self, id: &str, element: &str, long: bool) -> Result<String, Error> {
        let live = self.acting(id, SimulatorAct::Touch, None)?;
        // only the touch holds back what else is typed or touched: the screen may take long to be still
        let target = {
            let _turn = live.queue.lock().await;
            let asked = json!({ "ref": element, "action": if long { "longpress" } else { "tap" } });
            let answer = self.ask(id, &live, "/ax/act", Some(asked.to_string())).await?;
            if !answer.ok {
                return Err(refusal(&answer));
            }
            let target = answer.json["target"].clone();
            if let (Some((width, height)), Some(x), Some(y)) = (live.points.get(), target["center"]["x"].as_f64(), target["center"]["y"].as_f64()) {
                self.acting(id, SimulatorAct::Touch, Some((x / width, y / height)))?;
            }
            target
        };
        let changed = match self.settle(id).await {
            Ok(changed) => changed,
            Err(Error::Element(_)) => "screen: nothing told yet".to_owned(),
            Err(other) => return Err(other),
        };
        Ok(format!("touched {}\n{changed}", told_target(&target)))
    }

    /// Waits until the screen stops moving; what changed since the agent last looked.
    pub async fn settle(&self, id: &str) -> Result<String, Error> {
        let live = self.acting(id, SimulatorAct::Wait, None)?;
        Ok(told_change(&self.patiently(id, &live, &format!("/ax/settle?timeoutMs={SETTLE_MS}")).await?))
    }

    async fn patiently(&self, id: &str, live: &Rc<Live>, path: &str) -> Result<Value, Error> {
        let deadline = self.now() + ELEMENTS_MS;
        loop {
            let answer = self.ask(id, live, path, None).await?;
            if answer.ok {
                return Ok(answer.json);
            }
            let why = refusal(&answer);
            if !matches!(why, Error::Element(_)) || self.now() > deadline {
                return Err(why);
            }
            sleep(ELEMENTS_AGAIN).await;
        }
    }

    /// Asks serve-sim about the device while the session still has it, without ever starting it again.
    async fn ask(&self, id: &str, live: &Rc<Live>, path: &str, body: Option<String>) -> Result<Told, Error> {
        let host = self.host.borrow().as_ref().map(|(_, address)| address.clone());
        let host = host.filter(|_| self.is_current(id, live) && live.phase() == SimulatorPhase::Live).ok_or(NOT_LIVE)?;
        let base = host.await?;
        let udid = live.udid();
        // the wait for the device may have outlived it
        if !self.is_current(id, live) {
            return Err(NOT_LIVE.into());
        }
        let (status, text) = fetch(&format!("{base}/helper/{udid}{path}"), body, Duration::from_millis(SETTLE_MS + 20_000)).await?;
        // not its own words: its process stopped halfway
        let json = serde_json::from_str::<Value>(&text).ok();
        Ok(Told { ok: (200..300).contains(&status) && json.is_some(), text, json: json.unwrap_or_default() })
    }

    async fn start_film(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        if live.film.borrow().is_some() {
            return Ok(());
        }
        self.drop_video(id);
        fs::create_dir_all(&self.films).map_err(|error| error.to_string())?;
        let folder = tempfile::Builder::new().prefix("film-").tempdir_in(&self.films).map_err(|error| error.to_string())?.keep();
        let file = folder.join("film.mp4");
        let display = self.display_of(&live);
        let process = (self.deps.film)(&live.udid(), &file, display.as_deref());
        let film = Rc::new(Filming {
            stop: process.stop,
            folder,
            sideways: Cell::new(0),
            turned_at: Cell::new(self.now()),
            asked: Cell::new(false),
            watch: RefCell::default(),
            over: OnceCell::new(),
        });
        let (simulators, session, device) = (self.rc(), id.to_owned(), live.clone());
        let watched = file.clone();
        let watching = spawn_local(async move {
            loop {
                sleep(WATCH_FILM).await;
                let since = device.state.borrow().film.as_ref().map(|film| film.since.0 as i64);
                if since.is_some_and(|since| simulators.now() - since > MAX_FILM_MS) || fs::metadata(&watched).is_ok_and(|found| found.len() > MAX_FILM_BYTES) {
                    simulators.end_film(&session, &device);
                }
            }
        });
        *film.watch.borrow_mut() = Some(watching.abort_handle());
        *live.film.borrow_mut() = Some(film.clone());
        let (simulators, session, device, kept, ended) = (self.rc(), id.to_owned(), live.clone(), film.clone(), process.ended);
        let over = spawn_local(async move {
            let whole = ended.await;
            simulators.keep_film(&session, &device, &kept, whole)
        });
        let over = async move { over.await.unwrap_or_else(|_| Err("simctl recordVideo".to_owned())) }.boxed_local().shared();
        let _ = film.over.set(over.clone());
        let since = Num(self.now() as f64);
        self.change(id, &live, |state| state.film = Some(SimulatorFilm { phase: shared::types::FilmPhase::Starting, since }));
        if let Err(why) = process.started.await {
            let _ = over.await;
            return Err(why.into());
        }
        if !live.film.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, &film)) {
            return Ok(());
        }
        film.sideways.set(0);
        film.turned_at.set(self.now());
        let since = Num(self.now() as f64);
        self.change(id, &live, |state| state.film = Some(SimulatorFilm { phase: shared::types::FilmPhase::On, since }));
        let (simulators, asked) = (self.rc(), film.clone());
        spawn_local(async move {
            if let Err(why) = over.await
                && !asked.asked.get()
            {
                (simulators.deps.log)("the film stopped on its own", Some(&why));
            }
        });
        if self.display_of(&live) != display {
            self.end_film(id, &live);
        }
        Ok(())
    }

    /// Asks for the end of the film: it is kept once simctl is done with it.
    fn end_film(&self, id: &str, live: &Rc<Live>) {
        let Some(film) = live.film.borrow().clone() else { return };
        let Some(shown) = live.state.borrow().film.clone().filter(|film| film.phase == shared::types::FilmPhase::On) else { return };
        film.asked.set(true);
        (film.stop)();
        self.change(id, live, |state| state.film = Some(SimulatorFilm { phase: shared::types::FilmPhase::Ending, ..shown }));
    }

    async fn cut_film(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        let film = live.film.borrow().clone();
        self.end_film(id, &live);
        let over = film.and_then(|film| film.over.get().cloned());
        if let Some(over) = over {
            over.await?;
        }
        Ok(())
    }

    /// The film is over: kept for the page if it is whole and the session still has the device, thrown away otherwise.
    fn keep_film(&self, id: &str, live: &Rc<Live>, film: &Rc<Filming>, whole: bool) -> Result<(), String> {
        if let Some(watch) = film.watch.borrow_mut().take() {
            watch.abort();
        }
        let shown = live.film.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, film)) && self.is_current(id, live);
        let file = film.folder.join("film.mp4");
        let since = live.state.borrow().film.as_ref().map_or_else(|| self.now(), |film| film.since.0 as i64);
        let ms = self.now() - since;
        self.count_sideways(live, film);
        let video = if whole {
            let turned = if shown && film.sideways.get() > ms / 2 { turn_file(&file).map(drop) } else { Ok(()) };
            turned.and_then(|()| fs::metadata(&file)).map_err(|error| error.to_string())
        } else {
            Err("simctl recordVideo".to_owned())
        };
        if !shown || video.is_err() {
            let _ = fs::remove_dir_all(&film.folder);
        }
        if !shown {
            return Ok(());
        }
        *live.film.borrow_mut() = None;
        if video.is_ok() {
            *live.video.borrow_mut() = Some(film.folder.clone());
        }
        let told = video.as_ref().ok().map(|found| SimulatorVideo { id: format!("{}-{}", self.now(), self.number()), ms: Num(ms as f64), size: Num(found.len() as f64) });
        self.change(id, live, |state| (state.film, state.video) = (None, told));
        video.map(drop)
    }

    /// How long the device was turned while it is filmed: the film is turned as it was for the longest.
    fn count_sideways(&self, live: &Live, film: &Filming) {
        let now = self.now();
        if live.state.borrow().orientation != SimulatorOrientation::Portrait {
            film.sideways.set(film.sideways.get() + now - film.turned_at.get());
        }
        film.turned_at.set(now);
    }

    /// Where the last film is, for the page to play.
    pub fn film(&self, id: &str) -> Option<PathBuf> {
        self.get(id)?.video.borrow().as_ref().map(|folder| folder.join("film.mp4"))
    }

    fn drop_video(&self, id: &str) {
        let Some(live) = self.get(id) else { return };
        let Some(folder) = live.video.borrow_mut().take() else { return };
        let _ = fs::remove_dir_all(folder);
        self.change(id, &live, |state| state.video = None);
    }

    /// The device leaves: its film ends, thrown away once simctl is done with it.
    fn forget_films(&self, live: &Live) {
        if let Some(folder) = live.video.borrow_mut().take() {
            let _ = fs::remove_dir_all(folder);
        }
        if let Some(film) = live.film.borrow_mut().take() {
            (film.stop)();
        }
    }

    /// The films a Snowkite that crashed left: one may still be going on, by the only path it can have.
    async fn clear_films(&self) {
        if !self.films.exists() {
            return;
        }
        let path: String = self.films.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() || "_/-".contains(c) { c } else { '.' }).collect();
        self.run("/usr/bin/pkill", &["-INT", "-f", &path], RunOptions::default()).await;
        let _ = fs::remove_dir_all(&self.films);
    }

    /// The size of the picture the agent sees: its touches are pixels of it.
    pub fn agent_size(&self, id: &str) -> Result<(u32, u32), Error> {
        let live = self.shown(id)?;
        let state = live.state.borrow();
        let size = state.size.as_ref().ok_or(NOT_LIVE)?;
        let scale = (AGENT_PICTURE / size.width.0.max(size.height.0)).min(1.0);
        let (width, height) = ((size.width.0 * scale).round() as u32, (size.height.0 * scale).round() as u32);
        Ok(if state.orientation == SimulatorOrientation::Portrait { (width, height) } else { (height, width) })
    }

    fn display_of(&self, live: &Live) -> Option<String> {
        let state = live.state.borrow();
        state.size.as_ref().and_then(|size| display_shown(&live.screens.borrow(), size.width.0, size.height.0))
    }

    async fn picture(&self, live: &Live, convert: &[&str], extension: &str) -> Result<Vec<u8>, Error> {
        let display = self.display_of(live);
        let folder = tempfile::Builder::new().prefix("snowkite-simulator-").tempdir().map_err(|error| error.to_string())?;
        let shot = folder.path().join("screen.png").to_string_lossy().into_owned();
        let made = folder.path().join(format!("shown.{extension}")).to_string_lossy().into_owned();
        let udid = live.udid();
        let display = display.map(|display| format!("--display={display}"));
        let mut args = vec!["io", &udid, "screenshot", "--type=png"];
        args.extend(display.as_deref());
        args.push(&shot);
        let taken = self.simctl(&args).await;
        if taken.code != 0 {
            return Err(if taken.stderr.is_empty() { "no screenshot".into() } else { taken.stderr.into() });
        }
        let mut args = if live.state.borrow().orientation == SimulatorOrientation::LandscapeLeft { vec!["-r", "90"] } else { Vec::new() };
        args.extend_from_slice(convert);
        args.extend_from_slice(&[&shot, "--out", &made]);
        let converted = self.run("/usr/bin/sips", &args, RunOptions::default()).await;
        if converted.code != 0 {
            return Err(if converted.stderr.is_empty() { "no picture".into() } else { converted.stderr.into() });
        }
        fs::read(&made).map_err(|error| Error::Failed(error.to_string()))
    }

    fn shown(&self, id: &str) -> Result<Rc<Live>, Error> {
        self.get(id).filter(|live| live.phase() == SimulatorPhase::Live).ok_or_else(|| NOT_LIVE.into())
    }

    /// The agent does something in it: said for a few seconds, with where it touches.
    fn acting(&self, id: &str, act: SimulatorAct, at: Option<(f64, f64)>) -> Result<Rc<Live>, Error> {
        let live = self.shown(id)?;
        let (simulators, session, device) = (self.rc(), id.to_owned(), live.clone());
        let after = spawn_local(async move {
            sleep(ACT).await;
            if simulators.is_current(&session, &device) {
                simulators.change(&session, &device, |state| state.act = None);
            }
        });
        if let Some(before) = live.acting.borrow_mut().replace(after.abort_handle()) {
            before.abort();
        }
        self.change(id, &live, |state| {
            state.act = Some(act);
            if let Some((x, y)) = at {
                let touches = state.pointer.as_ref().map_or(0.0, |pointer| pointer.touches.0);
                state.pointer = Some(SimulatorPointer { x: Num(x), y: Num(y), touches: Num(touches + 1.0) });
            }
        });
        Ok(live)
    }

    fn touch_at(&self, live: &Live, kind: &TouchType, x: f64, y: f64) {
        let orientation = live.state.borrow().orientation.clone();
        let (upright_x, upright_y) = upright_point(&orientation, x, y);
        let mut body = json!({ "type": kind.as_str(), "x": Num(upright_x), "y": Num(upright_y) });
        if *kind == TouchType::Begin && y >= HOME_BAND {
            body["edge"] = if orientation == SimulatorOrientation::Portrait { BOTTOM_EDGE } else { LEFT_EDGE }.into();
        }
        self.send_to(live, TOUCH, &body);
    }

    async fn type_text(&self, live: &Rc<Live>, text: &str) -> Result<(), Error> {
        let waiting = !live.typed.borrow().is_empty();
        live.typed.borrow_mut().push_str(text);
        let _turn = live.queue.lock().await;
        // what was waiting took this text with it
        if waiting {
            return Ok(());
        }
        let all = std::mem::take(&mut *live.typed.borrow_mut());
        let keyboard = self.keyboard(live).await;
        match layout_of(&keyboard).and_then(|layout| text_events(&all, layout)) {
            Some(events) => self.press(live, &events).await,
            None => self.paste(live, all).await?,
        }
        Ok(())
    }

    async fn paste(&self, live: &Rc<Live>, text: String) -> Result<(), Error> {
        const UTF8: &[(&str, &str)] = &[("LANG", "en_US.UTF-8"), ("LC_ALL", "en_US.UTF-8")];
        let udid = live.udid();
        let options = RunOptions { input: Some(text), timeout: Some(Duration::from_secs(15)), env: UTF8 };
        let copied = self.run(XCRUN, &["simctl", "pbcopy", &udid], options).await;
        if copied.code != 0 {
            return Err(if copied.stderr.is_empty() { "the text could not be pasted".into() } else { copied.stderr.into() });
        }
        self.shortcut(live, "v").await;
        Ok(())
    }

    async fn shortcut(&self, live: &Rc<Live>, letter: &str) {
        let layout = layout_of(&self.keyboard(live).await).unwrap_or_else(us);
        self.press(live, &shortcut_events(letter, layout)).await;
    }

    /// The name of the device's keyboard, read again now and then, without making the keys wait for it.
    async fn keyboard(&self, live: &Rc<Live>) -> String {
        let cached = live.keyboard.borrow().clone();
        let Some((name, at)) = cached else { return self.read_keyboard(live).await };
        if self.now() - at > KEYBOARD_MS {
            // dated now: the keys that follow do not ask for it again while it is read
            *live.keyboard.borrow_mut() = Some((name.clone(), self.now()));
            let (simulators, live) = (self.rc(), live.clone());
            spawn_local(async move { drop(simulators.read_keyboard(&live).await) });
        }
        name
    }

    async fn read_keyboard(&self, live: &Live) -> String {
        let udid = live.udid();
        let read = self.simctl(&["spawn", &udid, "defaults", "read", "com.apple.keyboard.preferences", "KeyboardsCurrentAndNext"]).await;
        let name = if read.code == 0 { read.stdout.split('"').nth(1).unwrap_or_default().to_owned() } else { String::new() };
        *live.keyboard.borrow_mut() = Some((name.clone(), self.now()));
        name
    }

    async fn press(&self, live: &Live, events: &[KeyEvent]) {
        for event in events {
            self.send_to(live, KEY, &json!(event));
            sleep(KEY_GAP).await;
        }
    }

    fn send_to(&self, live: &Live, tag: u8, body: &Value) {
        if let Some((_, input)) = live.input.borrow().as_ref() {
            let mut message = vec![tag];
            message.extend_from_slice(body.to_string().as_bytes());
            // a connection that closed says so itself
            let _ = input.send(message);
        }
    }

    async fn list(&self) -> Result<Vec<Listed>, Error> {
        let listed = self.simctl(&["list", "devices", "available", "-j"]).await;
        let failed = || Error::Failed(if listed.stderr.is_empty() { "simctl does not answer".to_owned() } else { listed.stderr.clone() });
        if listed.code != 0 {
            return Err(failed());
        }
        parse_devices(&listed.stdout).ok_or_else(failed)
    }

    /// A new device of the same model and iOS, blank: a device that is on cannot be cloned.
    async fn copy(&self, udid: &str) -> Result<String, Error> {
        let all = self.list().await?;
        let model = all.iter().find(|each| each.udid == udid).ok_or("unknown device")?;
        let taken: Vec<&str> = all.iter().map(|each| each.name.as_str()).collect();
        let made = self.simctl(&["create", &copy_name(&model.name, &taken), &model.kind, &model.runtime]).await;
        if made.code != 0 {
            return Err(if made.stderr.is_empty() { "the device could not be created".into() } else { made.stderr.into() });
        }
        Ok(made.stdout.trim().to_owned())
    }

    /// None once iOS runs, else why it does not.
    async fn boot(&self, udid: &str) -> Option<(SimulatorFailureReason, String)> {
        let ready = self.run(XCRUN, &["simctl", "bootstatus", udid, "-b"], RunOptions { timeout: Some(BOOT), ..RunOptions::default() }).await;
        if ready.code == 0 {
            return None;
        }
        // bootstatus may give up on a device that is on (serve-sim saw it with Xcode 27)
        let on = self.list().await.is_ok_and(|all| all.iter().any(|each| each.udid == udid && each.booted));
        if ready.stderr == "timeout" {
            return Some((SimulatorFailureReason::Timeout, format!("simctl bootstatus: {} s", BOOT.as_secs())));
        }
        if on {
            return None;
        }
        let detail = if ready.stderr.is_empty() {
            let said: Vec<char> = ready.stdout.trim().chars().collect();
            said[said.len().saturating_sub(500)..].iter().collect()
        } else {
            ready.stderr
        };
        Some((SimulatorFailureReason::Boot, detail))
    }

    /// The device's input, and its size with its first picture.
    async fn connect(&self, id: &str, live: &Rc<Live>) -> Result<(f64, f64), String> {
        let host = self.address().await?;
        let udid = live.udid();
        let address = format!("{host}/helper/{udid}");
        let still = || self.is_current(id, live) && self.host.borrow().is_some();
        let deadline = self.now() + PICTURE_MS;
        let size = loop {
            let answer = fetch(&format!("{address}/config"), None, Duration::from_secs(5)).await.ok();
            let answer = answer.filter(|(status, _)| (200..300).contains(status)).and_then(|(_, text)| serde_json::from_str::<Value>(&text).ok());
            if let Some(size) = answer.as_ref().and_then(size_in) {
                break size;
            }
            if self.now() > deadline {
                return Err("no picture of the simulator".to_owned());
            }
            sleep(Duration::from_millis(250)).await;
            if !still() {
                return Err(HOST_WORD.to_owned());
            }
        };
        let screens = self.simctl(&["io", &udid, "enumerate"]).await;
        if !still() {
            return Err(HOST_WORD.to_owned());
        }
        *live.screens.borrow_mut() = if screens.code == 0 { screens.stdout } else { String::new() };
        let (socket, _) = tokio_tungstenite::connect_async(format!("{}/ws", address.replacen("http", "ws", 1))).await.map_err(|_| HOST_WORD)?;
        if !still() {
            return Err(HOST_WORD.to_owned());
        }
        let number = self.number();
        let (input, mut typed) = mpsc::unbounded_channel::<Vec<u8>>();
        *live.input.borrow_mut() = Some((number, input));
        let (simulators, session, device) = (self.rc(), id.to_owned(), live.clone());
        spawn_local(async move {
            let (mut to_device, mut from_device) = socket.split();
            loop {
                tokio::select! {
                    message = typed.recv() => match message {
                        Some(message) => {
                            if to_device.send(Message::Binary(message.into())).await.is_err() {
                                break;
                            }
                        }
                        // the device left
                        None => {
                            let _ = to_device.close().await;
                            return;
                        }
                    },
                    heard = from_device.next() => match heard {
                        Some(Ok(Message::Binary(data))) if data.first() == Some(&CONFIG) => simulators.reshape(&session, &device, &String::from_utf8_lossy(&data[1..])),
                        Some(Ok(_)) => {}
                        _ => break,
                    },
                }
            }
            let ours = device.input.borrow().as_ref().is_some_and(|(own, _)| *own == number);
            if ours && simulators.is_current(&session, &device) {
                simulators.fail(&session, &device, SimulatorFailureReason::Picture, HOST_WORD);
            }
        });
        Ok(size)
    }

    fn wait_turn(&self, id: &str, live: &Rc<Live>) {
        let (simulators, session, device) = (self.rc(), id.to_owned(), live.clone());
        let after = spawn_local(async move {
            sleep(TURN).await;
            device.turning.borrow_mut().take();
            let told = device.told.borrow().clone();
            if let Some(told) = told {
                simulators.reshape(&session, &device, &told);
            }
        });
        if let Some(before) = live.turning.borrow_mut().replace(after.abort_handle()) {
            before.abort();
        }
    }

    /// The screen shown is another one, or a foldable is folded or turned otherwise.
    fn reshape(&self, id: &str, live: &Rc<Live>, told: &str) {
        if !self.is_current(id, live) {
            return;
        }
        *live.told.borrow_mut() = Some(told.to_owned());
        let Ok(config) = serde_json::from_str::<Value>(told) else { return };
        let (shown_size, shown_fold, shown_orientation) = {
            let state = live.state.borrow();
            (state.size.clone(), state.fold.clone(), state.orientation.clone())
        };
        let size = size_in(&config);
        let fold = config["hingeDegrees"].as_f64().map(fold_at).or_else(|| shown_fold.clone());
        let resized = size.zip(shown_size).is_some_and(|((width, _), shown)| width != shown.width.0);
        let turning = live.turning.borrow().is_some();
        let orientation = if fold.is_some() && !turning { turned_as(&config["orientation"]) } else { shown_orientation.clone() };
        let moved = resized || orientation != shown_orientation;
        if !moved && fold == shown_fold {
            return;
        }
        if moved && let Some(film) = live.film.borrow().as_ref() {
            self.count_sideways(live, film);
        }
        if resized {
            self.end_film(id, live);
        }
        if moved {
            live.points.set(None);
        }
        self.change(id, live, |state| {
            if fold.is_some() {
                state.fold = fold;
            }
            if let Some((width, height)) = size.filter(|_| resized) {
                state.size = Some(ScreenSize { width: Num(width), height: Num(height) });
            }
            if moved {
                state.orientation = orientation;
                state.pointer = None;
            }
        });
    }

    fn address(&self) -> Address {
        if let Some((_, address)) = self.host.borrow().as_ref() {
            return address.clone();
        }
        let number = self.number();
        let gone = self.me.clone();
        let starting = started(
            self.deps.host.clone(),
            Box::new(move || {
                if let Some(simulators) = gone.upgrade() {
                    simulators.host_gone(number);
                }
            }),
        );
        let simulators = self.rc();
        let starting = spawn_local(async move {
            let address = starting.await;
            if address.is_err() {
                simulators.forget_host(number);
            }
            address
        });
        let address = async move { starting.await.unwrap_or_else(|_| Err("the simulator host stopped".to_owned())) }.boxed_local().shared();
        *self.host.borrow_mut() = Some((number, address.clone()));
        address
    }

    fn forget_host(&self, number: u64) {
        let mut host = self.host.borrow_mut();
        if host.as_ref().is_some_and(|(own, _)| *own == number) {
            *host = None;
        }
    }

    fn host_gone(&self, number: u64) {
        self.forget_host(number);
        for (id, live) in self.entries() {
            if live.phase() == SimulatorPhase::Live {
                self.fail(&id, &live, SimulatorFailureReason::Picture, HOST_WORD);
            }
        }
    }

    fn stop_host(&self) {
        if let Some(watching) = self.watching.borrow_mut().take() {
            watching.abort();
        }
        self.light.stop();
        if self.host.borrow_mut().take().is_some() {
            self.deps.host.stop();
        }
    }

    fn watch_devices(&self) {
        if self.watching.borrow().is_some() {
            return;
        }
        let simulators = self.me.clone();
        let watching = spawn_local(async move {
            loop {
                sleep(WATCH).await;
                let Some(simulators) = simulators.upgrade() else { return };
                simulators.look_for_off().await;
            }
        });
        *self.watching.borrow_mut() = Some(watching.abort_handle());
    }

    /// The live devices that are no longer on, shut down from Xcode or by a command, say so.
    pub async fn look_for_off(&self) {
        let before: Vec<(String, Rc<Live>)> = self
            .entries()
            .into_iter()
            .filter(|(_, live)| {
                let state = live.state.borrow();
                state.phase == SimulatorPhase::Live || (state.owned && state.failure.as_ref().is_some_and(|failure| failure.reason == SimulatorFailureReason::Picture))
            })
            .collect();
        let Ok(all) = self.list().await else { return };
        for (id, live) in before {
            if !self.is_current(&id, &live) || live.phase() == SimulatorPhase::Starting {
                continue;
            }
            let udid = live.udid();
            let device = all.iter().find(|each| each.udid == udid && each.booted);
            if let Some(device) = device {
                live.booted_at.borrow_mut().get_or_insert_with(|| device.booted_at.clone());
            }
            let booted_again = device.is_none_or(|device| live.booted_at.borrow().as_ref() != Some(&device.booted_at));
            if booted_again {
                self.disown(&id, &live);
            }
            if device.is_none() && live.phase() == SimulatorPhase::Live {
                self.fail(&id, &live, SimulatorFailureReason::Off, "");
            }
        }
    }

    fn disown(&self, id: &str, live: &Rc<Live>) {
        if !live.state.borrow().owned {
            return;
        }
        let udid = live.udid();
        self.save(|saved| saved.owned.retain(|(own, _)| *own != udid));
        self.change(id, live, |state| state.owned = false);
    }

    fn close(&self, live: &Live) {
        if let Some(acting) = live.acting.borrow_mut().take() {
            acting.abort();
        }
        if let Some(turning) = live.turning.borrow_mut().take() {
            turning.abort();
        }
        live.input.borrow_mut().take();
        live.gone.send_replace(true);
        self.forget_films(live);
    }

    fn fail(&self, id: &str, live: &Rc<Live>, reason: SimulatorFailureReason, detail: &str) {
        self.close(live);
        (self.deps.log)(&format!("simulator {}: {}", live.state.borrow().name, reason.as_str()), Some(detail));
        let failure = SimulatorFailure { reason, detail: detail.chars().take(500).collect() };
        self.change(id, live, |state| {
            state.phase = SimulatorPhase::Failed;
            state.failure = Some(failure);
            state.act = None;
        });
    }

    fn change(&self, id: &str, live: &Live, changes: impl FnOnce(&mut SimulatorState)) {
        changes(&mut live.state.borrow_mut());
        self.tell(id, live);
    }

    fn tell(&self, id: &str, live: &Live) {
        // a copy: who hears it may ask for the state
        let state = live.state.borrow().clone();
        (self.deps.on_state)(id, Some(state));
    }

    fn save(&self, changes: impl FnOnce(&mut Saved)) {
        changes(&mut self.saved.borrow_mut());
        let saved = self.saved.borrow();
        let owned: Vec<Value> = saved.owned.iter().map(|(udid, at)| json!({ "udid": udid, "at": at })).collect();
        if let Err(error) = write_whole(&self.deps.file, &json!({ "owned": owned, "last": saved.last }).to_string()) {
            (self.deps.log)("cannot write the simulators down", Some(&error.to_string()));
        }
    }
}

#[cfg(test)]
mod tests;
