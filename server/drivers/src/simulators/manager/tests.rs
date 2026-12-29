//! A computer with three devices (`simctl` as Snowkite calls it, and what it was asked), and a stand-in of the process
//! that shows them: a real server on this computer, answering as serve-sim does.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, join, join_all};
use futures_util::{FutureExt, SinkExt, StreamExt};
use serde_json::{Value, json};
use shared::types::{SimulatorAction, SimulatorInput, SimulatorKey, SimulatorState, TouchType};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, oneshot};
use tokio::task::{LocalSet, spawn_local};
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::Message;

use super::*;
use crate::simulators::Ran;
use crate::simulators::host::Gone;

const PRO: &str = "AAAAAAAA-0000-0000-0000-000000000001";
const PLUS: &str = "AAAAAAAA-0000-0000-0000-000000000002";
const PAD: &str = "AAAAAAAA-0000-0000-0000-000000000003";
const MADE: &str = "11111111-2222-3333-4444-555555555555";

fn kind(name: &str) -> String {
    format!("com.apple.CoreSimulator.SimDeviceType.{}", name.replace(' ', "-"))
}

fn said(code: i32, stdout: &str, stderr: &str) -> Ran {
    Ran { code, stdout: stdout.to_owned(), stderr: stderr.to_owned() }
}

fn ok(stdout: &str) -> Ran {
    said(0, stdout, "")
}

#[derive(Default)]
struct Mac {
    booted: RefCell<HashSet<String>>,
    asked: RefCell<Vec<String>>,
    inputs: RefCell<Vec<String>>,
    /// the devices made by `simctl create`
    made: RefCell<Vec<(String, String)>>,
    answers: RefCell<HashMap<&'static str, Ran>>,
    booted_at: RefCell<HashMap<&'static str, String>>,
    /// the verbs of simctl that take a while, in milliseconds
    slow: RefCell<HashMap<&'static str, u64>>,
}

impl Mac {
    fn list(&self) -> String {
        let device = |udid: &str, name: &str| {
            let state = if self.booted.borrow().contains(udid) { "Booted" } else { "Shutdown" };
            json!({ "udid": udid, "name": name, "lastBootedAt": self.booted_at.borrow().get(udid), "state": state, "deviceTypeIdentifier": kind(name) })
        };
        let mut newest = vec![device(PAD, "iPad mini"), device(PRO, "iPhone 18 Pro")];
        newest.extend(self.made.borrow().iter().map(|(udid, name)| device(udid, name)));
        json!({ "devices": {
            "com.apple.CoreSimulator.SimRuntime.iOS-26-5": [device(PLUS, "iPhone 17 Pro")],
            "com.apple.CoreSimulator.SimRuntime.watchOS-12-0": [device("W", "Apple Watch")],
            "com.apple.CoreSimulator.SimRuntime.iOS-27-3": newest,
        } })
        .to_string()
    }

    fn answer(&self, program: &str, args: &[String]) -> Ran {
        let name = program.rsplit('/').next().unwrap_or(program);
        let word = |at: usize| args.get(at).map(String::as_str).unwrap_or_default();
        let (tool, verb, udid) = (word(0), word(1), word(2));
        if verb == "bootstatus" && args.iter().any(|arg| arg == "-b") {
            self.booted.borrow_mut().insert(udid.to_owned());
        }
        let planned = {
            let answers = self.answers.borrow();
            answers.get(if tool == "simctl" { verb } else { tool }).or_else(|| answers.get(name)).cloned()
        };
        if let Some(planned) = planned {
            return planned;
        }
        match (tool, verb) {
            ("simctl", "list") => ok(&self.list()),
            ("simctl", "shutdown") => {
                self.booted.borrow_mut().remove(udid);
                ok("")
            }
            ("simctl", "delete") => {
                self.made.borrow_mut().retain(|(own, _)| own != udid);
                ok("")
            }
            ("simctl", "create") => {
                self.made.borrow_mut().push((MADE.to_owned(), udid.to_owned()));
                ok(&format!("{MADE}\n"))
            }
            _ => ok(""),
        }
    }

    fn was_asked(&self, what: &str) -> bool {
        self.asked.borrow().iter().any(|each| each.contains(what))
    }

    fn booted(&self) -> Vec<String> {
        let mut booted: Vec<String> = self.booted.borrow().iter().cloned().collect();
        booted.sort();
        booted
    }
}

fn mac_run(mac: &Rc<Mac>) -> Run {
    let mac = mac.clone();
    Rc::new(move |program: &str, args: &[String], options: RunOptions| {
        let name = program.rsplit('/').next().unwrap_or(program).to_owned();
        mac.asked.borrow_mut().push(std::iter::once(name).chain(args.iter().cloned()).collect::<Vec<_>>().join(" "));
        let slow = args.get(1).and_then(|verb| mac.slow.borrow().get(verb.as_str()).copied()).unwrap_or_default();
        mac.inputs.borrow_mut().extend(options.input);
        let (mac, program, args) = (mac.clone(), program.to_owned(), args.to_vec());
        // what it answers is decided once it is done, as the real one
        async move {
            if slow > 0 {
                sleep(Duration::from_millis(slow)).await;
            }
            mac.answer(&program, &args)
        }
        .boxed_local()
    })
}

struct Screen {
    video: &'static str,
    /// more video than a page takes at once
    flood: Cell<bool>,
    /// (tag, body) of what was sent to the devices
    sent: RefCell<Vec<(u8, Value)>>,
    /// what iOS tells of the screen, by the end of its address; none is "not ready"
    told: RefCell<HashMap<&'static str, (u16, Value)>>,
    acted: RefCell<Vec<Value>>,
    /// the input connections open
    inputs: Cell<u32>,
    say: broadcast::Sender<Vec<u8>>,
}

/// The process that shows the devices.
struct Shown {
    address: String,
    screen: Rc<Screen>,
    /// how long it takes to listen, in milliseconds
    slow: Cell<u64>,
    starts: Cell<i32>,
    gone: RefCell<Option<Gone>>,
}

async fn head(stream: &TcpStream) -> Option<String> {
    let mut start = [0; 4096];
    loop {
        let read = stream.peek(&mut start).await.ok().filter(|read| *read > 0)?;
        let text = String::from_utf8_lossy(&start[..read]).into_owned();
        if text.contains("\r\n\r\n") {
            return Some(text);
        }
        sleep(Duration::from_millis(1)).await;
    }
}

async fn serve(screen: Rc<Screen>, mut stream: TcpStream) {
    let Some(peeked) = head(&stream).await else { return };
    let path = peeked.split(' ').nth(1).unwrap_or_default().to_owned();
    if path.ends_with("/ws") {
        let Ok(socket) = tokio_tungstenite::accept_async(stream).await else { return };
        screen.inputs.set(screen.inputs.get() + 1);
        let (mut to, mut from) = socket.split();
        let mut said = screen.say.subscribe();
        loop {
            tokio::select! {
                heard = from.next() => match heard {
                    Some(Ok(Message::Binary(data))) => screen.sent.borrow_mut().push((data[0], serde_json::from_slice(&data[1..]).unwrap())),
                    Some(Ok(_)) => {}
                    _ => break,
                },
                Ok(message) = said.recv() => drop(to.send(Message::Binary(message.into())).await),
            }
        }
        screen.inputs.set(screen.inputs.get() - 1);
        return;
    }
    // the request is read whole, its body with it
    let length: usize = peeked.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").and_then(|value| value.trim().parse().ok())).unwrap_or_default();
    let mut request = vec![0; peeked.find("\r\n\r\n").unwrap() + 4 + length];
    if stream.read_exact(&mut request).await.is_err() {
        return;
    }
    let body = &request[request.len() - length..];
    let respond =
        |status: u16, kind: &str, body: String| format!("HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    let asked = ["/ax/snapshot", "/ax/settle", "/ax/act", "/ax"].into_iter().find(|end| path.split('?').next().unwrap().ends_with(end));
    if let Some(asked) = asked {
        if !body.is_empty() {
            screen.acted.borrow_mut().push(serde_json::from_slice(body).unwrap());
        }
        let (status, answer) = screen.told.borrow().get(asked).cloned().unwrap_or((503, json!({ "error": "ax_unavailable" })));
        let _ = stream.write_all(respond(status, "application/json", answer.to_string()).as_bytes()).await;
    } else if path.ends_with("/config") {
        let _ = stream.write_all(respond(200, "application/json", json!({ "width": 1206, "height": 2622, "orientation": "portrait" }).to_string()).as_bytes()).await;
    } else {
        let (kind, first) = if path.ends_with("/stream.avcc") { ("video", screen.video) } else { ("multipart/x-mixed-replace; boundary=frame", "--frame") };
        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\nconnection: close\r\n\r\n{first}").as_bytes()).await;
        if screen.flood.get() {
            let piece = vec![0; 256 * 1024];
            for _ in 0..200 {
                if stream.write_all(&piece).await.is_err() {
                    return;
                }
            }
        }
        // until the one who watches leaves
        let _ = stream.read(&mut [0; 1]).await;
    }
}

impl Shown {
    async fn new(video: &'static str) -> Rc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/secret", listener.local_addr().unwrap());
        let screen = Rc::new(Screen {
            video,
            flood: Cell::default(),
            sent: RefCell::default(),
            told: RefCell::default(),
            acted: RefCell::default(),
            inputs: Cell::default(),
            say: broadcast::channel(16).0,
        });
        let serving = screen.clone();
        spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                spawn_local(serve(serving.clone(), stream));
            }
        });
        Rc::new(Self { address, screen, slow: Cell::default(), starts: Cell::default(), gone: RefCell::default() })
    }

    fn say(&self, config: Value) {
        let mut message = vec![0x82];
        message.extend_from_slice(config.to_string().as_bytes());
        let _ = self.screen.say.send(message);
    }

    fn crash(&self) {
        (self.gone.borrow_mut().take().unwrap())();
    }

    fn sent(&self) -> Vec<(u8, Value)> {
        self.screen.sent.borrow().clone()
    }

    fn take_sent(&self) -> Vec<(u8, Value)> {
        std::mem::take(&mut self.screen.sent.borrow_mut())
    }

    fn tell(&self, path: &'static str, status: u16, answer: Value) {
        self.screen.told.borrow_mut().insert(path, (status, answer));
    }
}

struct FakeHost(Rc<Shown>);

impl Host for FakeHost {
    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        let shown = self.0.clone();
        shown.starts.set(shown.starts.get() + 1);
        *shown.gone.borrow_mut() = Some(on_gone);
        async move {
            sleep(Duration::from_millis(shown.slow.get())).await;
            if shown.starts.get() > 0 { Ok(shown.address.clone()) } else { Err("stopped".to_owned()) }
        }
        .boxed_local()
    }

    fn stop(&self) {
        self.0.starts.set(self.0.starts.get() - 1);
    }
}

struct Made {
    file: PathBuf,
    display: Option<String>,
    stopped: Cell<u32>,
    end: RefCell<Option<oneshot::Sender<bool>>>,
}

impl Made {
    fn end(&self, whole: bool) {
        if let Some(end) = self.end.borrow_mut().take() {
            let _ = end.send(whole);
        }
    }
}

#[derive(Default)]
struct Options {
    on: &'static [&'static str],
    os: Option<&'static str>,
    arch: Option<&'static str>,
    file: Option<PathBuf>,
    /// a film ends only when the test says so
    hold_films: bool,
    film_starts: u64,
}

struct Setup {
    simulators: Rc<Simulators>,
    mac: Rc<Mac>,
    shown: Rc<Shown>,
    light: Rc<Shown>,
    states: Rc<RefCell<Vec<Option<SimulatorState>>>>,
    films: Rc<RefCell<Vec<Rc<Made>>>>,
    ahead: Rc<Cell<i64>>,
    file: PathBuf,
    _folder: tempfile::TempDir,
}

async fn setup_with(options: Options) -> Setup {
    let folder = tempfile::tempdir().unwrap();
    let file = options.file.unwrap_or_else(|| folder.path().join("simulators.json"));
    let mac = Rc::new(Mac::default());
    mac.booted.borrow_mut().extend(options.on.iter().map(|udid| (*udid).to_owned()));
    let (shown, light) = (Shown::new("video").await, Shown::new("light video").await);
    let states = Rc::<RefCell<Vec<Option<SimulatorState>>>>::default();
    let films = Rc::<RefCell<Vec<Rc<Made>>>>::default();
    let ahead = Rc::new(Cell::new(0));
    let (heard, made, clock, run) = (states.clone(), films.clone(), ahead.clone(), mac_run(&mac));
    let detached = run.clone();
    let (hold, film_starts) = (options.hold_films, options.film_starts);
    let simulators = Simulators::new(Deps {
        os: options.os.unwrap_or("macos"),
        arch: options.arch.unwrap_or("aarch64"),
        file: file.clone(),
        host: Rc::new(FakeHost(shown.clone())),
        light_host: Rc::new(FakeHost(light.clone())),
        run,
        run_detached: Box::new(move |program, args| drop(spawn_local(detached(program, args, RunOptions::default())))),
        held: Box::new(|_| false),
        film: Box::new(move |_, path, display| {
            let (end, ended) = oneshot::channel();
            let film = Rc::new(Made { file: path.to_owned(), display: display.map(str::to_owned), stopped: Cell::default(), end: RefCell::new(Some(end)) });
            made.borrow_mut().push(film.clone());
            std::fs::write(path, "film").unwrap();
            Film {
                started: async move {
                    sleep(Duration::from_millis(film_starts)).await;
                    Ok(())
                }
                .boxed_local(),
                ended: async move { ended.await.unwrap_or(false) }.boxed_local(),
                stop: Box::new(move || {
                    film.stopped.set(film.stopped.get() + 1);
                    if !hold {
                        film.end(true);
                    }
                }),
            }
        }),
        on_state: Box::new(move |_, state| heard.borrow_mut().push(state)),
        on_support: Box::new(|_| {}),
        log: Box::new(|_, _| {}),
        now: Box::new(move || crate::base::now_ms() + clock.get()),
    });
    simulators.init().await;
    Setup { simulators, mac, shown, light, states, films, ahead, file, _folder: folder }
}

async fn setup() -> Setup {
    setup_with(Options::default()).await
}

impl Setup {
    fn state(&self, id: &str) -> SimulatorState {
        self.simulators.state(id).unwrap()
    }

    fn saved(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&self.file).unwrap()).unwrap()
    }

    fn owned(&self) -> Vec<String> {
        self.saved()["owned"].as_array().unwrap().iter().map(|each| each["udid"].as_str().unwrap().to_owned()).collect()
    }

    async fn start(&self, id: &str, udid: &str) {
        self.simulators.start(id, udid).await.unwrap();
    }
}

async fn settle(until: impl Fn() -> bool) {
    for _ in 0..400 {
        if until() {
            return;
        }
        sleep(Duration::from_millis(5)).await;
    }
}

async fn local<F: Future>(test: F) -> F::Output {
    // a test that waits for what never comes fails rather than hang the run
    LocalSet::new().run_until(async { tokio::time::timeout(Duration::from_secs(60), test).await.expect("answered in time") }).await
}

/// A future started now, as a message of a page is: it runs up to its first wait.
fn now<F: Future + 'static>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F::Output: 'static,
{
    spawn_local(future)
}

macro_rules! spawned {
    ($setup:expr, $simulators:ident => $body:expr) => {{
        let $simulators = $setup.simulators.clone();
        now(async move { $body.await })
    }};
}

fn touch(kind: TouchType, x: f64, y: f64) -> SimulatorInput {
    SimulatorInput::Touch { r#type: kind, x: Num(x), y: Num(y) }
}

#[tokio::test]
async fn says_why_simulators_do_not_run_and_looks_for_xcode_without_xcrun_when_there_are_no_tools() {
    local(async {
        assert_eq!(setup_with(Options { os: Some("windows"), ..Options::default() }).await.simulators.support(), SimulatorSupport::NotMac);
        assert_eq!(setup_with(Options { arch: Some("x86_64"), ..Options::default() }).await.simulators.support(), SimulatorSupport::Intel);
        let s = setup().await;
        assert_eq!(s.simulators.support(), SimulatorSupport::Ready);
        s.mac.asked.borrow_mut().clear();
        s.mac.answers.borrow_mut().insert("xcode-select", said(2, "", ""));
        assert_eq!(s.simulators.check().await, SimulatorSupport::NoXcode);
        assert_eq!(*s.mac.asked.borrow(), ["xcode-select -p"], "xcrun would open macOS's install window");
        assert!(s.simulators.start("s1", PRO).await.unwrap_err().to_string().contains("noXcode"));
    })
    .await;
}

#[tokio::test]
async fn boots_a_device_that_is_off_shows_it_and_shuts_it_down_with_the_session() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let phases: Vec<_> = s.states.borrow().iter().flatten().map(|state| (state.phase.as_str().to_owned(), state.step.as_str().to_owned())).collect();
        let pair = |phase: &str, step: &str| (phase.to_owned(), step.to_owned());
        assert_eq!(phases, [pair("starting", "boot"), pair("starting", "picture"), pair("live", "picture")]);
        assert_eq!(s.state("s1").size, Some(ScreenSize { width: Num(1206.0), height: Num(2622.0) }));
        assert!(s.state("s1").owned);
        assert_eq!(s.owned(), [PRO]);
        s.simulators.stop("s1").await;
        assert_eq!(s.states.borrow().last(), Some(&None));
        assert!(s.mac.booted().is_empty() && s.owned().is_empty());
        assert_eq!(s.shown.starts.get(), 0, "nothing left to show: its process stops");
    })
    .await;
}

#[tokio::test]
async fn never_shuts_down_a_device_that_was_already_on() {
    local(async {
        let s = setup_with(Options { on: &[PRO], ..Options::default() }).await;
        s.start("s1", PRO).await;
        assert!(!s.state("s1").owned);
        s.simulators.stop("s1").await;
        assert_eq!(s.mac.booted(), [PRO]);
        assert!(!s.mac.was_asked("simctl bootstatus") && !s.mac.was_asked("simctl shutdown"));
        assert!(s.owned().is_empty());
    })
    .await;
}

#[tokio::test]
async fn keeps_a_device_to_one_session_and_makes_a_copy_of_its_model_for_another() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        assert!(s.simulators.start("s2", PRO).await.unwrap_err().to_string().contains("another session"));
        s.simulators.act("s2", SimulatorAction::Copy { udid: PRO.to_owned(), beside: false }).await.unwrap();
        assert_eq!(s.state("s2").udid, MADE);
        let create = format!("xcrun simctl create iPhone 18 Pro (2) {} com.apple.CoreSimulator.SimRuntime.iOS-27-3", kind("iPhone 18 Pro"));
        assert!(s.mac.was_asked(&create), "{:?}", s.mac.asked.borrow());
        let held: Vec<_> = s.simulators.devices().await.unwrap().into_iter().filter_map(|each| Some((each.udid, each.session_id?))).collect();
        assert_eq!(held, [(PRO.to_owned(), "s1".to_owned()), (MADE.to_owned(), "s2".to_owned())]);
        s.simulators.shutdown();
    })
    .await;
}

#[tokio::test]
async fn shuts_down_what_it_booted_when_snowkite_stops_and_nothing_else_and_leaves_it_alone_at_the_next_launch() {
    local(async {
        let s = setup_with(Options { on: &[PLUS], ..Options::default() }).await;
        s.start("s1", PRO).await;
        s.start("s2", PLUS).await;
        s.simulators.shutdown();
        settle(|| s.mac.booted().len() == 1).await;
        assert_eq!(s.mac.booted(), [PLUS]);
        assert!(s.simulators.states().is_empty() && s.owned().is_empty());
        // the user turned it on again since
        let again = setup_with(Options { on: &[PRO], file: Some(s.file.clone()), ..Options::default() }).await;
        assert_eq!(again.mac.booted(), [PRO]);
    })
    .await;
}

#[tokio::test]
#[cfg_attr(windows, ignore = "no iOS simulator on Windows, where the computer's start is not read")]
async fn shuts_down_at_start_what_a_crash_left_on_not_what_an_earlier_start_of_the_computer_did() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("left.json");
        let at = crate::base::now_ms();
        let left = json!({ "owned": [{ "udid": PRO, "at": at }, { "udid": PLUS, "at": 1 }, { "udid": "all", "at": at }], "last": PRO });
        std::fs::write(&file, left.to_string()).unwrap();
        let s = setup_with(Options { on: &[PRO, PLUS], file: Some(file), ..Options::default() }).await;
        assert!(!s.mac.was_asked("simctl shutdown all"), "only a device's identifier is ever shut down");
        assert_eq!(s.mac.booted(), [PLUS]);
        assert!(s.simulators.devices().await.unwrap().iter().any(|each| each.last && each.udid == PRO));
    })
    .await;
}

#[tokio::test]
async fn changes_device_the_one_before_goes_down() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.start("s1", PLUS).await;
        settle(|| s.mac.booted().len() == 1).await;
        assert_eq!(s.mac.booted(), [PLUS]);
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn says_a_boot_that_fails_and_shuts_the_device_down_if_it_is_stopped_meanwhile() {
    local(async {
        let s = setup().await;
        s.mac.answers.borrow_mut().insert("bootstatus", said(1, "", "timeout"));
        s.start("s1", PRO).await;
        assert_eq!((s.state("s1").phase, s.state("s1").failure.unwrap().reason), (SimulatorPhase::Failed, SimulatorFailureReason::Timeout));
        s.mac.answers.borrow_mut().remove("bootstatus");
        s.start("s1", PRO).await;
        assert_eq!((s.state("s1").phase, s.state("s1").owned), (SimulatorPhase::Live, true), "started again, it is still ours");
        let starting = spawned!(s, simulators => simulators.start("s2", PLUS));
        settle(|| s.simulators.has("s2")).await;
        s.simulators.stop("s2").await;
        starting.await.unwrap().unwrap();
        assert!(!s.simulators.has("s2"));
        assert!(!s.mac.booted().contains(&PLUS.to_owned()));
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn notices_a_device_turned_off_elsewhere_and_a_picture_that_stops() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.mac.booted.borrow_mut().remove(PRO);
        s.simulators.look_for_off().await;
        assert_eq!(s.state("s1").failure.unwrap().reason, SimulatorFailureReason::Off);
        s.start("s1", PRO).await;
        s.shown.crash();
        assert_eq!(s.state("s1").failure.unwrap().reason, SimulatorFailureReason::Picture);
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn leaves_on_a_device_the_user_turned_off_then_on_again_or_started_again_between_two_looks() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.mac.booted.borrow_mut().remove(PRO);
        s.simulators.look_for_off().await;
        s.mac.booted.borrow_mut().insert(PRO.to_owned());
        s.simulators.stop("s1").await;
        assert_eq!(s.mac.booted(), [PRO]);
        assert!(s.owned().is_empty());

        let s = setup().await;
        s.start("s1", PRO).await;
        s.mac.booted_at.borrow_mut().insert(PRO, "2026-12-23T10:00:00Z".to_owned());
        s.simulators.look_for_off().await;
        s.mac.booted_at.borrow_mut().insert(PRO, "2026-12-23T10:09:00Z".to_owned());
        s.simulators.look_for_off().await;
        assert!(!s.state("s1").owned);
        s.simulators.stop("s1").await;
        assert_eq!(s.mac.booted(), [PRO]);
    })
    .await;
}

#[tokio::test]
async fn remembers_a_device_that_would_not_shut_down() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.mac.answers.borrow_mut().insert("shutdown", said(1, "", "busy"));
        s.simulators.stop("s1").await;
        assert_eq!(s.owned(), [PRO]);
    })
    .await;
}

#[tokio::test]
async fn starts_nothing_for_a_session_stopped_while_its_device_was_looked_for() {
    local(async {
        let s = setup().await;
        s.mac.slow.borrow_mut().insert("list", 20);
        let asked = spawned!(s, simulators => simulators.ensure("s1"));
        sleep(Duration::from_millis(5)).await;
        s.simulators.stop("s1").await;
        assert!(asked.await.unwrap().unwrap_err().to_string().contains("stopped"));
        assert!(s.mac.booted().is_empty());
    })
    .await;
}

#[tokio::test]
async fn never_gives_one_device_to_two_sessions_and_keeps_the_last_one_picked() {
    local(async {
        let s = setup().await;
        s.mac.slow.borrow_mut().insert("shutdown", 20);
        s.start("s1", PRO).await;
        let (first, second) = join(s.simulators.start("s1", PLUS), s.simulators.start("s2", PLUS)).await;
        assert!(first.is_ok() != second.is_ok(), "{first:?} {second:?}");
        assert_eq!(s.simulators.states().iter().filter(|(_, state)| state.udid == PLUS).count(), 1);
        join(s.simulators.stop("s1"), s.simulators.stop("s2")).await;
        settle(|| s.mac.booted().is_empty()).await;
        assert!(s.mac.booted().is_empty());

        s.start("s1", PRO).await;
        let (first, second) = join(s.simulators.start("s1", PLUS), s.simulators.start("s1", PAD)).await;
        assert!(first.is_ok() && second.is_ok());
        assert_eq!(s.state("s1").udid, PAD);
        s.simulators.stop("s1").await;
        settle(|| s.mac.booted().is_empty()).await;
        assert!(s.mac.booted().is_empty());
    })
    .await;
}

#[tokio::test]
async fn boots_again_a_device_that_was_going_down_still_ours_and_lists_it_as_off_meanwhile() {
    local(async {
        let s = setup().await;
        s.mac.slow.borrow_mut().insert("shutdown", 30);
        s.start("s1", PRO).await;
        let stopping = spawned!(s, simulators => simulators.stop("s1"));
        sleep(Duration::from_millis(5)).await;
        let last: Vec<_> = s.simulators.devices().await.unwrap().into_iter().filter(|each| each.last).map(|each| (each.booted, each.session_id)).collect();
        assert_eq!(last, [(false, None)]);
        s.start("s1", PRO).await;
        stopping.await.unwrap();
        assert_eq!((s.state("s1").phase, s.state("s1").owned), (SimulatorPhase::Live, true));
        assert_eq!(s.mac.booted(), [PRO]);
        s.simulators.stop("s1").await;
        assert!(s.mac.booted().is_empty());
    })
    .await;
}

#[tokio::test]
async fn gives_up_a_start_or_a_copy_asked_before_the_session_stopped() {
    local(async {
        let s = setup().await;
        s.mac.slow.borrow_mut().insert("bootstatus", 20);
        let starting = spawned!(s, simulators => simulators.start("s1", PRO));
        settle(|| s.simulators.has("s1")).await;
        s.simulators.stop("s1").await;
        starting.await.unwrap().unwrap();
        assert!(s.mac.booted().is_empty() && s.owned().is_empty(), "stopped before its boot had begun");
        s.mac.slow.borrow_mut().insert("list", 20);
        let starting = spawned!(s, simulators => simulators.start("s1", PRO));
        sleep(Duration::from_millis(5)).await;
        s.simulators.stop("s1").await;
        starting.await.unwrap().unwrap();
        s.mac.slow.borrow_mut().clear();
        s.mac.slow.borrow_mut().insert("create", 20);
        let copying = spawned!(s, simulators => simulators.act("s1", SimulatorAction::Copy { udid: PRO.to_owned(), beside: false }));
        sleep(Duration::from_millis(5)).await;
        s.simulators.stop("s1").await;
        copying.await.unwrap().unwrap();
        assert!(s.simulators.states().is_empty() && s.mac.booted().is_empty());
        assert!(s.mac.made.borrow().is_empty(), "the device made for nobody goes");
    })
    .await;
}

#[tokio::test]
async fn does_not_call_off_a_device_started_after_the_list_it_reads() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let stale = ok(&s.mac.list());
        s.mac.answers.borrow_mut().insert("list", stale);
        s.mac.slow.borrow_mut().insert("list", 20);
        let looking = spawned!(s, simulators => simulators.look_for_off());
        sleep(Duration::from_millis(30)).await;
        s.mac.answers.borrow_mut().remove("list");
        s.mac.slow.borrow_mut().clear();
        s.start("s2", PLUS).await;
        looking.await.unwrap();
        assert_eq!(s.state("s2").phase, SimulatorPhase::Live);
        join(s.simulators.stop("s1"), s.simulators.stop("s2")).await;
    })
    .await;
}

#[tokio::test]
async fn sends_touches_on_the_upright_screen_turned_or_not_and_the_home_swipe_with_its_edge() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.simulators.input("s1", touch(TouchType::Begin, 0.25, 0.95)).await.unwrap();
        s.simulators.act("s1", SimulatorAction::Rotate { to: None }).await.unwrap();
        s.simulators.input("s1", touch(TouchType::Begin, 0.25, 0.5)).await.unwrap();
        settle(|| s.shown.sent().len() == 3).await;
        assert_eq!(
            s.shown.sent(),
            [
                (3, json!({ "type": "begin", "x": 0.25, "y": 0.95, "edge": 3 })),
                (7, json!({ "orientation": "landscape_left" })),
                (3, json!({ "type": "begin", "x": 0.5, "y": 0.75 }))
            ]
        );
        assert_eq!(s.simulators.agent_size("s1").unwrap(), (1000, 460));
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn pinches_with_a_second_finger_that_mirrors_the_first_and_presses_the_other_buttons() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let pinch = |kind| SimulatorInput::Pinch { r#type: kind, x: Num(0.25), y: Num(0.5) };
        s.simulators.input("s1", pinch(TouchType::Begin)).await.unwrap();
        s.simulators.act("s1", SimulatorAction::Lock).await.unwrap();
        s.simulators.act("s1", SimulatorAction::VolumeUp).await.unwrap();
        s.simulators.act("s1", SimulatorAction::Rotate { to: None }).await.unwrap();
        s.simulators.input("s1", pinch(TouchType::Move)).await.unwrap();
        settle(|| s.shown.sent().len() == 5).await;
        let sent: Vec<_> = s.shown.sent().into_iter().filter(|(tag, _)| *tag != 7).collect();
        assert_eq!(
            sent,
            [
                (5, json!({ "type": "begin", "x1": 0.25, "y1": 0.5, "x2": 0.75, "y2": 0.5 })),
                (4, json!({ "button": "lock" })),
                (4, json!({ "page": 12, "usage": 233 })),
                (5, json!({ "type": "move", "x1": 0.5, "y1": 0.75, "x2": 0.5, "y2": 0.25 })),
            ]
        );
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn erases_its_own_device_once_off_then_starts_it_again_and_never_one_turned_on_elsewhere() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.simulators.erase("s1").await.unwrap();
        assert_eq!((s.state("s1").phase, s.state("s1").owned), (SimulatorPhase::Live, true));
        let at = |verb: &str| s.mac.asked.borrow().iter().rposition(|each| each.contains(&format!("{verb} {PRO}")));
        assert!(at("shutdown").is_some() && at("shutdown") < at("erase"), "a device that is on cannot be erased");
        s.simulators.stop("s1").await;
        s.mac.booted.borrow_mut().insert(PLUS.to_owned());
        s.start("s2", PLUS).await;
        assert!(s.simulators.erase("s2").await.unwrap_err().to_string().contains("elsewhere"));
        assert!(!s.mac.was_asked(&format!("erase {PLUS}")));
        s.simulators.stop("s2").await;
    })
    .await;
}

#[tokio::test]
async fn keeps_a_device_being_erased_for_its_own_session() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.mac.slow.borrow_mut().insert("erase", 60);
        let erased = spawned!(s, simulators => simulators.erase("s1"));
        settle(|| s.state("s1").step == SimulatorStep::Erase).await;
        assert_eq!(s.state("s1").phase, SimulatorPhase::Starting);
        let held = s.simulators.devices().await.unwrap().into_iter().find(|each| each.udid == PRO).unwrap().session_id;
        assert_eq!(held.as_deref(), Some("s1"));
        assert!(s.simulators.start("s2", PRO).await.unwrap_err().to_string().contains("another session"));
        assert_ne!(s.simulators.ensure("s2").await.unwrap(), PRO);
        erased.await.unwrap().unwrap();
        assert_eq!(s.state("s1").phase, SimulatorPhase::Live);
        s.simulators.stop("s1").await;
        s.simulators.stop("s2").await;
    })
    .await;
}

#[tokio::test]
async fn gives_the_agent_the_elements_by_name_asking_again_while_an_app_opens_and_touches_them() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let node = json!({ "ref": "@e2", "type": "Button", "role": "button", "label": "Add", "center": { "x": 201, "y": 437 } });
        let listing = spawned!(s, simulators => simulators.list_elements("s1"));
        sleep(Duration::from_millis(30)).await;
        s.shown.tell("/ax/snapshot", 200, json!({ "screen": { "width": 402, "height": 874 }, "nodes": [node] }));
        assert_eq!(listing.await.unwrap().unwrap(), "@e2 Button \"Add\"");
        s.shown.tell("/ax/act", 200, json!({ "target": node }));
        s.shown.tell(
            "/ax/settle",
            200,
            json!({ "settle": { "settled": true }, "diff": { "added": [{ "ref": "@e9", "type": "StaticText", "label": "Added" }], "removed": [], "changed": [] } }),
        );
        assert_eq!(s.simulators.touch_element("s1", "@e2", false).await.unwrap(), "touched button \"Add\"\nscreen: stable\n+ @e9 StaticText \"Added\"");
        assert_eq!(s.shown.screen.acted.borrow()[0], json!({ "ref": "@e2", "action": "tap" }));
        let pointer = s.state("s1").pointer.unwrap();
        assert_eq!((pointer.x, pointer.y), (Num(0.5), Num(0.5)), "the user sees where");
        for (answer, why) in [(json!({ "error": "stale_ref" }), Error::Element(ElementWhy::Gone)), (json!({ "error": "offscreen" }), Error::Element(ElementWhy::Offscreen))] {
            s.shown.tell("/ax/act", 409, answer);
            assert_eq!(s.simulators.touch_element("s1", "@e2", false).await, Err(why));
        }
        s.shown.tell("/ax/act", 429, json!({ "error": "busy", "message": "retry later" }));
        assert_eq!(s.simulators.touch_element("s1", "@e2", false).await, Err(Error::Failed("retry later".to_owned())), "not said to be gone");
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn asks_ios_nothing_more_once_the_session_has_no_device_and_never_starts_its_process_again() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.start("s2", PLUS).await;
        let listed = spawned!(s, simulators => simulators.list_elements("s1"));
        let typed = spawned!(s, simulators => simulators.write("s1", &"a".repeat(50)));
        let touched = spawned!(s, simulators => simulators.touch_element("s1", "@e1", false));
        sleep(Duration::from_millis(20)).await;
        s.simulators.stop("s1").await;
        for failed in [listed.await.unwrap(), touched.await.unwrap()] {
            assert!(failed.unwrap_err().to_string().contains("no simulator is live"));
        }
        typed.await.unwrap().unwrap();
        assert!(s.shown.screen.acted.borrow().is_empty(), "another session may have the device by now");
        let last = spawned!(s, simulators => simulators.list_elements("s2"));
        sleep(Duration::from_millis(20)).await;
        s.simulators.stop("s2").await;
        assert!(last.await.unwrap().unwrap_err().to_string().contains("no simulator is live"));
        assert_eq!(s.shown.starts.get(), 0);
    })
    .await;
}

#[tokio::test]
async fn takes_the_open_screen_of_a_foldable_for_its_pictures_and_its_films() {
    local(async {
        let screen = |id: u8, width: u32, height: u32| format!("Screen ID: {id}\nScreen Type: Integrated\nPixel Size: {{{width}, {height}}}\n");
        let s = setup().await;
        s.mac.answers.borrow_mut().insert("io", ok(&(screen(1, 1000, 2000) + &screen(3, 2622, 1206))));
        s.start("s1", PRO).await;
        let _ = s.simulators.capture("s1").await;
        assert!(s.mac.was_asked(&format!("io {PRO} screenshot --type=png --display=3 ")), "{:?}", s.mac.asked.borrow());
        s.simulators.act("s1", SimulatorAction::Film).await.unwrap();
        assert_eq!(s.films.borrow()[0].display.as_deref(), Some("3"));
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn folds_an_iphone_duo_and_follows_the_screen_it_then_shows() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        assert!(s.simulators.fold("s1", SimulatorFold::Closed).unwrap_err().to_string().contains("does not fold"));
        settle(|| s.shown.screen.inputs.get() == 1).await;
        s.shown.say(json!({ "width": 1206, "height": 2622, "hingeDegrees": 180 }));
        settle(|| s.state("s1").fold == Some(SimulatorFold::Open)).await;
        s.simulators.fold("s1", SimulatorFold::Open).unwrap();
        let folding = spawned!(s, simulators => simulators.fold_and_wait("s1", SimulatorFold::Closed));
        settle(|| !s.shown.sent().is_empty()).await;
        assert_eq!(s.shown.sent(), [(0x0e, json!({ "pose": "closed" }))], "already open: nothing to do");
        s.shown.say(json!({ "width": 700, "height": 1000, "hingeDegrees": 0 }));
        folding.await.unwrap().unwrap();
        assert_eq!(s.state("s1").size, Some(ScreenSize { width: Num(700.0), height: Num(1000.0) }));
        s.shown.say(json!({ "width": 1206, "height": 2622, "hingeDegrees": 180, "orientation": "landscape_left" }));
        settle(|| s.state("s1").orientation == SimulatorOrientation::LandscapeLeft).await;
        assert_eq!(s.state("s1").size.unwrap().width, Num(1206.0), "the inner screen, its picture turned");
        s.shown.take_sent();
        s.simulators.rotate("s1", None).unwrap();
        s.shown.say(json!({ "width": 1206, "height": 2622, "hingeDegrees": 180, "orientation": "landscape_left" }));
        settle(|| !s.shown.sent().is_empty()).await;
        sleep(Duration::from_millis(20)).await;
        assert_eq!(s.shown.sent(), [(7, json!({ "orientation": "landscape_right" }))]);
        assert_eq!(s.state("s1").orientation, SimulatorOrientation::Portrait, "what is said while it turns is from before");
        s.shown.say(json!({ "width": 700, "height": 1000, "hingeDegrees": 0, "orientation": "portrait" }));
        settle(|| s.state("s1").fold == Some(SimulatorFold::Closed)).await;
        s.shown.say(json!({ "nonsense": true }));
        sleep(Duration::from_millis(20)).await;
        assert_eq!((s.state("s1").fold, s.state("s1").size.unwrap().width), (Some(SimulatorFold::Closed), Num(700.0)));
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn films_the_screen_keeps_one_film_and_leaves_none_on_the_disk() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        assert_eq!(s.simulators.film("s1"), None);
        let film = SimulatorAction::Film;
        s.simulators.act("s1", film.clone()).await.unwrap();
        s.simulators.act("s1", film.clone()).await.unwrap();
        assert_eq!(s.films.borrow().len(), 1, "one at a time");
        assert!(s.state("s1").film.is_some());
        s.simulators.act("s1", SimulatorAction::Cut).await.unwrap();
        let first = s.simulators.film("s1").unwrap();
        assert_eq!((s.state("s1").film, s.state("s1").video.unwrap().size, first.exists()), (None, Num(4.0), true));
        s.simulators.act("s1", film).await.unwrap();
        assert!(!first.exists(), "the one before goes");
        s.simulators.stop("s1").await;
        let second = s.films.borrow()[1].clone();
        settle(|| !second.file.exists()).await;
        assert_eq!((second.stopped.get(), second.file.exists()), (1, false), "the device left while it was filmed");
    })
    .await;
}

#[tokio::test]
async fn asks_for_the_end_of_a_film_once_and_forgets_it_when_the_device_goes_meanwhile() {
    local(async {
        let s = setup_with(Options { hold_films: true, ..Options::default() }).await;
        s.start("s1", PRO).await;
        s.simulators.act("s1", SimulatorAction::Film).await.unwrap();
        let cuts: Vec<_> = (0..2).map(|_| spawned!(s, simulators => simulators.act("s1", SimulatorAction::Cut))).collect();
        settle(|| s.films.borrow()[0].stopped.get() > 0).await;
        assert_eq!(s.films.borrow()[0].stopped.get(), 1);
        assert_eq!(s.state("s1").film.unwrap().phase, shared::types::FilmPhase::Ending);
        s.simulators.stop("s1").await;
        let film = s.films.borrow()[0].clone();
        film.end(true);
        for cut in join_all(cuts).await {
            cut.unwrap().unwrap();
        }
        assert_eq!((s.states.borrow().last(), film.file.exists()), (Some(&None), false), "no simulator comes back, nothing stays on the disk");
    })
    .await;
}

#[tokio::test]
async fn tells_a_film_that_ends_on_its_own_and_ends_one_when_the_screen_changes() {
    local(async {
        let s = setup_with(Options { hold_films: true, film_starts: 200, ..Options::default() }).await;
        let screen = |id: u8, width: u32, height: u32| format!("Screen ID: {id}\nScreen Type: Integrated\nPixel Size: {{{width}, {height}}}\n");
        s.mac.answers.borrow_mut().insert("io", ok(&(screen(1, 1206, 2622) + &screen(3, 2007, 2853))));
        s.start("s1", PRO).await;
        settle(|| s.shown.screen.inputs.get() == 1).await;
        s.simulators.act("s1", SimulatorAction::Film).await.unwrap();
        s.ahead.set(s.ahead.get() + 10_000);
        s.shown.say(json!({ "width": 2007, "height": 2853, "hingeDegrees": 180, "orientation": "landscape_left" }));
        settle(|| s.films.borrow()[0].stopped.get() == 1).await;
        s.films.borrow()[0].end(false);
        settle(|| s.state("s1").film.is_none()).await;
        assert_eq!((s.films.borrow()[0].stopped.get(), s.state("s1").video), (1, None));
        let starting = spawned!(s, simulators => simulators.act("s1", SimulatorAction::Film));
        settle(|| s.films.borrow().len() == 2).await;
        s.shown.say(json!({ "width": 1206, "height": 2622, "hingeDegrees": 0, "orientation": "portrait" }));
        starting.await.unwrap().unwrap();
        settle(|| s.films.borrow()[1].stopped.get() == 1).await;
        assert_eq!(s.films.borrow()[1].stopped.get(), 1, "folded while it started");
        s.films.borrow()[1].end(false);
        settle(|| s.state("s1").film.is_none()).await;
        assert!(!s.films.borrow()[1].file.exists());
        s.simulators.stop("s1").await;
    })
    .await;
}

/// A page's socket, and the server's end of it.
async fn page() -> (WebSocketStream<TcpStream>, WebSocketStream<TcpStream>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (server, client) = join(async { tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap() }, async {
        let stream = TcpStream::connect(address).await.unwrap();
        tokio_tungstenite::client_async(format!("ws://{address}/"), stream).await.unwrap().0
    })
    .await;
    (server, client)
}

#[tokio::test]
async fn gives_the_light_picture_to_who_asks_for_it_the_sharp_one_to_the_others() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let watch = async |quality| {
            let (server, mut client) = page().await;
            let streaming = spawned!(s, simulators => simulators.stream("s1", server, quality));
            let first = client.next().await.unwrap().unwrap().into_data();
            client.close(None).await.unwrap();
            streaming.await.unwrap();
            String::from_utf8_lossy(&first).into_owned()
        };
        assert_eq!((watch(Quality::Auto).await.as_str(), s.light.starts.get()), ("video", 0));
        assert_eq!((watch(Quality::Light).await.as_str(), s.light.starts.get()), ("light video", 1));
        s.shown.screen.flood.set(true);
        s.light.screen.flood.set(true);
        // a page that stops taking for a while: told so when it left the choice to the server
        let stalled = async |quality| {
            let (server, mut client) = page().await;
            let streaming = spawned!(s, simulators => simulators.stream("s1", server, quality));
            client.next().await;
            sleep(Duration::from_millis(100)).await;
            s.ahead.set(s.ahead.get() + 2000);
            let mut heard = 0;
            let mut code = 1000;
            while let Some(Ok(message)) = client.next().await {
                if let Message::Close(frame) = message {
                    code = frame.map_or(1000, |frame| u16::from(frame.code));
                    break;
                }
                heard += message.len();
                // far more than what was waiting on the way
                if heard > 30 * 1024 * 1024 {
                    break;
                }
            }
            drop(client);
            streaming.await.unwrap();
            code
        };
        assert_eq!((stalled(Quality::Auto).await, stalled(Quality::Light).await), (4001, 1000));
        s.simulators.stop("s1").await;
        assert_eq!(s.light.starts.get(), 0, "gone with the last device");
    })
    .await;
}

#[tokio::test]
async fn starts_nothing_for_a_device_that_went_meanwhile_and_keeps_no_connection_to_it() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.light.slow.set(60);
        let (server, mut client) = page().await;
        let watching = spawned!(s, simulators => simulators.stream("s1", server, Quality::Light));
        sleep(Duration::from_millis(5)).await;
        s.simulators.stop("s1").await;
        watching.await.unwrap();
        assert!(matches!(client.next().await, Some(Ok(Message::Close(_))) | None));
        assert_eq!(s.shown.starts.get(), 0);
        s.start("s1", PRO).await;
        settle(|| s.shown.screen.inputs.get() == 1).await;
        s.mac.slow.borrow_mut().insert("io", 60);
        let second = spawned!(s, simulators => simulators.start("s2", PLUS));
        settle(|| s.mac.was_asked(&format!("io {PLUS} enumerate"))).await;
        s.simulators.stop("s2").await;
        second.await.unwrap().unwrap();
        sleep(Duration::from_millis(20)).await;
        assert_eq!(s.shown.screen.inputs.get(), 1);
        s.simulators.stop("s1").await;
        settle(|| s.shown.screen.inputs.get() == 0).await;
        assert_eq!(s.shown.screen.inputs.get(), 0);
    })
    .await;
}

#[tokio::test]
async fn stops_the_pictures_of_a_device_that_leaves() {
    local(async {
        let s = setup().await;
        assert!(s.simulators.watch("s1").await.unwrap().is_none());
        s.start("s1", PRO).await;
        let (kind, left, mut pictures) = s.simulators.watch("s1").await.unwrap().unwrap();
        assert!(kind.starts_with("multipart/x-mixed-replace"));
        assert_eq!(pictures.next().await.as_deref(), Some(&b"--frame"[..]));
        let stopping = spawned!(s, simulators => simulators.stop("s1"));
        left.await;
        stopping.await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn puts_devices_beside_a_sessions_own_which_all_leave_with_it() {
    local(async {
        let s = setup().await;
        assert!(s.simulators.start("s1.1", PLUS).await.unwrap_err().to_string().contains("no device to put another one beside"));
        s.start("s1", PRO).await;
        s.start("s1.1", PLUS).await;
        assert!(s.simulators.start("s1.2", PLUS).await.unwrap_err().to_string().contains("already beside"));
        assert!(s.simulators.start("s1.3", PAD).await.unwrap_err().to_string().contains("unknown device"), "three at most");
        s.start("s1.2", PAD).await;
        assert_eq!(s.simulators.live_of("s1"), ["s1", "s1.1", "s1.2"]);
        assert!(s.simulators.devices().await.unwrap().iter().all(|each| each.session_id.as_deref() == Some("s1")));
        s.simulators.stop("s1.2").await;
        assert_eq!(s.simulators.live_of("s1"), ["s1", "s1.1"], "one beside leaves alone");
        assert_eq!(s.simulators.start_beside("s1", PAD, false).await.unwrap().as_deref(), Some("s1.2"));
        assert_eq!(s.simulators.start_beside("s1", PAD, false).await.unwrap(), None, "no place left");
        assert_eq!(s.simulators.devices().await.unwrap().iter().find(|each| each.last).unwrap().udid, PRO, "the one offered next is the session's own");
        s.simulators.stop("s1").await;
        assert!(s.simulators.states().is_empty() && s.mac.booted().is_empty());

        s.start("s1", PRO).await;
        let (first, second) = join(s.simulators.start_beside("s1", PLUS, false), s.simulators.start_beside("s1", PAD, false)).await;
        let mut places = [first.unwrap().unwrap(), second.unwrap().unwrap()];
        places.sort();
        assert_eq!(places, ["s1.1", "s1.2"]);
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn types_a_us_keyboards_text_as_keys_and_pastes_the_rest() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        let keys = |sent: Vec<(u8, Value)>| sent.into_iter().map(|(_, body)| (body["type"].as_str().unwrap().to_owned(), body["usage"].as_u64().unwrap())).collect::<Vec<_>>();
        let press = |kind: &str, usage| (kind.to_owned(), usage);
        let text = |text: &str| SimulatorInput::Text { text: text.to_owned() };
        s.simulators.input("s1", text("a")).await.unwrap();
        settle(|| s.shown.sent().len() == 2).await;
        assert_eq!(keys(s.shown.take_sent()), [press("down", 4), press("up", 4)]);
        s.simulators.input("s1", text("👍")).await.unwrap();
        settle(|| s.shown.sent().len() == 4).await;
        assert_eq!(*s.mac.inputs.borrow(), ["👍"]);
        assert!(s.mac.was_asked(&format!("xcrun simctl pbcopy {PRO}")));
        assert_eq!(keys(s.shown.take_sent()), [press("down", 0xe3), press("down", 0x19), press("up", 0x19), press("up", 0xe3)]);
        s.simulators.input("s1", SimulatorInput::Key { key: SimulatorKey::Enter }).await.unwrap();
        settle(|| s.shown.sent().len() == 2).await;
        assert_eq!(keys(s.shown.take_sent()), [press("down", 0x28), press("up", 0x28)]);
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn types_with_the_keys_of_the_keyboard_the_device_has() {
    local(async {
        let s = setup().await;
        s.mac.answers.borrow_mut().insert("spawn", ok("(\n    \"fr_FR@sw=AZERTY-French;hw=Automatic;ml=2\",\n    \"en_US@sw=QWERTY;hw=Automatic\"\n)\n"));
        s.start("s1", PRO).await;
        let usages = |sent: Vec<(u8, Value)>| sent.into_iter().map(|(_, body)| body["usage"].as_u64().unwrap()).collect::<Vec<_>>();
        s.simulators.input("s1", SimulatorInput::Text { text: "azé".to_owned() }).await.unwrap();
        settle(|| s.shown.sent().len() == 6).await;
        assert_eq!(usages(s.shown.take_sent()), [0x14, 0x14, 0x1a, 0x1a, 0x1f, 0x1f]);
        s.simulators.input("s1", SimulatorInput::Shortcut { letter: "a".to_owned() }).await.unwrap();
        settle(|| s.shown.sent().len() == 4).await;
        assert_eq!(usages(s.shown.take_sent()), [0xe3, 0x14, 0x14, 0xe3]);
        assert!(s.mac.inputs.borrow().is_empty());
        s.simulators.stop("s1").await;
    })
    .await;
}

/// a layout read a while ago is read again, and the keys do not wait for that: they go with the one already known
#[tokio::test]
async fn keys_do_not_wait_for_the_keyboard_to_be_read_again() {
    local(async {
        let s = setup().await;
        let keyboard = |name: &str| ok(&format!("(\n    \"{name};hw=Automatic\"\n)\n"));
        s.mac.answers.borrow_mut().insert("spawn", keyboard("fr_FR@sw=AZERTY-French"));
        s.start("s1", PRO).await;
        let typed = async || {
            s.simulators.input("s1", SimulatorInput::Text { text: "a".to_owned() }).await.unwrap();
            settle(|| s.shown.sent().len() == 2).await;
            s.shown.take_sent()[0].1["usage"].as_u64().unwrap()
        };
        assert_eq!(typed().await, 0x14, "where AZERTY has its a");
        s.mac.answers.borrow_mut().insert("spawn", keyboard("en_US@sw=QWERTY"));
        s.ahead.set(s.ahead.get() + 10_000);
        assert_eq!(typed().await, 0x14, "the layout known goes while the new one is read");
        assert_eq!(typed().await, 0x04, "then the new one");
        s.simulators.stop("s1").await;
    })
    .await;
}

#[tokio::test]
async fn shows_the_user_where_the_agent_touches_never_where_they_do() {
    local(async {
        let s = setup().await;
        s.start("s1", PRO).await;
        s.simulators.input("s1", touch(TouchType::Begin, 0.1, 0.1)).await.unwrap();
        assert_eq!(s.state("s1").pointer, None);
        s.simulators.touch("s1", 0.4, 0.6, Duration::from_millis(5)).await.unwrap();
        let state = s.state("s1");
        assert_eq!((state.act, state.pointer), (Some(SimulatorAct::Touch), Some(SimulatorPointer { x: Num(0.4), y: Num(0.6), touches: Num(1.0) })));
        settle(|| s.shown.sent().len() == 3).await;
        assert_eq!(s.shown.sent()[1..].iter().map(|(_, body)| body["type"].as_str().unwrap()).collect::<Vec<_>>(), ["begin", "end"]);
        s.simulators.stop("s1").await;
        assert!(s.simulators.touch("s1", 0.4, 0.6, Duration::ZERO).await.unwrap_err().to_string().contains("no simulator"));
    })
    .await;
}

#[test]
fn keeps_the_places_of_a_sessions_devices() {
    assert_eq!((simulator_id("s1", 0), simulator_id("s1", 2)), ("s1".to_owned(), "s1.2".to_owned()));
    assert_eq!((session_of_simulator("s1.2"), place_of_simulator("s1.2"), place_of_simulator("s1"), place_of_simulator("s1.x")), ("s1", Some(2), Some(0), None));
}
