//! The emulators of the sessions: booted, shown, touched, filmed and shut down.
//!
//! An emulator runs with no window of its own. Its picture is what its `screenrecord` films (video.rs), its touches go by
//! its gRPC service (control.rs), or by `adb` when it was started elsewhere and keeps that service to itself. A device
//! belongs to one session at a time; Snowkite shuts down only those it started.
//!
//! As the iOS engine (simulators::manager): all runs on the server's one thread, and after each await the device is looked
//! for again, since a stop or another start may have taken its place.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::{Rc, Weak};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use futures_util::future::{LocalBoxFuture, Shared, join_all};
use futures_util::{FutureExt, SinkExt, Stream, StreamExt};
use serde_json::{Value, json};
use shared::types::{
    AndroidSupport, FilmPhase, Num, ScreenElement, ScreenSize, SimulatorAct, SimulatorAction, SimulatorDevice, SimulatorFailure, SimulatorFailureReason, SimulatorFamily,
    SimulatorFilm, SimulatorInput, SimulatorKey, SimulatorOrientation, SimulatorPhase, SimulatorPlatform, SimulatorPointer, SimulatorState, SimulatorStep, SimulatorVideo,
    TouchType,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::sleep;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use super::Adb;
use super::control::{Control, Finger, key_event, text_event, touch_event};
use super::elements::{Named, android_elements, named, told_difference, told_named};
use super::sdk::{AndroidSdk, Avd, android_environment, android_support, control_of, find_sdk, list_avds, running_serials};
use super::video::{Record, RecordOptions, light_size};
use crate::base::environment::Environment;
use crate::base::stored_file::write_whole;
use crate::simulators::devices::{MAX_SIMULATORS, place_of_simulator, session_of_simulator, simulator_id, simulators_of};
use crate::simulators::elements::quoted;
use crate::simulators::host::Lateness;
use crate::simulators::manager::{ElementWhy, Error, Log, Picture, Quality, RunDetached};
use crate::simulators::{Ask, Ran, Run, RunOptions, Shot, Tell};

/// The udid of an emulator is its name after this.
const PREFIX: &str = "avd:";
const BOOT: Duration = Duration::from_secs(180);
const ASK: Duration = Duration::from_secs(30);
const OFF: Duration = Duration::from_secs(30);
/// a recorder that lasted this long ended by its own limit, not by a refusal
const RECORDED_MS: i64 = 5000;
/// what `screenrecord` takes at most before Android 14, in seconds
const OLD_LIMIT: u32 = 180;
const LIMITLESS_API: u32 = 34;
const POLL: Duration = Duration::from_secs(1);
const ACT: Duration = Duration::from_secs(4);
const HOLD: Duration = Duration::from_millis(60);
const SWIPE_STEP: Duration = Duration::from_millis(16);
/// how often a device shown is looked at: whether it is still on, and how it is turned
const WATCH: Duration = Duration::from_secs(2);
/// the wheel is a finger that drags: lifted once the wheel rests
const WHEEL_REST: Duration = Duration::from_millis(140);
/// how long the screen may take to be still after a touch
const SETTLE_MS: i64 = 5000;
const SETTLE_STEP: Duration = Duration::from_millis(400);
const SHARP_BITS: u32 = 8_000_000;
const LIGHT_BITS: u32 = 2_000_000;
const LIGHT_WIDTH: f64 = 540.0;
/// between two pictures for a browser that decodes no video
const PICTURE: Duration = Duration::from_millis(500);
const MAX_FILM_MS: u64 = 10 * 60_000;
const MAX_FILM_BYTES: u64 = 180 * 1024 * 1024;
const FILM_START: Duration = Duration::from_secs(10);
const FILM_STEP: Duration = Duration::from_millis(200);
const PULL: Duration = Duration::from_secs(120);
const FILM_ON_DEVICE: &str = "/data/local/tmp/snowkite-film.mp4";
/// Closes the video of a page that falls behind, which then asks for the light one.
const TOO_LATE_CODE: u16 = 4001;
/// the longest side of the picture given to the agent, where it can be made smaller
const AGENT_PICTURE: f64 = 1000.0;
const NOT_LIVE: &str = "no simulator is live in this session";
const CTRL: u32 = 113;
const PASTE: u32 = 279;
const LETTER_A: u32 = 29;
const ENTER: u32 = 66;

/// The keys by the numbers `adb` takes; the emulator takes their names.
fn key_code(key: &SimulatorKey) -> u32 {
    use SimulatorKey as K;
    match key {
        K::Enter => ENTER,
        K::Escape => 111,
        K::Backspace => 67,
        K::Delete => 112,
        K::Tab => 61,
        K::ArrowUp => 19,
        K::ArrowDown => 20,
        K::ArrowLeft => 21,
        K::ArrowRight => 22,
        K::Other(_) => 0,
    }
}

/// A button, by the name the emulator takes and the number `adb` does.
type Button = (&'static str, u32);
const HOME: Button = ("GoHome", 3);
const BACK: Button = ("GoBack", 4);
const APP_SWITCHER: Button = ("AppSwitch", 187);
const LOCK: Button = ("Power", 26);
const VOLUME_UP: Button = ("AudioVolumeUp", 24);
const VOLUME_DOWN: Button = ("AudioVolumeDown", 25);

/// An emulator started here: how to end its process, and whether it is over.
pub struct Process {
    kill: Box<dyn Fn()>,
    ended: watch::Receiver<bool>,
}

/// Told the end of what an emulator said, once it is over.
pub type Ended = Box<dyn FnOnce(String)>;
/// Starts an emulator, which lives on its own; gives how to end it.
pub type Launch = Box<dyn Fn(&str, Vec<String>, &Environment, Ended) -> Box<dyn Fn()>>;

/// Lets an emulator live apart, its last words kept to say why it would not start.
pub fn launch() -> Launch {
    Box::new(|program, args, environment, ended| {
        let mut command = Command::new(program);
        command.args(args).env_clear().envs(environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                ended(error.to_string());
                return Box::new(|| {});
            }
        };
        let pid = child.id();
        let over = Rc::new(Cell::new(false));
        let done = over.clone();
        spawn_local(async move {
            let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
            let (mut said, mut one, mut two) = (Vec::new(), [0; 4096], [0; 4096]);
            let keep = |said: &mut Vec<u8>, piece: &[u8]| {
                said.extend_from_slice(piece);
                said.drain(..said.len().saturating_sub(4000));
            };
            let status = loop {
                tokio::select! {
                    read = read_some(&mut out, &mut one) => keep(&mut said, &one[..read]),
                    read = read_some(&mut err, &mut two) => keep(&mut said, &two[..read]),
                    status = child.wait() => break status,
                }
            };
            done.set(true);
            if let Err(error) = status {
                keep(&mut said, error.to_string().as_bytes());
            }
            ended(last_words(&String::from_utf8_lossy(&said)));
        });
        Box::new(move || {
            if let Some(pid) = pid.filter(|_| !over.get()) {
                end(pid);
            }
        })
    })
}

/// What a pipe says next; once closed, it says nothing more and is never waited for again.
async fn read_some(pipe: &mut Option<impl AsyncRead + Unpin>, piece: &mut [u8]) -> usize {
    if let Some(open) = pipe
        && let Ok(read @ 1..) = open.read(piece).await
    {
        return read;
    }
    *pipe = None;
    std::future::pending().await
}

fn last_words(said: &str) -> String {
    let errors: Vec<&str> = said.lines().filter(|line| ["ERROR", "FATAL", "PANIC"].iter().any(|word| line.contains(word))).collect();
    if errors.is_empty() {
        let said = said.trim();
        said.chars().skip(said.chars().count().saturating_sub(500)).collect()
    } else {
        errors.join("\n")
    }
}

#[cfg(unix)]
fn end(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: a signal to the child just started, which nobody has waited for yet
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

#[cfg(windows)]
fn end(pid: u32) {
    crate::simulators::run_detached("taskkill.exe", &["/pid".to_owned(), pid.to_string(), "/T".to_owned(), "/F".to_owned()]);
}

/// Reaches an emulator's service, by its port and token.
pub type Connect = Box<dyn Fn(u16, &str) -> Rc<dyn Control>>;

pub struct Deps {
    /// `std::env::consts::OS`
    pub os: &'static str,
    /// the server's own environment, of which the tools get a part only
    pub env: Environment,
    pub home: PathBuf,
    /// where the devices Snowkite started are written down, to shut them down after a crash
    pub file: PathBuf,
    /// how programs run with this environment and no other
    pub programs: Box<dyn Fn(Environment) -> (Run, Shot)>,
    pub run_detached: RunDetached,
    pub launch: Launch,
    pub record: Record,
    pub connect: Connect,
    /// another engine has a device under this name: its place is taken, and one may be put beside it
    pub held: Ask<bool>,
    /// None: the device left the session
    pub on_state: Tell<Option<SimulatorState>>,
    pub on_support: Box<dyn Fn(&AndroidSupport)>,
    pub log: Log,
    pub now: Box<dyn Fn() -> i64>,
}

/// How a film ended.
type Over = Shared<LocalBoxFuture<'static, Result<(), String>>>;

struct Filming {
    folder: PathBuf,
    id: String,
    since: i64,
    /// the number of `screenrecord` on the device, once known
    pid: RefCell<String>,
    ended: Cell<bool>,
    asked: Cell<bool>,
    /// once it is kept or thrown away; Err when it was to be kept and is not whole
    over: RefCell<Option<Over>>,
}

/// Someone watches a screen, for as long as this lives: a stream cut off is dropped where it stands.
struct Viewer(Rc<Cell<usize>>);

impl Viewer {
    fn of(live: &Live) -> Self {
        live.viewers.set(live.viewers.get() + 1);
        Self(live.viewers.clone())
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

struct Wheel {
    at: (f64, f64),
    rest: AbortHandle,
}

type Job = LocalBoxFuture<'static, ()>;

/// A device a session has.
struct Live {
    state: RefCell<SimulatorState>,
    /// its screen as it was made, and how many quarters what it shows is turned from there
    natural: Cell<(f64, f64)>,
    quarters: Cell<usize>,
    api: u32,
    avd: String,
    serial: RefCell<String>,
    process: RefCell<Option<Rc<Process>>>,
    /// it was not among those that run, the last time they were looked at
    missed: Cell<bool>,
    control: RefCell<Option<Rc<dyn Control>>>,
    /// true once the device left: what watches it stops
    gone: watch::Sender<bool>,
    /// counts the turns of the screen, at which the videos start again: their size is given once
    turned: watch::Sender<u64>,
    viewers: Rc<Cell<usize>>,
    /// one thing at a time in a device, in the order asked
    queue: mpsc::UnboundedSender<Job>,
    acting: RefCell<Option<AbortHandle>>,
    film: RefCell<Option<Rc<Filming>>>,
    /// the folder of the last film
    video: RefCell<Option<PathBuf>>,
    names: RefCell<(Vec<Named>, u32)>,
    /// where the finger of the wheel is, while it drags
    wheel: RefCell<Option<Wheel>>,
    /// the last place of a finger that moves, for `adb`, which takes them one by one
    moving: RefCell<Option<(i64, i64)>>,
}

impl Live {
    fn udid(&self) -> String {
        self.state.borrow().udid.clone()
    }

    fn phase(&self) -> SimulatorPhase {
        self.state.borrow().phase.clone()
    }

    fn serial(&self) -> String {
        self.serial.borrow().clone()
    }
}

#[derive(Default)]
struct Saved {
    owned: Vec<String>,
    last: Option<String>,
}

fn read_saved(file: &Path) -> Saved {
    let Some(saved) = fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) else { return Saved::default() };
    let owned = saved["owned"].as_array().into_iter().flatten().filter_map(|each| each.as_str().filter(|avd| !avd.is_empty()).map(str::to_owned)).collect();
    Saved { owned, last: saved["last"].as_str().filter(|last| !last.is_empty()).map(str::to_owned) }
}

type Off = Shared<LocalBoxFuture<'static, ()>>;

pub struct Emulators {
    deps: Deps,
    me: Weak<Emulators>,
    live: RefCell<BTreeMap<String, Rc<Live>>>,
    /// what each session was last asked, a start or a stop: an older start still under way gives up
    turns: RefCell<HashMap<String, u64>>,
    stops: RefCell<HashMap<String, u64>>,
    joining: RefCell<HashSet<String>>,
    /// by emulator, those going down, which `adb` still lists
    going_off: RefCell<HashMap<String, (u64, Off)>>,
    sdk: RefCell<Option<(AndroidSdk, Environment, Run, Shot)>>,
    supported: RefCell<AndroidSupport>,
    saved: RefCell<Saved>,
    numbers: Cell<u64>,
    /// where the films are, emptied at each start
    films: PathBuf,
    watching: RefCell<Option<AbortHandle>>,
}

enum Boot {
    /// the session has something else by now
    CalledOff,
    Failed(SimulatorFailureReason, String),
}

impl Emulators {
    pub fn new(deps: Deps) -> Rc<Self> {
        let mut films = deps.file.with_extension("").into_os_string();
        films.push("-films");
        let saved = read_saved(&deps.file);
        Rc::new_cyclic(|me| Self {
            saved: RefCell::new(saved),
            films: films.into(),
            deps,
            me: me.clone(),
            live: RefCell::default(),
            turns: RefCell::default(),
            stops: RefCell::default(),
            joining: RefCell::default(),
            going_off: RefCell::default(),
            sdk: RefCell::default(),
            supported: RefCell::new(AndroidSupport::NoSdk),
            numbers: Cell::default(),
            watching: RefCell::default(),
        })
    }

    pub fn support(&self) -> AndroidSupport {
        self.supported.borrow().clone()
    }

    pub fn has(&self, id: &str) -> bool {
        self.live.borrow().contains_key(id)
    }

    pub fn states(&self) -> Vec<(String, SimulatorState)> {
        self.live.borrow().iter().map(|(id, live)| (id.clone(), live.state.borrow().clone())).collect()
    }

    pub fn state(&self, id: &str) -> Option<SimulatorState> {
        self.get(id).map(|live| live.state.borrow().clone())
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

    fn is_current(&self, id: &str, live: &Rc<Live>) -> bool {
        self.live.borrow().get(id).is_some_and(|own| Rc::ptr_eq(own, live))
    }

    /// Looks for the SDK, then shuts down what a Snowkite that crashed left on. `adb` is only asked when there was one: it
    /// would start its own server.
    pub async fn init(&self) {
        self.check();
        let _ = fs::remove_dir_all(&self.films);
        let owned = self.saved.borrow().owned.clone();
        self.save(|saved| saved.owned.clear());
        if owned.is_empty() || self.support() != AndroidSupport::Ready {
            return;
        }
        for (serial, avd) in self.running().await.unwrap_or_default() {
            if owned.contains(&avd) {
                self.adb(&serial, &["emu", "kill"], ASK).await;
            }
        }
    }

    pub fn check(&self) -> AndroidSupport {
        let sdk = find_sdk(&self.deps.env, self.deps.os, &self.deps.home);
        let support = android_support(sdk.as_ref());
        let found = sdk.map(|sdk| {
            let environment = android_environment(&self.deps.env, Some(&sdk));
            let (run, shot) = (self.deps.programs)(environment.clone());
            (sdk, environment, run, shot)
        });
        *self.sdk.borrow_mut() = found;
        if support != self.support() {
            *self.supported.borrow_mut() = support.clone();
            (self.deps.on_support)(&support);
        }
        support
    }

    fn sdk(&self) -> Option<AndroidSdk> {
        self.sdk.borrow().as_ref().map(|(sdk, ..)| sdk.clone())
    }

    fn environment(&self) -> Environment {
        self.sdk.borrow().as_ref().map(|(_, environment, ..)| environment.clone()).unwrap_or_default()
    }

    fn avds(&self) -> Vec<Avd> {
        self.sdk().map(|sdk| list_avds(&sdk)).unwrap_or_default()
    }

    /// Asks `adb`.
    async fn tool(&self, args: Vec<String>, timeout: Duration) -> Ran {
        let asked = self.sdk.borrow().as_ref().map(|(sdk, _, run, _)| (sdk.adb.to_string_lossy().into_owned(), run.clone()));
        match asked {
            Some((adb, run)) => run(&adb, &args, RunOptions { timeout: Some(timeout), ..RunOptions::default() }).await,
            None => Ran { code: 1, stdout: String::new(), stderr: "no Android SDK".to_owned() },
        }
    }

    /// Asks `adb` about one device.
    async fn adb(&self, serial: &str, args: &[&str], timeout: Duration) -> Ran {
        let args = ["-s", serial].into_iter().chain(args.iter().copied()).map(str::to_owned).collect();
        self.tool(args, timeout).await
    }

    async fn ask(&self, live: &Live, args: &[&str]) -> Ran {
        self.adb(&live.serial(), args, ASK).await
    }

    /// The emulators on, by serial and name: those started elsewhere too.
    async fn running(&self) -> Result<Vec<(String, String)>, String> {
        if self.sdk().is_none() {
            return Ok(Vec::new());
        }
        let said = self.tool(vec!["devices".to_owned()], ASK).await;
        if said.code != 0 {
            return Err(if said.stderr.is_empty() { "adb does not answer".to_owned() } else { said.stderr });
        }
        let ready = running_serials(&said.stdout).into_iter().filter(|(_, ready)| *ready);
        let named = join_all(ready.map(async |(serial, _)| {
            let name = self.adb(&serial, &["emu", "avd", "name"], ASK).await.stdout;
            (serial, name.lines().next().unwrap_or_default().trim().to_owned())
        }))
        .await;
        Ok(named.into_iter().filter(|(_, avd)| !avd.is_empty()).collect())
    }

    pub async fn devices(&self) -> Result<Vec<SimulatorDevice>, Error> {
        if self.check() != AndroidSupport::Ready {
            return Ok(Vec::new());
        }
        let on: HashSet<String> = self.running().await.unwrap_or_default().into_iter().map(|(_, avd)| avd).collect();
        let holders: HashMap<String, String> = self.entries().into_iter().map(|(id, live)| (live.avd.clone(), session_of_simulator(&id).to_owned())).collect();
        let going_off = self.going_off.borrow();
        let last = self.saved.borrow().last.clone();
        Ok(self
            .avds()
            .into_iter()
            .map(|avd| SimulatorDevice {
                udid: format!("{PREFIX}{}", avd.id),
                platform: Some(SimulatorPlatform::Android),
                family: if avd.tablet { SimulatorFamily::Ipad } else { SimulatorFamily::Iphone },
                booted: on.contains(&avd.id) && !going_off.contains_key(&avd.id),
                session_id: holders.get(&avd.id).cloned(),
                last: last.as_ref() == Some(&avd.id),
                broken: (!avd.whole).then_some(avd.image),
                name: avd.name,
                version: avd.version,
            })
            .collect())
    }

    /// The user's buttons, but the list of devices and the elements, answered apart.
    pub async fn act(&self, id: &str, action: SimulatorAction) -> Result<(), Error> {
        use SimulatorAction as A;
        let button = match action {
            A::Start { udid, beside: true } => return self.start_beside(id, &udid).await.map(drop),
            A::Start { udid, .. } => return self.start(id, &udid).await,
            A::Copy { .. } => return Err("an emulator is copied in Android Studio".into()),
            A::Fold { .. } => return Err("this device does not fold".into()),
            A::Stop => {
                self.stop(id).await;
                return Ok(());
            }
            A::Rotate { to } => return self.rotate(id, to).await,
            A::Check => {
                self.check();
                return Ok(());
            }
            A::Devices | A::Elements | A::Point { .. } => return Ok(()),
            A::Film => return self.start_film(id).await,
            A::Cut => return self.cut_film(id).await,
            A::DropVideo => {
                self.drop_video(id);
                return Ok(());
            }
            A::Home => HOME,
            A::Back => BACK,
            A::Lock => LOCK,
            A::AppSwitcher => APP_SWITCHER,
            A::VolumeUp => VOLUME_UP,
            A::VolumeDown => VOLUME_DOWN,
        };
        self.press(&self.shown(id)?, button);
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

    fn holds(&self, id: &str) -> bool {
        self.has(id) || (self.deps.held)(id)
    }

    /// As the iOS engine's: resolves once the device is live or has failed, or once a later start or stop of the session
    /// took its place.
    pub async fn start(&self, id: &str, udid: &str) -> Result<(), Error> {
        self.begin(id, udid, false).await
    }

    /// `blank`: its data wiped first.
    async fn begin(&self, id: &str, udid: &str, blank: bool) -> Result<(), Error> {
        if self.check() != AndroidSupport::Ready {
            return Err(format!("no emulator here: {}", self.support().as_str()).into());
        }
        let session = session_of_simulator(id);
        let place = place_of_simulator(id).filter(|place| *place < MAX_SIMULATORS).ok_or("unknown device")?;
        if place > 0 && !self.holds(session) {
            return Err("this session has no device to put another one beside".into());
        }
        let turn = self.next_turn(id);
        let name = udid.strip_prefix(PREFIX).unwrap_or_default();
        let avd = self.avds().into_iter().find(|each| each.id == name).ok_or("unknown device")?;
        let running = self.running().await?;
        if self.turn(id) != turn {
            return Ok(());
        }
        let holder = self.entries().into_iter().find(|(_, live)| live.avd == avd.id).map(|(holder, _)| holder);
        if let Some(holder) = holder.filter(|holder| holder != id) {
            let beside = session_of_simulator(&holder) == session;
            return Err(if beside { "this device is already beside" } else { "this device is used by another session" }.into());
        }
        let before = self.get(id);
        let again = before.as_ref().is_some_and(|before| before.avd == avd.id);
        if again && before.as_ref().is_some_and(|before| before.phase() != SimulatorPhase::Failed) {
            return Ok(());
        }
        let going_off = self.going_off.borrow().get(&avd.id).map(|(_, off)| off.clone());
        let found = running.into_iter().find(|(_, each)| going_off.is_none() && *each == avd.id).map(|(serial, _)| serial);
        let owned = (again && before.as_ref().is_some_and(|before| before.state.borrow().owned)) || found.is_none();
        if let Some(before) = before {
            self.release(id, &before, again);
        }

        let live = self.made(udid, &avd, found.clone(), owned);
        self.live.borrow_mut().insert(id.to_owned(), live.clone());
        self.save(|saved| {
            if place == 0 {
                saved.last = Some(avd.id.clone());
            }
            if owned {
                saved.owned.retain(|own| *own != avd.id);
                saved.owned.push(avd.id.clone());
            }
        });
        self.tell(id, &live);
        if !avd.whole {
            self.fail(id, &live, SimulatorFailureReason::Boot, &format!("system image missing: {}", avd.image));
            return Ok(());
        }
        if let Err(Boot::Failed(reason, detail)) = self.bring_up(id, &live, &avd, found.is_none().then_some(going_off), blank).await
            && self.is_current(id, &live)
        {
            self.fail(id, &live, reason, &detail);
        }
        Ok(())
    }

    fn made(&self, udid: &str, avd: &Avd, found: Option<String>, owned: bool) -> Rc<Live> {
        let (queue, mut jobs) = mpsc::unbounded_channel::<Job>();
        // ends once the device is dropped, its queue with it
        spawn_local(async move {
            while let Some(job) = jobs.recv().await {
                job.await;
            }
        });
        Rc::new(Live {
            state: RefCell::new(SimulatorState {
                udid: udid.to_owned(),
                name: avd.name.clone(),
                version: avd.version.clone(),
                platform: Some(SimulatorPlatform::Android),
                family: if avd.tablet { SimulatorFamily::Ipad } else { SimulatorFamily::Iphone },
                phase: SimulatorPhase::Starting,
                step: if found.is_some() { SimulatorStep::Picture } else { SimulatorStep::Boot },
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
            natural: Cell::new((1.0, 1.0)),
            quarters: Cell::new(0),
            api: avd.api,
            avd: avd.id.clone(),
            serial: RefCell::new(found.unwrap_or_default()),
            process: RefCell::default(),
            missed: Cell::default(),
            control: RefCell::default(),
            gone: watch::Sender::new(false),
            turned: watch::Sender::new(0),
            viewers: Rc::default(),
            queue,
            acting: RefCell::default(),
            film: RefCell::default(),
            video: RefCell::default(),
            names: RefCell::default(),
            wheel: RefCell::default(),
            moving: RefCell::default(),
        })
    }

    /// `off`: None when it is on already, else the shutdown of this emulator to wait for before it is started again.
    async fn bring_up(&self, id: &str, live: &Rc<Live>, avd: &Avd, off: Option<Option<Off>>, blank: bool) -> Result<(), Boot> {
        let current = || self.is_current(id, live).then_some(()).ok_or(Boot::CalledOff);
        if let Some(going_off) = off {
            if let Some(going_off) = going_off {
                going_off.await;
            }
            current()?;
            self.boot(id, live, avd, blank).await?;
        }
        current()?;
        self.change(id, live, |state| state.step = SimulatorStep::Picture);
        let serial = live.serial();
        let reach = self.sdk().and_then(|sdk| control_of(&sdk, &serial));
        *live.control.borrow_mut() = reach.map(|(port, token)| (self.deps.connect)(port, &token));
        let shown = self.screen(live).await;
        current()?;
        let (size, orientation) = shown.ok_or_else(|| Boot::Failed(SimulatorFailureReason::Picture, "no picture of the emulator".to_owned()))?;
        self.change(id, live, |state| {
            state.phase = SimulatorPhase::Live;
            state.size = Some(size);
            state.orientation = orientation;
        });
        self.watch_devices();
        Ok(())
    }

    /// Starts an emulator and waits for its home screen.
    async fn boot(&self, id: &str, live: &Rc<Live>, avd: &Avd, blank: bool) -> Result<(), Boot> {
        let over: Rc<RefCell<Option<String>>> = Rc::default();
        let (ends, ended) = watch::channel(false);
        // no sound: with it, macOS asks the user for their microphone
        let mut args = ["-avd", &avd.id, "-no-window", "-no-audio", "-no-boot-anim", "-no-snapshot-save", "-grpc-use-token"].map(str::to_owned).to_vec();
        if blank {
            args.push("-wipe-data".to_owned());
        }
        let program = self.sdk().map(|sdk| sdk.emulator.to_string_lossy().into_owned()).unwrap_or_default();
        let said = over.clone();
        let kill = (self.deps.launch)(
            &program,
            args,
            &self.environment(),
            Box::new(move |words| {
                *said.borrow_mut() = Some(words);
                ends.send_replace(true);
            }),
        );
        *live.process.borrow_mut() = Some(Rc::new(Process { kill, ended }));
        let deadline = self.now() + BOOT.as_millis() as i64;
        while self.is_current(id, live) {
            if let Some(words) = over.borrow().clone() {
                return Err(Boot::Failed(SimulatorFailureReason::Boot, words));
            }
            if self.now() > deadline {
                return Err(Boot::Failed(SimulatorFailureReason::Timeout, format!("emulator: {} s", BOOT.as_secs())));
            }
            let found = self.running().await.unwrap_or_default().into_iter().find(|(_, each)| *each == avd.id).map(|(serial, _)| serial);
            if let Some(serial) = found {
                live.serial.borrow_mut().clone_from(&serial);
                if self.adb(&serial, &["shell", "getprop", "sys.boot_completed"], ASK).await.stdout.trim() == "1" {
                    return Ok(());
                }
            }
            sleep(POLL).await;
        }
        Err(Boot::CalledOff)
    }

    /// The session's live device, started if it has none: the last one used, else a phone that is off. Err: why it cannot.
    pub async fn ensure(&self, id: &str) -> Result<String, Error> {
        let shown = self.state(id);
        if shown.as_ref().is_none_or(|state| state.phase != SimulatorPhase::Live) {
            let stops = self.stops.borrow().get(id).copied();
            let free: Vec<SimulatorDevice> = self
                .devices()
                .await?
                .into_iter()
                .filter(|device| device.broken.is_none() && !device.booted && device.session_id.as_deref().is_none_or(|holder| holder == id))
                .collect();
            let picked = || free.iter().find(|each| each.last).or_else(|| free.iter().find(|each| each.family == SimulatorFamily::Iphone)).or(free.first());
            let udid = shown.map(|state| state.udid).or_else(|| picked().map(|device| device.udid.clone()));
            if self.stops.borrow().get(id).copied() != stops {
                return Err("the emulator was stopped".into());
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
                    .unwrap_or_else(|| "the emulator was stopped".to_owned())
                    .into())
            }
        }
    }

    /// Has a device under this name, or is about to.
    pub fn holding(&self, id: &str) -> bool {
        self.has(id) || self.joining.borrow().contains(id)
    }

    /// A device put beside a session's own, in the first place free; None when there is none. Says which one it is.
    pub async fn start_beside(&self, id: &str, udid: &str) -> Result<Option<String>, Error> {
        let owner = session_of_simulator(id);
        let free = (1..MAX_SIMULATORS).map(|place| simulator_id(owner, place)).find(|each| !self.holds(each) && !self.joining.borrow().contains(each));
        let Some(free) = free.filter(|_| self.holds(owner)) else { return Ok(None) };
        self.joining.borrow_mut().insert(free.clone());
        let started = self.start(&free, udid).await;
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

    pub async fn stop_all(&self, session_id: &str) {
        let known: Vec<String> = self.live.borrow().keys().chain(self.turns.borrow().keys()).cloned().collect();
        let mut ids: HashSet<String> = simulators_of(known.iter(), session_id).into_iter().collect();
        ids.insert(session_id.to_owned());
        join_all(ids.iter().map(|id| self.stop_one(id, false))).await;
    }

    pub async fn stop(&self, id: &str) {
        if place_of_simulator(id) == Some(0) {
            self.stop_all(id).await;
        } else {
            self.stop_one(id, false).await;
        }
    }

    /// The device leaves at once; what it answers ends once it is down. `quietly`: another device takes its place at
    /// once, whose state says so.
    pub fn stop_one(&self, id: &str, quietly: bool) -> Off {
        self.next_turn(id);
        *self.stops.borrow_mut().entry(id.to_owned()).or_default() += 1;
        let Some(live) = self.get(id) else { return futures_util::future::ready(()).boxed_local().shared() };
        self.release(id, &live, false);
        if !quietly {
            (self.deps.on_state)(id, None);
        }
        if self.live.borrow().is_empty() {
            self.stop_watching();
        }
        let going_off = self.going_off.borrow().get(&live.avd).map(|(_, off)| off.clone());
        going_off.unwrap_or_else(|| futures_util::future::ready(()).boxed_local().shared())
    }

    /// The device made blank, then started again; only one Snowkite started.
    pub async fn erase(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        if !live.state.borrow().owned {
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
        self.turn_off(&live).await;
        if !self.is_current(id, &live) {
            return Ok(());
        }
        live.state.borrow_mut().phase = SimulatorPhase::Failed;
        let udid = live.udid();
        self.begin(id, &udid, true).await
    }

    /// At once, without waiting: the session no longer has the device, which starts going down if it was ours (`keep_on`:
    /// it is shown again).
    fn release(&self, id: &str, live: &Rc<Live>, keep_on: bool) {
        self.live.borrow_mut().remove(id);
        self.close(live);
        if live.state.borrow().owned && !keep_on {
            drop(self.turn_off(live));
        }
    }

    /// Down, and gone from `adb`'s list: started again before that, it would be refused.
    fn turn_off(&self, live: &Live) -> Off {
        let number = self.number();
        let (emulators, avd, serial, process) = (self.rc(), live.avd.clone(), live.serial(), live.process.borrow().clone());
        let device = avd.clone();
        let off = spawn_local(async move {
            if let Err(why) = emulators.down(&device, &serial, process.as_deref()).await {
                (emulators.deps.log)("cannot shut an emulator down", Some(&why));
            }
            if emulators.going_off.borrow().get(&device).is_none_or(|(own, _)| *own != number) {
                return;
            }
            emulators.going_off.borrow_mut().remove(&device);
            if !emulators.entries().iter().any(|(_, each)| each.avd == device) {
                emulators.save(|saved| saved.owned.retain(|own| *own != device));
            }
        });
        let off: Off = async move { drop(off.await) }.boxed_local().shared();
        self.going_off.borrow_mut().insert(avd, (number, off.clone()));
        off
    }

    async fn down(&self, avd: &str, serial: &str, process: Option<&Process>) -> Result<(), String> {
        if serial.is_empty() {
            if let Some(process) = process {
                (process.kill)();
            }
        } else if self.running().await?.iter().any(|(each, name)| each == serial && name == avd) {
            self.adb(serial, &["emu", "kill"], ASK).await;
        }
        if let Some(process) = process {
            let mut ended = process.ended.clone();
            let _ = tokio::time::timeout(OFF, ended.wait_for(|over| *over)).await;
        }
        for _ in 0..OFF.as_millis() / 500 {
            if !self.running().await?.iter().any(|(_, each)| each == avd) {
                break;
            }
            sleep(Duration::from_millis(500)).await;
        }
        Ok(())
    }

    /// Snowkite stops: the devices it started go down on their own, without making it wait.
    pub fn shutdown(&self) {
        self.stop_watching();
        // one still starting may outlive its process: the next Snowkite looks for it
        let starting: Vec<String> =
            self.entries().into_iter().filter(|(_, live)| live.state.borrow().owned && live.serial().is_empty()).map(|(_, live)| live.avd.clone()).collect();
        self.save(|saved| saved.owned = starting);
        for (_, live) in self.entries() {
            self.close(&live);
            if !live.state.borrow().owned {
                continue;
            }
            let serial = live.serial();
            if serial.is_empty() {
                if let Some(process) = live.process.borrow().as_ref() {
                    (process.kill)();
                }
            } else if let Some(sdk) = self.sdk() {
                (self.deps.run_detached)(&sdk.adb.to_string_lossy(), &["-s".to_owned(), serial, "emu".to_owned(), "kill".to_owned()]);
            }
        }
        self.live.borrow_mut().clear();
        let _ = fs::remove_dir_all(&self.films);
    }

    /// The live screen, filmed for this page alone, in the size and weight it asks for; again from now when it falls behind,
    /// and closed when the screen turns, for the page to ask again.
    pub async fn stream<S: AsyncRead + AsyncWrite + Unpin>(&self, id: &str, mut socket: WebSocketStream<S>, quality: Quality) {
        let live = self.get(id).filter(|live| live.phase() == SimulatorPhase::Live);
        let (Some(live), Some(sdk)) = (live, self.sdk()) else {
            let _ = socket.close(None).await;
            return;
        };
        let light = quality == Quality::Light;
        let (mut gone, mut turned) = (live.gone.subscribe(), live.turned.subscribe());
        let (mut to_page, mut from_page) = socket.split();
        let watching = Viewer::of(&live);
        let mut late = Lateness::default();
        let mut too_late = false;
        let watched = async {
            loop {
                let since = self.now();
                let size = live.state.borrow().size.as_ref().filter(|_| light).map(|size| light_size(size.width.0, size.height.0, LIGHT_WIDTH));
                let mut recording = (self.deps.record)(RecordOptions {
                    adb: sdk.adb.clone(),
                    env: self.environment(),
                    serial: live.serial(),
                    size,
                    bit_rate: if light { LIGHT_BITS } else { SHARP_BITS },
                    limit: if live.api >= LIMITLESS_API { 0 } else { OLD_LIMIT },
                });
                let mut behind = false;
                while let Some(frame) = recording.frames.recv().await {
                    if !behind && recording.behind.get() {
                        behind = true;
                        late.stopped(self.now());
                    }
                    if to_page.send(Message::Binary(frame.into())).await.is_err() {
                        return;
                    }
                }
                if recording.behind.get() {
                    if !behind {
                        late.stopped(self.now());
                    }
                    if late.resumed(self.now()) && quality == Quality::Auto {
                        too_late = true;
                        return;
                    }
                } else if self.now() - since <= RECORDED_MS || !self.is_current(id, &live) {
                    return;
                }
            }
        };
        let left = async { while from_page.next().await.is_some_and(|said| said.is_ok_and(|said| !said.is_close())) {} };
        tokio::select! {
            () = watched => {}
            () = left => {}
            _ = gone.wait_for(|gone| *gone) => {}
            _ = turned.changed() => {}
        }
        drop(watching);
        let frame = too_late.then(|| CloseFrame { code: CloseCode::from(TOO_LATE_CODE), reason: "".into() });
        // a page that takes nothing any more is not waited for
        let _ = tokio::time::timeout(PICTURE, to_page.send(Message::Close(frame))).await;
    }

    /// The same as pictures, one after the other, for a browser that decodes no video: their type, and the pictures until
    /// the device leaves. Ok(None): no live device.
    pub async fn watch(&self, id: &str) -> Result<Option<(String, LocalBoxFuture<'static, ()>, std::pin::Pin<Box<dyn Stream<Item = Bytes>>>)>, Error> {
        let Some(live) = self.get(id).filter(|live| live.phase() == SimulatorPhase::Live) else { return Ok(None) };
        let mut gone = live.gone.subscribe();
        let left = async move { drop(gone.wait_for(|gone| *gone).await) }.boxed_local();
        let emulators = self.rc();
        let watching = Viewer::of(&live);
        let pictures = futures_util::stream::unfold((emulators, live, watching, Vec::new()), async |(emulators, live, watching, before)| {
            loop {
                let picture = emulators.picture(&live).await.ok()?;
                if picture != before {
                    let head = format!("--frame\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n", picture.len());
                    let piece = Bytes::from([head.as_bytes(), &picture, b"\r\n"].concat());
                    return Some((piece, (emulators, live, watching, picture)));
                }
                sleep(PICTURE).await;
            }
        });
        Ok(Some(("multipart/x-mixed-replace; boundary=frame".to_owned(), left, Box::pin(pictures))))
    }

    /// What the user does over the picture.
    pub async fn input(&self, id: &str, input: SimulatorInput) -> Result<(), Error> {
        let live = self.shown(id)?;
        match input {
            SimulatorInput::Touch { r#type, x, y } => self.fingers(&live, &[(x.0, y.0)], &r#type),
            SimulatorInput::Pinch { r#type, x, y } => self.fingers(&live, &[(x.0, y.0), (1.0 - x.0, 1.0 - y.0)], &r#type),
            SimulatorInput::Wheel { x, y, dx, dy } => self.wheel(&live, (x.0, y.0), (dx.0, dy.0)),
            SimulatorInput::Key { key } => self.key(&live, key.as_str(), key_code(&key)),
            SimulatorInput::Shortcut { letter } => {
                if let Some(letter) = letter.bytes().next().filter(u8::is_ascii_lowercase) {
                    let code = LETTER_A + u32::from(letter - b'a');
                    self.later(&live, &["shell", "input", "keycombination", &CTRL.to_string(), &code.to_string()]).await?;
                }
            }
            SimulatorInput::Text { text } => self.type_text(&live, text).await?,
        }
        Ok(())
    }

    /// Turned as a hand would: an app that keeps to one side stays as it is.
    pub async fn rotate(&self, id: &str, to: Option<SimulatorOrientation>) -> Result<(), Error> {
        let live = self.shown(id)?;
        let (portrait, landscape) = (SimulatorOrientation::Portrait, SimulatorOrientation::LandscapeLeft);
        let orientation = to.unwrap_or_else(|| if live.state.borrow().orientation == portrait { landscape.clone() } else { portrait.clone() });
        let (width, height) = live.natural.get();
        let quarter = orientation != if width <= height { portrait } else { landscape };
        let control = live.control.borrow().clone();
        match control {
            Some(control) => control.turn(if quarter { 90.0 } else { 0.0 }).await?,
            None => {
                self.ask(&live, &["shell", "settings", "put", "system", "accelerometer_rotation", "0"]).await;
                self.ask(&live, &["shell", "settings", "put", "system", "user_rotation", if quarter { "1" } else { "0" }]).await;
            }
        }
        for _ in 0..7 {
            if !self.is_current(id, &live) || live.state.borrow().orientation == orientation {
                break;
            }
            sleep(Duration::from_millis(300)).await;
            self.follow(id, &live).await;
        }
        Ok(())
    }

    /// The agent's touch, held `held`, its pointer shown to the user.
    pub async fn touch(&self, id: &str, x: f64, y: f64, held: Duration) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Touch, Some((x, y)))?;
        let (emulators, device) = (self.rc(), live.clone());
        self.next(&live, async move {
            emulators.fingers(&device, &[(x, y)], &TouchType::Begin);
            sleep(held).await;
            emulators.fingers(&device, &[(x, y)], &TouchType::End);
        })
        .await?;
        // what went by `adb` is queued after: waited for too
        self.next(&live, async {}).await
    }

    pub async fn swipe(&self, id: &str, from: (f64, f64), to: (f64, f64), over: Duration) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Swipe, Some(from))?;
        let (emulators, device) = (self.rc(), live.clone());
        self.next(&live, async move {
            let steps = (over.as_millis() as f64 / SWIPE_STEP.as_millis() as f64).round().max(2.0);
            emulators.fingers(&device, &[from], &TouchType::Begin);
            for step in 1..=steps as u32 {
                sleep(SWIPE_STEP).await;
                let done = f64::from(step) / steps;
                let kind = if f64::from(step) == steps { TouchType::End } else { TouchType::Move };
                emulators.fingers(&device, &[(from.0 + (to.0 - from.0) * done, from.1 + (to.1 - from.1) * done)], &kind);
            }
        })
        .await?;
        self.next(&live, async {}).await?;
        self.acting(id, SimulatorAct::Swipe, Some(to))?;
        Ok(())
    }

    pub async fn write(&self, id: &str, text: &str) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Type, None)?;
        self.type_text(&live, text.to_owned()).await
    }

    /// Home, as the agent.
    pub fn agent_home(&self, id: &str) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Home, None)?;
        self.press(&live, HOME);
        Ok(())
    }

    /// Back, as the agent.
    pub fn agent_back(&self, id: &str) -> Result<(), Error> {
        let live = self.acting(id, SimulatorAct::Back, None)?;
        self.press(&live, BACK);
        Ok(())
    }

    /// Rotate, as the agent.
    pub async fn agent_rotate(&self, id: &str) -> Result<(), Error> {
        self.acting(id, SimulatorAct::Rotate, None)?;
        self.rotate(id, None).await
    }

    /// The screen as shown, in full (a PNG), for the user's message.
    pub async fn capture(&self, id: &str) -> Result<Vec<u8>, Error> {
        let live = self.shown(id)?;
        self.picture(&live).await
    }

    /// The screen as shown, for the agent, whose touches are then given in its pixels: made smaller where macOS can.
    pub async fn look(&self, id: &str) -> Result<Picture, Error> {
        let live = self.acting(id, SimulatorAct::Screenshot, None)?;
        self.follow(id, &live).await;
        let whole = self.picture(&live).await?;
        let (width, height) = self.agent_size(id)?;
        if self.deps.os != "macos" {
            return Ok(Picture { data: STANDARD.encode(whole), media_type: "image/png", width, height });
        }
        let folder = tempfile::Builder::new().prefix("snowkite-emulator-").tempdir().map_err(|error| error.to_string())?;
        let shot = folder.path().join("screen.png");
        let made = folder.path().join("shown.jpg");
        fs::write(&shot, &whole).map_err(|error| error.to_string())?;
        let side = width.max(height).to_string();
        let args: Vec<String> =
            ["-Z", &side, "-s", "format", "jpeg", "-s", "formatOptions", "80", &shot.to_string_lossy(), "--out", &made.to_string_lossy()].map(str::to_owned).to_vec();
        let run = (self.deps.programs)(self.environment()).0;
        let converted = run("/usr/bin/sips", &args, RunOptions::default()).await;
        if converted.code != 0 {
            return Err(if converted.stderr.is_empty() { "no picture".into() } else { converted.stderr.into() });
        }
        let data = fs::read(&made).map_err(|error| error.to_string())?;
        Ok(Picture { data: STANDARD.encode(data), media_type: "image/jpeg", width, height })
    }

    /// The size of the picture the agent sees: whole where nothing here makes it smaller.
    pub fn agent_size(&self, id: &str) -> Result<(u32, u32), Error> {
        let live = self.shown(id)?;
        let state = live.state.borrow();
        let size = state.size.as_ref().ok_or(NOT_LIVE)?;
        let scale = if self.deps.os == "macos" { (AGENT_PICTURE / size.height.0).min(1.0) } else { 1.0 };
        let (width, height) = ((size.width.0 * scale).round() as u32, (size.height.0 * scale).round() as u32);
        Ok(if state.orientation == SimulatorOrientation::Portrait { (width, height) } else { (height, width) })
    }

    pub async fn elements(&self, id: &str) -> Result<(String, Option<Vec<ScreenElement>>), Error> {
        let live = self.shown(id)?;
        self.follow(id, &live).await;
        let udid = live.udid();
        Ok((udid, self.on_screen(&live).await))
    }

    pub async fn list_elements(&self, id: &str) -> Result<String, Error> {
        let live = self.acting(id, SimulatorAct::Elements, None)?;
        self.follow(id, &live).await;
        Ok(self.name(&live).await?.iter().map(told_named).collect::<Vec<_>>().join("\n"))
    }

    /// As the iOS engine's: touched where it is now, then what that changed.
    pub async fn touch_element(&self, id: &str, element: &str, long: bool) -> Result<String, Error> {
        let live = self.acting(id, SimulatorAct::Touch, None)?;
        self.follow(id, &live).await;
        let target = self.name(&live).await?.into_iter().find(|each| each.name == element).map(|each| each.element).ok_or(Error::Element(ElementWhy::Gone))?;
        let held = if long { Duration::from_millis(800) } else { HOLD };
        self.touch(id, target.x.0 + target.width.0 / 2.0, target.y.0 + target.height.0 / 2.0, held).await?;
        let changed = self.settle(id).await?;
        Ok(format!("touched {} {}\n{changed}", target.r#type, quoted(&Value::String(target.label))))
    }

    /// Waits until the screen stops moving; what changed since the agent last looked.
    pub async fn settle(&self, id: &str) -> Result<String, Error> {
        let live = self.acting(id, SimulatorAct::Wait, None)?;
        let before = live.names.borrow().0.clone();
        let deadline = self.now() + SETTLE_MS;
        let mut last = self.on_screen(&live).await;
        let mut still = false;
        while !still && self.now() < deadline {
            sleep(SETTLE_STEP).await;
            let next = self.on_screen(&live).await;
            still = next == last && next.is_some();
            last = next;
        }
        let Some(elements) = last else { return Ok("screen: nothing told yet".to_owned()) };
        let count = live.names.borrow().1;
        let (all, count) = named(elements, &before, count);
        let changed = told_difference(&before, &all, still);
        *live.names.borrow_mut() = (all, count);
        Ok(changed)
    }

    async fn name(&self, live: &Live) -> Result<Vec<Named>, Error> {
        let elements = self.on_screen(live).await.ok_or(Error::Element(ElementWhy::None))?;
        let mut names = live.names.borrow_mut();
        let (all, count) = named(elements, &names.0, names.1);
        *names = (all.clone(), count);
        Ok(all)
    }

    /// What is on the screen; None while Android does not tell (an animation without end, a screen locked).
    async fn on_screen(&self, live: &Live) -> Option<Vec<ScreenElement>> {
        let dump = self.ask(live, &["exec-out", "uiautomator", "dump", "/dev/tty"]).await;
        let (width, height) = shown_size(&live.state.borrow())?;
        android_elements(&dump.stdout, width, height)
    }

    /// Where the last film is, for the page to play.
    pub fn film(&self, id: &str) -> Option<PathBuf> {
        self.get(id)?.video.borrow().as_ref().map(|folder| folder.join("film.mp4"))
    }

    async fn start_film(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        if live.film.borrow().is_some() {
            return Ok(());
        }
        self.drop_video(id);
        fs::create_dir_all(&self.films).map_err(|error| error.to_string())?;
        let folder = tempfile::Builder::new().prefix("film-").tempdir_in(&self.films).map_err(|error| error.to_string())?.keep();
        let film = Rc::new(Filming {
            folder,
            id: format!("{}-{}", self.now(), self.number()),
            since: self.now(),
            pid: RefCell::default(),
            ended: Cell::default(),
            asked: Cell::default(),
            over: RefCell::default(),
        });
        *live.film.borrow_mut() = Some(film.clone());
        let since = Num(self.now() as f64);
        self.change(id, &live, |state| state.film = Some(SimulatorFilm { phase: FilmPhase::Starting, since }));
        // its number first, to end this film and none of those the pages watch
        let written = format!("/data/local/tmp/snowkite-film-{}.pid", film.id);
        let limit = if live.api >= LIMITLESS_API { MAX_FILM_MS / 1000 } else { u64::from(OLD_LIMIT) };
        let script = format!("screenrecord --time-limit {limit} --bit-rate {SHARP_BITS} {FILM_ON_DEVICE} & echo $! > {written}; wait");
        let (emulators, session, device, kept) = (self.rc(), id.to_owned(), live.clone(), film.clone());
        let over = spawn_local(async move {
            let done = emulators.adb(&device.serial(), &["shell", &script], Duration::from_millis(MAX_FILM_MS) + ASK).await;
            kept.ended.set(true);
            emulators.keep_film(&session, &device, &kept, done.code == 0 || kept.asked.get()).await
        });
        let over = async move { over.await.unwrap_or_else(|_| Err("screenrecord".to_owned())) }.boxed_local().shared();
        *film.over.borrow_mut() = Some(over.clone());
        for _ in 0..FILM_START.as_millis() / FILM_STEP.as_millis() {
            if !film.pid.borrow().is_empty() || film.ended.get() {
                break;
            }
            sleep(FILM_STEP).await;
            let said = self.ask(&live, &["shell", "cat", &written]).await.stdout;
            let said = said.trim();
            if !said.is_empty() && said.bytes().all(|byte| byte.is_ascii_digit()) {
                said.clone_into(&mut film.pid.borrow_mut());
            }
        }
        let current = || live.film.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, &film));
        if !current() {
            self.stop_film(&live, &film);
            return Ok(());
        }
        if film.pid.borrow().is_empty() || film.ended.get() {
            return over.await.map_err(Error::from);
        }
        self.ask(&live, &["shell", "rm", "-f", &written]).await;
        if current() {
            let since = Num(self.now() as f64);
            self.change(id, &live, |state| state.film = Some(SimulatorFilm { phase: FilmPhase::On, since }));
        }
        Ok(())
    }

    /// Asks `screenrecord` to end, which writes the film whole.
    fn stop_film(&self, live: &Live, film: &Filming) {
        let pid = film.pid.borrow().clone();
        if pid.is_empty() || film.ended.get() {
            return;
        }
        let (emulators, serial) = (self.rc(), live.serial());
        spawn_local(async move { emulators.adb(&serial, &["shell", "kill", "-INT", &pid], ASK).await });
    }

    async fn cut_film(&self, id: &str) -> Result<(), Error> {
        let live = self.shown(id)?;
        let Some(film) = live.film.borrow().clone() else { return Ok(()) };
        let shown = live.state.borrow().film.clone().filter(|film| film.phase == FilmPhase::On);
        if let Some(shown) = shown {
            film.asked.set(true);
            self.change(id, &live, |state| state.film = Some(SimulatorFilm { phase: FilmPhase::Ending, ..shown }));
            self.stop_film(&live, &film);
        }
        let over = film.over.borrow().clone();
        match over {
            Some(over) => over.await.map_err(Error::from),
            None => Ok(()),
        }
    }

    /// The film is over: brought here and kept for the page, while the session still has the device.
    async fn keep_film(&self, id: &str, live: &Rc<Live>, film: &Rc<Filming>, whole: bool) -> Result<(), String> {
        let file = film.folder.join("film.mp4");
        let here = || live.film.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, film)) && self.is_current(id, live);
        let since = live.state.borrow().film.as_ref().map_or(film.since, |film| film.since.0 as i64);
        let ms = self.now() - since;
        let pulled = match whole && here() {
            true => Some(self.adb(&live.serial(), &["pull", FILM_ON_DEVICE, &file.to_string_lossy()], PULL).await),
            false => None,
        };
        self.ask(live, &["shell", "rm", "-f", FILM_ON_DEVICE]).await;
        let size = pulled.as_ref().filter(|pulled| pulled.code == 0).and_then(|_| fs::metadata(&file).ok()).map_or(0, |found| found.len());
        let kept = here() && size > 0 && size <= MAX_FILM_BYTES;
        if !kept {
            let _ = fs::remove_dir_all(&film.folder);
        }
        if !here() {
            return Ok(());
        }
        *live.film.borrow_mut() = None;
        if kept {
            *live.video.borrow_mut() = Some(film.folder.clone());
        }
        let video = kept.then(|| SimulatorVideo { id: film.id.clone(), ms: Num(ms as f64), size: Num(size as f64) });
        self.change(id, live, |state| (state.film, state.video) = (None, video));
        if kept {
            return Ok(());
        }
        Err(pulled.map(|pulled| pulled.stderr).filter(|why| !why.is_empty()).unwrap_or_else(|| "screenrecord".to_owned()))
    }

    fn drop_video(&self, id: &str) {
        let Some(live) = self.get(id) else { return };
        let Some(folder) = live.video.borrow_mut().take() else { return };
        let _ = fs::remove_dir_all(folder);
        self.change(id, &live, |state| state.video = None);
    }

    /// `adb` for a device live in a session: its app, its settings.
    pub fn adb_of(&self, udid: &str) -> Adb {
        let (emulators, udid) = (self.me.clone(), udid.to_owned());
        Rc::new(move |args: Vec<String>, timeout: Option<Duration>| {
            let live = emulators.upgrade().and_then(|emulators| {
                let live = emulators.entries().into_iter().map(|(_, live)| live).find(|live| live.udid() == udid && live.phase() == SimulatorPhase::Live)?;
                Some((emulators, live.serial()))
            });
            async move {
                match live {
                    Some((emulators, serial)) => {
                        let args: Vec<&str> = args.iter().map(String::as_str).collect();
                        emulators.adb(&serial, &args, timeout.unwrap_or(ASK)).await
                    }
                    None => Ran { code: 1, stdout: String::new(), stderr: NOT_LIVE.to_owned() },
                }
            }
            .boxed_local()
        })
    }

    /// How to follow `adb` about a device live in a session: the program, what goes before its words, its environment.
    pub fn adb_for(&self, udid: &str) -> Option<(String, Vec<String>, Environment)> {
        let serial = self.entries().into_iter().find(|(_, live)| live.udid() == udid)?.1.serial();
        Some((self.sdk()?.adb.to_string_lossy().into_owned(), vec!["-s".to_owned(), serial], self.environment()))
    }

    /// The screen's size, upright, and how it is turned.
    async fn screen(&self, live: &Live) -> Option<(ScreenSize, SimulatorOrientation)> {
        let said = self.ask(live, &["shell", "wm size; dumpsys window displays | grep -oE \"mCurrentRotation=[A-Z_0-9]+\""]).await.stdout;
        let last = |marker: &str| said.rmatch_indices(marker).next().map(|(at, _)| said[at + marker.len()..].split_whitespace().next().unwrap_or_default());
        // an override is printed after the physical size
        let (width, height) = last("size: ")?.split_once('x')?;
        let (width, height) = (width.parse::<f64>().ok()?, height.parse::<f64>().ok()?);
        let quarters = last("mCurrentRotation=ROTATION_").and_then(|turn| turn.parse::<usize>().ok()).unwrap_or(0) / 90;
        live.natural.set((width, height));
        live.quarters.set(quarters);
        let orientation = if (quarters % 2 == 1) == (width <= height) { SimulatorOrientation::LandscapeLeft } else { SimulatorOrientation::Portrait };
        Some((ScreenSize { width: Num(width.min(height)), height: Num(width.max(height)) }, orientation))
    }

    fn watch_devices(&self) {
        if self.watching.borrow().is_some() {
            return;
        }
        let emulators = self.me.clone();
        let watching = spawn_local(async move {
            loop {
                sleep(WATCH).await;
                let Some(emulators) = emulators.upgrade() else { return };
                emulators.watch_all().await;
            }
        });
        *self.watching.borrow_mut() = Some(watching.abort_handle());
    }

    fn stop_watching(&self) {
        if let Some(watching) = self.watching.borrow_mut().take() {
            watching.abort();
        }
    }

    /// The live devices that are no longer on say so; those watched follow their screen.
    pub async fn watch_all(&self) {
        let Ok(running) = self.running().await else { return };
        for (id, live) in self.entries() {
            if !self.is_current(&id, &live) || live.phase() != SimulatorPhase::Live {
                continue;
            }
            let serial = live.serial();
            let gone = !running.iter().any(|(each, avd)| *each == serial && *avd == live.avd);
            let before = live.missed.replace(gone);
            // once may be `adb` starting again
            if gone && before {
                self.save(|saved| saved.owned.retain(|own| *own != live.avd));
                self.change(&id, &live, |state| state.owned = false);
                self.fail(&id, &live, SimulatorFailureReason::Off, "");
            } else if !gone && live.viewers.get() > 0 {
                self.follow(&id, &live).await;
            }
        }
    }

    /// The screen as it is turned now: the pages' videos start again, whose size is given once.
    async fn follow(&self, id: &str, live: &Rc<Live>) {
        let quarters = live.quarters.get();
        let Some((size, orientation)) = self.screen(live).await else { return };
        let width = live.state.borrow().size.as_ref().map(|size| size.width.0);
        if !self.is_current(id, live) || (quarters == live.quarters.get() && width == Some(size.width.0)) {
            return;
        }
        self.change(id, live, |state| {
            state.size = Some(size);
            state.orientation = orientation;
            state.pointer = None;
        });
        live.turned.send_modify(|turns| *turns += 1);
    }

    async fn picture(&self, live: &Live) -> Result<Vec<u8>, Error> {
        let asked = self.sdk.borrow().as_ref().map(|(sdk, _, _, shot)| (sdk.adb.to_string_lossy().into_owned(), shot.clone()));
        let (adb, shot) = asked.ok_or("no screenshot")?;
        let args = ["-s", &live.serial(), "exec-out", "screencap", "-p"].map(str::to_owned).to_vec();
        let taken = shot(&adb, &args, RunOptions { timeout: Some(ASK), ..RunOptions::default() }).await;
        match taken {
            Ok(picture) if picture.get(1..4) == Some(b"PNG") => Ok(picture),
            Ok(_) => Err("no screenshot".into()),
            Err(why) => Err(if why.is_empty() { "no screenshot".into() } else { why.into() }),
        }
    }

    /// Fingers at fractions of the screen as shown.
    fn fingers(&self, live: &Rc<Live>, at: &[(f64, f64)], kind: &TouchType) {
        let (width, height) = live.natural.get();
        let control = live.control.borrow().clone();
        if let Some(control) = control {
            let fingers: Vec<Finger> = at
                .iter()
                .map(|&(x, y)| {
                    let (x, y) = made_point(live.quarters.get(), x, y);
                    Finger { x: (x * width).round().min(width - 1.0) as i64, y: (y * height).round().min(height - 1.0) as i64, down: *kind != TouchType::End }
                })
                .collect();
            control.input(touch_event(&fingers));
            return;
        }
        // one finger, in the pixels of the screen as shown; a move not sent yet gives its place to the next
        let Some((width, height)) = shown_size(&live.state.borrow()) else { return };
        let Some(&(x, y)) = at.first() else { return };
        let place = ((x * width).round() as i64, (y * height).round() as i64);
        let moves = *kind == TouchType::Move;
        if moves && live.moving.replace(Some(place)).is_some() {
            return;
        }
        let verb = match kind {
            TouchType::Begin => "DOWN",
            TouchType::Move => "MOVE",
            _ => "UP",
        };
        let (emulators, device) = (self.rc(), live.clone());
        drop(self.next(live, async move {
            let (x, y) = if moves { device.moving.take().unwrap_or(place) } else { place };
            emulators.ask(&device, &["shell", "cmd", "input", "motionevent", verb, &x.to_string(), &y.to_string()]).await;
        }));
    }

    fn wheel(&self, live: &Rc<Live>, at: (f64, f64), by: (f64, f64)) {
        let within = |value: f64| value.clamp(0.02, 0.98);
        let held = live.wheel.borrow_mut().take();
        let from = match held {
            Some(wheel) => {
                wheel.rest.abort();
                wheel.at
            }
            None => {
                let from = (within(at.0), within(at.1));
                self.fingers(live, &[from], &TouchType::Begin);
                from
            }
        };
        let to = (from.0 - by.0, from.1 - by.1);
        if (within(to.0), within(to.1)) != to {
            self.fingers(live, &[(within(from.0), within(from.1))], &TouchType::End);
            return;
        }
        self.fingers(live, &[to], &TouchType::Move);
        let (emulators, device) = (self.rc(), live.clone());
        let rest = spawn_local(async move {
            sleep(WHEEL_REST).await;
            let lifted = device.wheel.borrow_mut().take();
            if let Some(wheel) = lifted
                && device.phase() == SimulatorPhase::Live
            {
                emulators.fingers(&device, &[wheel.at], &TouchType::End);
            }
        });
        *live.wheel.borrow_mut() = Some(Wheel { at: to, rest: rest.abort_handle() });
    }

    fn key(&self, live: &Rc<Live>, name: &str, code: u32) {
        let control = live.control.borrow().clone();
        match control {
            Some(control) => control.input(key_event(name)),
            None => drop(self.later(live, &["shell", "input", "keyevent", &code.to_string()])),
        }
    }

    fn press(&self, live: &Rc<Live>, (name, code): Button) {
        self.key(live, name, code);
    }

    /// Text as typed; what a keyboard of the United States has not goes by the clipboard.
    async fn type_text(&self, live: &Rc<Live>, text: String) -> Result<(), Error> {
        let (emulators, device) = (self.rc(), live.clone());
        let (tell, told) = oneshot::channel();
        self.next(live, async move {
            let _ = tell.send(emulators.typed(&device, &text).await);
        })
        .await?;
        told.await.map_err(|_| Error::from(NOT_LIVE))?.map_err(Error::from)
    }

    async fn typed(&self, live: &Live, text: &str) -> Result<(), String> {
        for (index, line) in text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).enumerate() {
            let control = live.control.borrow().clone();
            if index > 0 {
                match &control {
                    Some(control) => control.input(key_event(SimulatorKey::Enter.as_str())),
                    None => drop(self.ask(live, &["shell", "input", "keyevent", &ENTER.to_string()]).await),
                }
            }
            if line.is_empty() {
                continue;
            }
            let plain = line.bytes().all(|byte| (0x20..=0x7e).contains(&byte));
            match control {
                Some(control) if plain => control.input(text_event(line)),
                Some(control) => {
                    control.paste(line.to_owned()).await?;
                    self.ask(live, &["shell", "input", "keyevent", &PASTE.to_string()]).await;
                }
                None if !plain => return Err("this emulator was started elsewhere: it takes plain letters only".to_owned()),
                None => {
                    // for the device's own shell: whole in single quotes, and a space as `input` wants it
                    // "%s" is a space for `input`: a real one is typed in two parts
                    let mut parts = Vec::new();
                    let mut start = 0;
                    for (at, _) in line.match_indices("%s") {
                        parts.push(&line[start..=at]);
                        start = at + 1;
                    }
                    parts.push(&line[start..]);
                    for part in parts {
                        let word = format!("'{}'", part.replace('\'', r"'\''").replace(' ', "%s"));
                        self.ask(live, &["shell", "input", "text", &word]).await;
                    }
                }
            }
        }
        Ok(())
    }

    /// Put in the queue of the device; what it answers ends once done.
    fn next(&self, live: &Live, job: impl Future<Output = ()> + 'static) -> LocalBoxFuture<'static, Result<(), Error>> {
        let (tell, told) = oneshot::channel();
        let _ = live.queue.send(
            async move {
                job.await;
                let _ = tell.send(());
            }
            .boxed_local(),
        );
        told.map(|done| done.map_err(|_| Error::from(NOT_LIVE))).boxed_local()
    }

    /// An `adb` command about the device, in its turn.
    fn later(&self, live: &Live, args: &[&str]) -> LocalBoxFuture<'static, Result<(), Error>> {
        let (emulators, serial) = (self.rc(), live.serial());
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        self.next(live, async move {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            emulators.adb(&serial, &args, ASK).await;
        })
    }

    fn shown(&self, id: &str) -> Result<Rc<Live>, Error> {
        self.get(id).filter(|live| live.phase() == SimulatorPhase::Live).ok_or_else(|| NOT_LIVE.into())
    }

    /// The agent does something in it: said for a few seconds, with where it touches.
    fn acting(&self, id: &str, act: SimulatorAct, at: Option<(f64, f64)>) -> Result<Rc<Live>, Error> {
        let live = self.shown(id)?;
        let (emulators, session, device) = (self.rc(), id.to_owned(), live.clone());
        let after = spawn_local(async move {
            sleep(ACT).await;
            if emulators.is_current(&session, &device) {
                emulators.change(&session, &device, |state| state.act = None);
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

    fn change(&self, id: &str, live: &Rc<Live>, changes: impl FnOnce(&mut SimulatorState)) {
        changes(&mut live.state.borrow_mut());
        if self.is_current(id, live) {
            self.tell(id, live);
        }
    }

    fn tell(&self, id: &str, live: &Live) {
        // a copy: who hears it may ask for the state
        let state = live.state.borrow().clone();
        (self.deps.on_state)(id, Some(state));
    }

    fn fail(&self, id: &str, live: &Rc<Live>, reason: SimulatorFailureReason, detail: &str) {
        self.close(live);
        (self.deps.log)(&format!("emulator {}: {}", live.state.borrow().name, reason.as_str()), Some(detail));
        let detail = detail.chars().skip(detail.chars().count().saturating_sub(1000)).collect();
        self.change(id, live, |state| {
            state.phase = SimulatorPhase::Failed;
            state.failure = Some(SimulatorFailure { reason, detail });
            (state.act, state.film, state.video) = (None, None, None);
        });
    }

    fn close(&self, live: &Live) {
        if let Some(acting) = live.acting.borrow_mut().take() {
            acting.abort();
        }
        if let Some(wheel) = live.wheel.borrow_mut().take() {
            wheel.rest.abort();
        }
        if let Some(control) = live.control.borrow_mut().take() {
            control.close();
        }
        live.gone.send_replace(true);
        let film = live.film.borrow_mut().take();
        if let Some(film) = film {
            self.stop_film(live, &film);
        }
        if let Some(folder) = live.video.borrow_mut().take() {
            let _ = fs::remove_dir_all(folder);
        }
    }

    fn save(&self, changes: impl FnOnce(&mut Saved)) {
        changes(&mut self.saved.borrow_mut());
        let saved = self.saved.borrow();
        if let Err(error) = write_whole(&self.deps.file, &json!({ "owned": saved.owned, "last": saved.last }).to_string()) {
            (self.deps.log)("cannot write down the emulators", Some(&error.to_string()));
        }
    }
}

/// A point of the screen as shown, on the screen as it was made.
pub fn made_point(quarters: usize, x: f64, y: f64) -> (f64, f64) {
    [(x, y), (1.0 - y, x), (1.0 - x, 1.0 - y), (y, 1.0 - x)].get(quarters).copied().unwrap_or((x, y))
}

/// The screen's pixels as it is turned.
fn shown_size(state: &SimulatorState) -> Option<(f64, f64)> {
    let size = state.size.as_ref()?;
    let (width, height) = (size.width.0, size.height.0);
    Some(if state.orientation == SimulatorOrientation::Portrait { (width, height) } else { (height, width) })
}

#[cfg(test)]
pub(crate) mod tests;
