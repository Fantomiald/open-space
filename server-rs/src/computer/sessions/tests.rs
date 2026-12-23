//! Carried over from server/computer.test.ts. Nothing here touches the Mac: fake-computer.mjs stands in for the driver
//! and for the watcher, on the computer's own node.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_util::future::LocalBoxFuture;
use futures_util::{FutureExt, StreamExt};
use serde_json::{Value, json};
use shared::types::{ComputerAnswer, ComputerApp, ComputerHidden, ComputerMissing, ComputerPhase, ComputerReason, ComputerState, ComputerSupport};
use tempfile::TempDir;
use tokio::task::{JoinHandle, LocalSet, spawn_local};
use tokio::time::sleep;

use crate::base::environment::{self, Environment};

use super::super::driver::{Button, Click, Direction, Done, Driver, DriverElement, DriverError, DriverReason, Look, Permission, Permissions, Scroll};
use super::super::rules::gate::{Bounds, Front, Point, Reading, Refusal, ScreenElement, ScreenWindow};
use super::super::rules::watch::ComputerWatch;
use super::*;

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../server/fixtures/fake-computer.mjs");

type App = (&'static str, &'static str);
const EDIT: App = ("com.apple.TextEdit", "TextEdit");
const SAFARI: App = ("com.apple.Safari", "Safari");
const TERMINAL: App = ("com.apple.Terminal", "Terminal");
const ATRIUM: App = ("io.github.fantomiald.open-space", "Atrium");

fn app((bundle_id, name): App) -> ComputerApp {
    ComputerApp { bundle_id: bundle_id.into(), name: name.into() }
}

fn window_of((bundle_id, name): App, pid: i64, id: i64) -> Value {
    json!({ "id": id, "pid": pid, "bundleId": bundle_id, "owner": name, "layer": 0, "bounds": { "x": 100, "y": 100, "width": 800, "height": 600 } })
}

/// The fake screen with this app in front.
fn in_front_as(app: App, pid: i64, id: i64) -> Value {
    json!({ "front": { "pid": pid, "bundleId": app.0, "name": app.1 }, "windows": [window_of(app, pid, id)] })
}

fn in_front(app: App) -> Value {
    in_front_as(app, 601, 61)
}

fn open(name: &str) -> ComputerRequest {
    ComputerRequest::Open { app: name.into() }
}

fn click(x: f64, y: f64) -> ComputerRequest {
    ComputerRequest::Click { x, y, button: Button::Left, double: false }
}

fn typed(text: &str) -> ComputerRequest {
    ComputerRequest::Type { text: text.into() }
}

fn press(keys: &[&str]) -> ComputerRequest {
    ComputerRequest::Press { keys: keys.iter().map(|&key| key.to_owned()).collect() }
}

fn scroll_down() -> ComputerRequest {
    ComputerRequest::Scroll { direction: Direction::Down, amount: None, x: None, y: None }
}

fn blocked(why: Blocked) -> ComputerOutcome {
    ComputerOutcome::Blocked { why, app: None, typed: 0 }
}

fn rules(why: Refusal) -> ComputerOutcome {
    blocked(Blocked::Rules(why))
}

fn refused(of: App) -> ComputerOutcome {
    ComputerOutcome::Refused { app: app(of), typed: 0 }
}

fn waiting(on: WaitingFor, holder: &str, of: Option<App>) -> ComputerOutcome {
    ComputerOutcome::Waiting { on, holder: Some(holder.into()), app: of.map(app), typed: 0 }
}

struct Done1 {
    app: Option<ComputerApp>,
    confirmed: bool,
    picture: Option<Rc<Picture>>,
    hidden: Option<ComputerHidden>,
    unread: bool,
}

#[track_caller]
fn ok(outcome: ComputerOutcome) -> Done1 {
    match outcome {
        ComputerOutcome::Ok { app, confirmed, picture, hidden, unread } => Done1 { app, confirmed, picture, hidden, unread },
        other => panic!("not done: {other:?}"),
    }
}

type InFront = Rc<dyn Fn() -> bool>;
type Clock = Rc<dyn Fn() -> f64>;
type Types = Rc<dyn Fn(&str) -> bool>;
type Opened = Rc<dyn Fn(&str)>;
type Looked = Rc<dyn Fn(Look) -> Look>;
type Watch = Box<dyn FnOnce(OnReading) -> Box<dyn Watcher>>;
type Heard = Rc<dyn Fn(&ComputerState)>;

/// The server around Computers, as a test sets it.
struct Server {
    plan_mode: Cell<bool>,
    atrium_in_front: RefCell<InFront>,
    now: RefCell<Option<Clock>>,
    interrupted: RefCell<Vec<String>>,
    interrupt_hangs: Cell<bool>,
    states: RefCell<HashMap<String, Option<ComputerState>>>,
    /// run at each news of a state
    heard: RefCell<Option<Heard>>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            plan_mode: Cell::new(false),
            atrium_in_front: RefCell::new(Rc::new(|| false)),
            now: RefCell::new(None),
            interrupted: RefCell::default(),
            interrupt_hangs: Cell::new(false),
            states: RefCell::default(),
            heard: RefCell::new(None),
        }
    }
}

impl ComputerServer for Server {
    fn plan_mode(&self, _: &str) -> bool {
        self.plan_mode.get()
    }

    fn atrium_in_front(&self) -> bool {
        let in_front = self.atrium_in_front.borrow().clone();
        in_front()
    }

    fn interrupt(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        self.interrupted.borrow_mut().push(session_id.to_owned());
        if self.interrupt_hangs.get() { futures_util::future::pending().boxed_local() } else { futures_util::future::ready(Ok(())).boxed_local() }
    }

    fn on_state(&self, session_id: &str, state: Option<&ComputerState>) {
        self.states.borrow_mut().insert(session_id.to_owned(), state.cloned());
        let heard = self.heard.borrow().clone();
        if let (Some(heard), Some(state)) = (heard, state) {
            heard(state);
        }
    }

    fn host(&self) -> String {
        "Atrium".into()
    }

    fn find_app<'a>(&'a self, name: &'a str) -> LocalBoxFuture<'a, AppSearch> {
        let found = [EDIT, SAFARI, TERMINAL].into_iter().find(|each| each.1 == name);
        let search = found.map_or_else(|| AppSearch::Close(vec!["TextEdit".into()]), |each| AppSearch::App(app(each)));
        futures_util::future::ready(search).boxed_local()
    }

    fn now(&self) -> f64 {
        let clock = self.now.borrow().clone();
        clock.map_or_else(|| jiff::Timestamp::now().as_millisecond() as f64, |clock| clock())
    }

    fn log(&self, _: &str, _: &str) {}
}

/// What a test changes of the driver that drives the fake.
#[derive(Default)]
struct Hooks {
    slow_start: Cell<bool>,
    /// what `type` answers: confirmed or not, without typing
    types: RefCell<Option<Types>>,
    presses: Cell<bool>,
    opened: RefCell<Option<Opened>>,
    looked: RefCell<Option<Looked>>,
}

struct Hooked {
    real: Rc<dyn Driver>,
    hooks: Rc<Hooks>,
}

impl Driver for Hooked {
    fn alive(&self) -> bool {
        self.real.alive()
    }

    fn permissions(&self) -> LocalBoxFuture<'_, Result<Permissions, DriverError>> {
        self.real.permissions()
    }

    fn look(&self, window_id: i64) -> LocalBoxFuture<'_, Result<Look, DriverError>> {
        Box::pin(async move {
            let seen = self.real.look(window_id).await?;
            let hook = self.hooks.looked.borrow().clone();
            Ok(match hook {
                Some(hook) => hook(seen),
                None => seen,
            })
        })
    }

    fn click(&self, click: Click) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        self.real.click(click)
    }

    fn type_text(&self, window_id: i64, text: String) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        let hook = self.hooks.types.borrow().clone();
        match hook {
            Some(hook) => futures_util::future::ready(Ok(Done { confirmed: hook(&text) })).boxed_local(),
            None => self.real.type_text(window_id, text),
        }
    }

    fn press(&self, window_id: i64, keys: Vec<String>) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        if self.hooks.presses.get() {
            return futures_util::future::ready(Ok(Done { confirmed: true })).boxed_local();
        }
        self.real.press(window_id, keys)
    }

    fn scroll(&self, scroll: Scroll) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        self.real.scroll(scroll)
    }

    fn open<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Result<(), DriverError>> {
        Box::pin(async move {
            self.real.open(bundle_id).await?;
            let hook = self.hooks.opened.borrow().clone();
            if let Some(hook) = hook {
                hook(bundle_id);
            }
            Ok(())
        })
    }

    fn kill(&self) {
        self.real.kill();
    }
}

struct Wrapped {
    real: MacDriver,
    hooks: Rc<Hooks>,
}

impl ComputerDriver for Wrapped {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        self.real.installed()
    }

    fn install(&self) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.real.install()
    }

    fn start(&self) -> LocalBoxFuture<'_, Result<Rc<dyn Driver>, DriverError>> {
        Box::pin(async move {
            if self.hooks.slow_start.get() {
                sleep(Duration::from_secs(1)).await;
            }
            let real = self.real.start().await?;
            Ok(Rc::new(Hooked { real, hooks: self.hooks.clone() }) as Rc<dyn Driver>)
        })
    }

    fn ask(&self, permission: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.real.ask(permission)
    }

    fn open_pane(&self, permission: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        self.real.open_pane(permission)
    }
}

/// What a test gives in place of the usual.
struct Over {
    limits: Limits,
    support: ComputerSupport,
    driver: Option<Rc<dyn ComputerDriver>>,
    watch: Option<Watch>,
    folder: Option<PathBuf>,
    server: Rc<Server>,
    hooks: Rc<Hooks>,
}

impl Default for Over {
    fn default() -> Self {
        Self {
            // no time for the hand to settle, but in the tests about it
            limits: Limits { settle: Duration::ZERO, ..Limits::default() },
            support: ComputerSupport::Yes,
            driver: None,
            watch: None,
            folder: None,
            server: Rc::default(),
            hooks: Rc::default(),
        }
    }
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn waits(millis: u64) -> Over {
    let mut over = Over::default();
    over.limits.wait = ms(millis);
    over
}

fn looks(millis: u64) -> Over {
    let mut over = Over::default();
    over.limits.look = ms(millis);
    over
}

/// A Computers over the fake, and what it did. Session `a` is turned on, the others by the test.
#[derive(Clone)]
struct At {
    mac: Rc<Computers>,
    fake: PathBuf,
    folder: PathBuf,
    server: Rc<Server>,
    hooks: Rc<Hooks>,
    _root: Rc<TempDir>,
}

async fn computer(over: Over) -> At {
    let root = Rc::new(tempfile::tempdir().unwrap());
    let fake = root.path().join("fake");
    let folder = over.folder.unwrap_or_else(|| root.path().join("computer"));
    fs::create_dir_all(&fake).unwrap();
    let mut env: Environment = environment::current();
    env.insert("OFFICE_COMPUTER_DRIVER".into(), FAKE.into());
    env.insert("OFFICE_COMPUTER_WATCH".into(), FAKE.into());
    env.insert("FAKE_COMPUTER".into(), fake.to_str().unwrap().into());
    let mut real = MacDriver::new(&folder, env.clone());
    // never the account's own home, even in the fake
    real.options.home = fake.join("account");
    let driver = over.driver.unwrap_or_else(|| Rc::new(Wrapped { real, hooks: over.hooks.clone() }));
    let watch = over.watch.unwrap_or_else(|| Box::new(move |on_reading| Box::new(ComputerWatch::new(on_reading, env)) as Box<dyn Watcher>));
    let mac = Computers::new(ComputersDeps { folder: folder.clone(), driver, watch, support: over.support, server: over.server.clone(), limits: over.limits });
    let at = At { mac, fake, folder, server: over.server, hooks: over.hooks, _root: root };
    at.mac.turn_on("a").await;
    at
}

impl At {
    fn all(&self) -> Vec<Value> {
        let written = fs::read_to_string(self.fake.join("actions.jsonl")).unwrap_or_default();
        written.lines().filter(|line| !line.is_empty()).map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    fn screen(&self, value: Value) {
        fs::write(self.fake.join("screen.json"), value.to_string()).unwrap();
    }

    /// what was done on the screen: not the looks, nor the test's own moves of the pointer
    fn done(&self) -> Vec<Value> {
        self.all().into_iter().filter(|each| each["tool"] != "see" && each["tool"] != "user").collect()
    }

    fn tools(&self) -> Vec<String> {
        self.done().iter().map(|each| each["tool"].as_str().unwrap().to_owned()).collect()
    }

    fn last(&self) -> Value {
        self.done().pop().unwrap()
    }

    fn looks(&self) -> usize {
        self.all().iter().filter(|each| each["tool"] == "see").count()
    }

    /// the user moves the mouse
    fn moves(&self, x: f64, y: f64) {
        let mut file = fs::OpenOptions::new().append(true).create(true).open(self.fake.join("actions.jsonl")).unwrap();
        writeln!(file, "{}", json!({ "tool": "user", "at": { "x": x, "y": y } })).unwrap();
    }

    fn driver_pid(&self) -> u64 {
        let started: Value = serde_json::from_str(&fs::read_to_string(self.fake.join("driver.json")).unwrap()).unwrap();
        started["pid"].as_u64().unwrap()
    }

    fn state_of(&self, id: &str) -> ComputerState {
        self.mac.state(id).unwrap()
    }

    fn state(&self) -> ComputerState {
        self.state_of("a")
    }

    /// An action under way, to do something else meanwhile.
    fn start(&self, id: &str, request: ComputerRequest) -> JoinHandle<ComputerOutcome> {
        let (mac, id) = (self.mac.clone(), id.to_owned());
        spawn_local(async move { mac.act(&id, request).await })
    }

    async fn act(&self, request: ComputerRequest) -> ComputerOutcome {
        self.mac.act("a", request).await
    }

    async fn card_of(&self, id: &str) -> shared::types::ComputerCard {
        until(|| self.mac.state(id).is_some_and(|state| state.card.is_some())).await;
        self.state_of(id).card.unwrap()
    }

    async fn card(&self) -> shared::types::ComputerCard {
        self.card_of("a").await
    }

    async fn answer_of(&self, answer: ComputerAnswer, id: &str) {
        let card = self.card_of(id).await;
        self.mac.answer(id, &card.id, answer);
    }

    async fn allow(&self) {
        self.answer_of(ComputerAnswer::Allow, "a").await;
    }

    async fn refuse(&self) {
        self.answer_of(ComputerAnswer::Refuse, "a").await;
    }

    /// turns a session on and has TextEdit agreed and opened
    async fn opened_by(&self, id: &str) {
        if !self.mac.state(id).is_some_and(|state| state.on) {
            self.mac.turn_on(id).await;
        }
        let opening = self.start(id, open("TextEdit"));
        self.answer_of(ComputerAnswer::Allow, id).await;
        let mut opened = opening.await.unwrap();
        // on a loaded machine the answer may come after a short wait is over: the next call takes it
        if matches!(opened, ComputerOutcome::Waiting { .. }) {
            opened = self.mac.act(id, open("TextEdit")).await;
        }
        ok(opened);
    }

    async fn opened(&self) {
        self.opened_by("a").await;
    }
}

async fn pause(millis: u64) {
    sleep(ms(millis)).await;
}

async fn until_within(millis: u64, done: impl Fn() -> bool) {
    let limit = Instant::now() + ms(millis);
    loop {
        // looked at once more after the limit: a look may itself take long on a loaded machine
        let late = Instant::now() >= limit;
        if done() {
            return;
        }
        assert!(!late, "timed out");
        pause(10).await;
    }
}

async fn until(done: impl Fn() -> bool) {
    until_within(5000, done).await;
}

/// Asked of node, the same on both systems.
fn signal(pid: u64, signal: &str) -> bool {
    let code = "process.kill(+process.argv[1], process.argv[2] === '0' ? 0 : process.argv[2])";
    Command::new("node").args(["-e", code, &pid.to_string(), signal]).stderr(Stdio::null()).status().unwrap().success()
}

fn alive(pid: u64) -> bool {
    signal(pid, "0")
}

/// The outcome of a call that must end within a second, and how it ended.
async fn quickly(call: JoinHandle<ComputerOutcome>) -> ComputerOutcome {
    tokio::time::timeout(ms(1000), call).await.expect("still waiting after 1 s").unwrap()
}

/// A test on the server's one thread; every Computers it made is shut down at its end.
async fn local(test: impl Future<Output = Vec<At>>) {
    LocalSet::new()
        .run_until(async {
            for at in test.await {
                at.mac.shutdown();
            }
        })
        .await;
}

/// A page watching the picture: what it was sent.
struct Page {
    viewer: Viewer,
    sent: Vec<u8>,
    ended: bool,
}

impl Page {
    fn of(at: &At, device: Option<&str>) -> Self {
        Self { viewer: at.mac.watch("a", device.map(str::to_owned)).expect("the session is on"), sent: Vec::new(), ended: false }
    }

    /// Reads what is there now.
    fn read(&mut self) -> &[u8] {
        while let Some(chunk) = self.viewer.next().now_or_never() {
            match chunk {
                Some(chunk) => self.sent.extend_from_slice(&chunk),
                None => {
                    self.ended = true;
                    break;
                }
            }
        }
        &self.sent
    }

    fn pictures(&mut self) -> usize {
        self.read().windows(4).filter(|each| *each == b"\x89PNG").count()
    }

    fn ended(&mut self) -> bool {
        self.read();
        self.ended
    }
}

// ── the switch and the agreements ──

/// does nothing for a session that has it off
#[tokio::test]
async fn does_nothing_for_a_session_that_has_it_off() {
    local(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.mac.act("b", ComputerRequest::Look).await, ComputerOutcome::Off);
        assert_eq!(at.mac.state("b"), None);
        assert_eq!(at.state().phase, ComputerPhase::Ready);
        vec![at]
    })
    .await;
}

/// asks for the first action in an app, and not for the second
#[tokio::test]
async fn asks_for_the_first_action_in_an_app_and_not_for_the_second() {
    local(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        assert_eq!((&card.app, card.once, &card.reason), (&app(EDIT), false, &ComputerReason::New));
        assert_eq!(at.state().phase, ComputerPhase::Waiting);
        assert!(at.done().is_empty());
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        let opened = ok(opening.await.unwrap());
        assert_eq!(opened.app, Some(app(EDIT)));
        let picture = opened.picture.unwrap();
        assert_eq!(picture.kind, "image/png");
        assert_eq!((picture.size.width, picture.size.height), (400.0, 300.0));
        assert!(!picture.data.is_empty());
        let state = at.state();
        assert_eq!((state.card, state.phase, state.holder.as_deref(), state.app), (None, ComputerPhase::Acting, Some("a"), Some(app(EDIT))));
        let done: Vec<Value> = at.done().iter().map(|each| json!([each["tool"], each["args"]])).collect();
        assert_eq!(done, [json!(["open", ["-b", EDIT.0]])]);

        ok(at.act(click(10.0, 20.0)).await);
        // from the pixels of the picture to the screen's points
        assert_eq!(at.last()["at"], json!({ "x": 120, "y": 140 }));
        ok(at.act(typed("Héllo 🙂")).await);
        assert_eq!(at.last()["args"]["text"], "Héllo 🙂");
        assert_eq!(at.last()["args"]["window_id"], 41);
        ok(at.act(press(&["cmd+b"])).await);
        ok(at.act(scroll_down()).await);
        // without a point, the middle of the window
        assert_eq!(at.done()[at.done().len() - 2]["at"], json!({ "x": 500, "y": 400 }));
        assert_eq!(at.tools(), ["open", "click", "type", "press", "move", "scroll"]);
        assert_eq!(at.state().card, None);
        vec![at]
    })
    .await;
}

/// records nothing when the user refuses, and asks again the next time
#[tokio::test]
async fn records_nothing_when_the_user_refuses_and_asks_again_the_next_time() {
    local(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        at.refuse().await;
        assert_eq!(opening.await.unwrap(), refused(EDIT));
        assert!(at.done().is_empty());
        assert_eq!(at.looks(), 0);
        let again = at.start("a", open("TextEdit"));
        at.refuse().await;
        again.await.unwrap();
        assert!(at.done().is_empty());
        vec![at]
    })
    .await;
}

/// ignores an answer to another card
#[tokio::test]
async fn ignores_an_answer_to_another_card() {
    local(async {
        let at = computer(Over::default()).await;
        let _opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        at.mac.answer("a", "old-card", ComputerAnswer::Allow);
        assert_eq!(at.state().card.unwrap().id, card.id);
        vec![at]
    })
    .await;
}

/// asks for the app another one put in front between two actions
#[tokio::test]
async fn asks_for_the_app_another_one_put_in_front_between_two_actions() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(in_front(SAFARI));
        let typing = at.start("a", typed("x"));
        assert_eq!(at.card().await.app, app(SAFARI));
        assert_eq!(at.tools(), ["open"]);
        at.refuse().await;
        assert_eq!(typing.await.unwrap(), refused(SAFARI));
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// judges again after the card: the app in front changed meanwhile
#[tokio::test]
async fn judges_again_after_the_card_the_app_in_front_changed_meanwhile() {
    local(async {
        let at = computer(Over::default()).await;
        let typing = at.start("a", typed("x"));
        let card = at.card().await;
        assert_eq!(card.app, app(EDIT));
        at.screen(in_front(SAFARI));
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        until(|| at.state().card.is_some_and(|card| card.app.name == "Safari")).await;
        // TextEdit was brought forward, nothing was typed
        assert_eq!(at.tools(), ["open"]);
        at.refuse().await;
        typing.await.unwrap();
        vec![at]
    })
    .await;
}

/// asks a terminal at each action, for that action only
#[tokio::test]
async fn asks_a_terminal_at_each_action_for_that_action_only() {
    local(async {
        let at = computer(waits(400)).await;
        at.screen(in_front(TERMINAL));
        let first = at.start("a", typed("ls"));
        let card = at.card().await;
        assert_eq!((card.once, &card.reason), (true, &ComputerReason::Terminal));
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        ok(first.await.unwrap());
        assert_eq!(at.tools(), ["open", "type"]);
        assert!(matches!(at.act(typed("ls")).await, ComputerOutcome::Waiting { .. }));
        // the yes to that card is for what was asked, not for another action
        at.mac.answer("a", &at.state().card.unwrap().id, ComputerAnswer::Allow);
        assert!(matches!(at.act(typed("rm")).await, ComputerOutcome::Waiting { .. }));
        assert_eq!(at.tools(), ["open", "type"]);
        vec![at]
    })
    .await;
}

/// keeps the card when the wait is over, and takes the answer at the next call
#[tokio::test]
async fn keeps_the_card_when_the_wait_is_over_and_takes_the_answer_at_the_next_call() {
    local(async {
        let at = computer(waits(400)).await;
        assert_eq!(at.act(open("TextEdit")).await, waiting(WaitingFor::Card, "a", Some(EDIT)));
        assert!(at.state().card.is_some());
        at.refuse().await;
        assert_eq!(at.act(open("TextEdit")).await, refused(EDIT));
        assert_eq!(at.state().card, None);
        assert!(matches!(at.act(open("TextEdit")).await, ComputerOutcome::Waiting { .. }));
        at.allow().await;
        ok(at.act(open("TextEdit")).await);
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// refuses an app it cannot name for sure, with the close ones
#[tokio::test]
async fn refuses_an_app_it_cannot_name_for_sure_with_the_close_ones() {
    local(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.act(open("Text")).await, ComputerOutcome::UnknownApp { close: vec!["TextEdit".into()] });
        assert!(at.done().is_empty());
        vec![at]
    })
    .await;
}

/// only looks in plan mode
#[tokio::test]
async fn only_looks_in_plan_mode() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.server.plan_mode.set(true);
        ok(at.act(ComputerRequest::Look).await);
        assert_eq!(at.act(click(1.0, 1.0)).await, rules(Refusal::PlanMode));
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// clicks only inside the picture of the window in front
#[tokio::test]
async fn clicks_only_inside_the_picture_of_the_window_in_front() {
    local(async {
        let at = computer(Over::default()).await;
        at.screen(in_front(SAFARI));
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::NoPicture));
        at.screen(json!({}));
        at.opened().await;
        for (x, y) in [(-1.0, 0.0), (400.0, 0.0), (0.0, 300.0), (f64::NAN, 0.0)] {
            assert_eq!(at.act(click(x, y)).await, blocked(Blocked::Outside));
        }
        // another window of the same app took its place
        at.screen(json!({ "windows": [window_of(EDIT, 501, 42)] }));
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::StalePicture));
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// says a text is confirmed only when each of its parts was
#[tokio::test]
async fn says_a_text_is_confirmed_only_when_each_of_its_parts_was() {
    local(async {
        // a driver that could tell what some of the keys did: not the first ones
        let over = Over::default();
        over.hooks.types.replace(Some(Rc::new(|text: &str| text != "a")));
        over.hooks.presses.set(true);
        let at = computer(over).await;
        at.opened().await;
        assert!(ok(at.act(typed("b\tb")).await).confirmed);
        assert!(!ok(at.act(typed("a\tb")).await).confirmed);
        vec![at]
    })
    .await;
}

/// judges each part of a text on its own: a tab or a return may lead anywhere
#[tokio::test]
async fn judges_each_part_of_a_text_on_its_own_a_tab_or_a_return_may_lead_anywhere() {
    local(async {
        let judged = Rc::new(Cell::new(0));
        let from = Rc::new(Cell::new(u32::MAX));
        let over = waits(1500);
        let (count, limit) = (judged.clone(), from.clone());
        over.server.atrium_in_front.replace(Rc::new(move || {
            count.set(count.get() + 1);
            count.get() > limit.get()
        }));
        let at = computer(over).await;
        at.opened().await;
        ok(at.act(typed("name\tsecret\r\n")).await);
        let done: Vec<Value> =
            at.done()[1..].iter().map(|each| json!([each["tool"], if each["args"]["text"].is_null() { &each["args"]["keys"] } else { &each["args"]["text"] }])).collect();
        assert_eq!(done, [json!(["type", "name"]), json!(["press", ["tab"]]), json!(["type", "secret"]), json!(["press", ["return"]])]);
        // from the second part on, a page of Atrium is in front: it is asked about, the rest is not typed
        from.set(judged.get() + 1);
        let half = at.act(typed("one\ntwo")).await;
        assert_eq!(half, ComputerOutcome::Waiting { on: WaitingFor::Card, holder: Some("a".into()), app: Some(app(EDIT)), typed: 3 });
        assert_eq!(at.last()["args"]["text"], "one");
        vec![at]
    })
    .await;
}

// ── the user in Atrium: a click or a message is not another app ──

/// As a Mac: `open` brings the app in front, and Atrium's page has the focus only while Atrium is there.
struct Front1 {
    at: At,
    front: Rc<Cell<App>>,
}

impl std::ops::Deref for Front1 {
    type Target = At;

    fn deref(&self) -> &At {
        &self.at
    }
}

fn show(fake: &Path, front: &Cell<App>, shown: App) {
    front.set(shown);
    let screen = if shown == EDIT { json!({}) } else { in_front(shown) };
    fs::write(fake.join("screen.json"), screen.to_string()).unwrap();
}

impl Front1 {
    fn show(&self, shown: App) {
        show(&self.at.fake, &self.front, shown);
    }

    /// What was done since `from`, an `open` with its app.
    fn opens(&self, from: usize) -> Vec<String> {
        self.done()[from..]
            .iter()
            .map(|each| {
                let tool = each["tool"].as_str().unwrap();
                if tool == "open" { format!("open {}", each["args"].as_array().unwrap().last().unwrap().as_str().unwrap()) } else { tool.to_owned() }
            })
            .collect()
    }
}

async fn mac(over: Over) -> Front1 {
    let front = Rc::new(Cell::new(EDIT));
    let seen = front.clone();
    over.server.atrium_in_front.replace(Rc::new(move || seen.get() == ATRIUM));
    let at = computer(over).await;
    let (fake, shown) = (at.fake.clone(), front.clone());
    at.hooks.opened.replace(Some(Rc::new(move |bundle_id: &str| {
        show(&fake, &shown, [EDIT, TERMINAL, ATRIUM].into_iter().find(|each| each.0 == bundle_id).unwrap());
    })));
    Front1 { at, front }
}

fn open_of(app: App) -> String {
    format!("open {}", app.0)
}

/// goes on in its app on the next turn, with no card for Atrium
#[tokio::test]
async fn goes_on_in_its_app_on_the_next_turn_with_no_card_for_atrium() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        at.mac.turn_ended("a");
        for request in [typed("two"), ComputerRequest::Look] {
            at.show(ATRIUM);
            let from = at.done().len();
            assert_eq!(ok(at.act(request).await).app, Some(app(EDIT)));
            assert_eq!(at.state().card, None);
            assert_eq!(at.opens(from)[0], open_of(EDIT));
        }
        vec![at.at]
    })
    .await;
}

/// goes on in its app after “Let it go on”
#[tokio::test]
async fn goes_on_in_its_app_after_let_it_go_on() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        pause(300).await;
        at.moves(900.0, 700.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        let held = at.start("a", typed("second"));
        at.show(ATRIUM);
        let from = at.done().len();
        at.mac.resume();
        ok(held.await.unwrap());
        assert_eq!(at.opens(from), [open_of(EDIT), "type".into()]);
        vec![at.at]
    })
    .await;
}

/// asks about an app it asks each time by that app’s name
#[tokio::test]
async fn asks_about_an_app_it_asks_each_time_by_that_apps_name() {
    local(async {
        let at = mac(Over::default()).await;
        let opening = at.start("a", open("Terminal"));
        at.allow().await;
        ok(opening.await.unwrap());
        at.show(ATRIUM);
        let typing = at.start("a", typed("ls"));
        assert_eq!(at.card().await.app, app(TERMINAL));
        at.refuse().await;
        assert_eq!(typing.await.unwrap(), refused(TERMINAL));
        vec![at.at]
    })
    .await;
}

// ── a password field with the focus: nothing is opened or brought to the front ──

fn locked() -> ComputerOutcome {
    rules(Refusal::Password)
}

fn on_field(at: &Front1, secure: bool) {
    at.show(ATRIUM);
    let mut screen = in_front(ATRIUM);
    screen["secure"] = json!(secure);
    at.screen(screen);
}

/// does not go back to its app, for any action, and does once the field is left
#[tokio::test]
async fn does_not_go_back_to_its_app_for_any_action_and_does_once_the_field_is_left() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        ok(at.act(ComputerRequest::Look).await);
        at.mac.turn_ended("a");
        on_field(&at, true);
        let from = at.done().len();
        for request in [typed("two"), press(&["return"]), ComputerRequest::Look, scroll_down()] {
            assert_eq!(at.act(request.clone()).await, locked(), "{request:?}");
            assert_eq!(at.state().card, None, "{request:?}");
        }
        assert!(at.opens(from).is_empty());
        on_field(&at, false);
        ok(at.act(typed("two")).await);
        assert_eq!(at.opens(from), [open_of(EDIT), "type".into()]);
        vec![at.at]
    })
    .await;
}

/// keeps the yes of a card until the field is left, then brings the app back
#[tokio::test]
async fn keeps_the_yes_of_a_card_until_the_field_is_left_then_brings_the_app_back() {
    local(async {
        let mut made = Vec::new();
        for (request, tool) in [(typed("two"), "type"), (scroll_down(), "scroll")] {
            let at = mac(Over::default()).await;
            let first = at.start("a", request.clone());
            at.card().await;
            on_field(&at, true);
            at.allow().await;
            assert_eq!(first.await.unwrap(), locked(), "{tool}");
            assert_eq!(at.act(request.clone()).await, locked(), "{tool}");
            assert_eq!(at.state().card, None, "{tool}");
            assert!(at.done().is_empty(), "{tool}");
            on_field(&at, false);
            ok(at.act(request).await);
            assert_eq!(at.state().card, None, "{tool}");
            // the fake records the pointer's move before a scroll
            let done: Vec<String> = at.opens(0).into_iter().filter(|each| each != "move").collect();
            assert_eq!(done, [open_of(EDIT), tool.into()]);
            made.push(at.at);
        }
        made
    })
    .await;
}

/// opens no app
#[tokio::test]
async fn opens_no_app() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        at.mac.turn_ended("a");
        on_field(&at, true);
        let from = at.done().len();
        assert_eq!(at.act(open("TextEdit")).await, locked());
        assert_eq!(at.act(open("Terminal")).await, locked());
        assert_eq!(at.state().card, None);
        assert!(at.opens(from).is_empty());
        on_field(&at, false);
        ok(at.act(open("TextEdit")).await);
        assert_eq!(at.opens(from), [open_of(EDIT)]);
        vec![at.at]
    })
    .await;
}

// ── the rules come before the app is brought back: nothing is opened that they refuse or ask about ──

fn window_in(bundle_id: &'static str, owner: &'static str, layer: i64) -> Value {
    let mut window = window_of((bundle_id, owner), 77, 77);
    window["layer"] = json!(layer);
    window
}

/// The user in Atrium, with these windows over it.
fn under(at: &Front1, over: &[Value]) {
    at.show(ATRIUM);
    let mut screen = in_front(ATRIUM);
    let mut windows = over.to_vec();
    windows.push(window_of(ATRIUM, 601, 61));
    screen["windows"] = json!(windows);
    at.screen(screen);
}

async fn opened_terminal(at: &Front1) {
    let opening = at.start("a", open("Terminal"));
    at.allow().await;
    ok(opening.await.unwrap());
}

async fn terminal_asked(request: ComputerRequest, then: &[&str]) -> At {
    let at = mac(Over::default()).await;
    opened_terminal(&at).await;
    under(&at, &[]);
    let from = at.done().len();
    let no = at.start("a", request.clone());
    let card = at.card().await;
    assert_eq!((&card.app, card.once, &card.reason), (&app(TERMINAL), true, &ComputerReason::Terminal));
    assert!(at.opens(from).is_empty());
    at.refuse().await;
    assert_eq!(no.await.unwrap(), refused(TERMINAL));
    assert!(at.opens(from).is_empty());

    let yes = at.start("a", request);
    at.card().await;
    assert!(at.opens(from).is_empty());
    at.allow().await;
    assert_eq!(ok(yes.await.unwrap()).app, Some(app(TERMINAL)));
    let mut expected = vec![open_of(TERMINAL)];
    expected.extend(then.iter().map(|&each| each.to_owned()));
    assert_eq!(at.opens(from), expected);
    at.at
}

/// asks about a terminal before it comes to the front (${request.kind})
#[tokio::test]
async fn asks_about_a_terminal_before_it_comes_to_the_front() {
    local(async { vec![terminal_asked(typed("ls"), &["type"]).await, terminal_asked(ComputerRequest::Look, &[]).await] }).await;
}

fn security_window() -> Value {
    window_in("com.apple.SecurityAgent", "SecurityAgent", 0)
}

/// opens nothing under ${name}, and goes on once it is gone
#[tokio::test]
async fn opens_nothing_under_it_and_goes_on_once_it_is_gone() {
    local(async {
        let mut made = Vec::new();
        let over_it = [
            (security_window(), Refusal::SystemWindow),
            (window_in("com.apple.Spotlight", "Spotlight", 23), Refusal::SystemWindow),
            (window_in("com.googlecode.iterm2", "iTerm2", 25), Refusal::Floating),
        ];
        for (window, why) in over_it {
            let at = mac(Over::default()).await;
            at.opened().await;
            at.mac.turn_ended("a");
            under(&at, std::slice::from_ref(&window));
            let from = at.done().len();
            let said = at.act(typed("two")).await;
            assert!(matches!(said, ComputerOutcome::Blocked { why: said, .. } if said == Blocked::Rules(why)), "{said:?}");
            assert!(at.opens(from).is_empty());
            under(&at, &[]);
            ok(at.act(typed("two")).await);
            assert_eq!(at.state().card, None);
            assert_eq!(at.opens(from), [open_of(EDIT), "type".into()]);
            made.push(at.at);
        }
        made
    })
    .await;
}

/// keeps the yes of a card until the security window is gone, then brings the app back
#[tokio::test]
async fn keeps_the_yes_of_a_card_until_the_security_window_is_gone_then_brings_the_app_back() {
    local(async {
        let at = mac(Over::default()).await;
        let first = at.start("a", typed("two"));
        at.card().await;
        under(&at, &[security_window()]);
        at.allow().await;
        assert_eq!(first.await.unwrap(), rules(Refusal::SystemWindow));
        assert!(at.done().is_empty());
        // not Atrium: only the yes brings the app back from here
        at.show(TERMINAL);
        ok(at.act(typed("two")).await);
        assert_eq!(at.opens(0), [open_of(EDIT), "type".into()]);
        vec![at.at]
    })
    .await;
}

/// opens nothing for keys or a click refused in any app
#[tokio::test]
async fn opens_nothing_for_keys_or_a_click_refused_in_any_app() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        under(&at, &[]);
        let from = at.done().len();
        assert_eq!(at.act(press(&["cmd+tab"])).await, rules(Refusal::Shortcut));
        assert_eq!(at.act(press(&["a", "b"])).await, rules(Refusal::Sequence));
        assert!(at.opens(from).is_empty());
        // the click works, but a security window comes before the look that follows it: its picture is used up
        at.show(EDIT);
        ok(at.act(ComputerRequest::Look).await);
        let clicking = at.start("a", click(1.0, 1.0));
        until(|| at.tools().contains(&"click".to_owned())).await;
        at.screen(json!({ "windows": [security_window(), window_of(EDIT, 501, 41)] }));
        assert_eq!(ok(clicking.await.unwrap()).picture, None);
        under(&at, &[]);
        let then = at.done().len();
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::StalePicture));
        assert!(at.opens(then).is_empty());
        vec![at.at]
    })
    .await;
}

/// asks for no terminal when the keys are refused anyway
#[tokio::test]
async fn asks_for_no_terminal_when_the_keys_are_refused_anyway() {
    local(async {
        let at = mac(Over::default()).await;
        opened_terminal(&at).await;
        under(&at, &[]);
        assert_eq!(quickly(at.start("a", press(&["cmd+tab"]))).await, rules(Refusal::Shortcut));
        assert_eq!(at.state().card, None);
        vec![at.at]
    })
    .await;
}

/// brings an agreed app back for a look in plan mode, and for nothing else
#[tokio::test]
async fn brings_an_agreed_app_back_for_a_look_in_plan_mode_and_for_nothing_else() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        at.server.plan_mode.set(true);
        under(&at, &[]);
        let from = at.done().len();
        assert_eq!(at.act(typed("x")).await, rules(Refusal::PlanMode));
        assert!(at.opens(from).is_empty());
        assert_eq!(ok(at.act(ComputerRequest::Look).await).app, Some(app(EDIT)));
        assert_eq!(at.state().card, None);
        assert_eq!(at.opens(from), [open_of(EDIT)]);
        vec![at.at]
    })
    .await;
}

// ── a linked device that is revoked ──

/// has its picture stream cut, not the computer’s page
#[tokio::test]
async fn has_its_picture_stream_cut_not_the_computers_page() {
    local(async {
        let at = computer(Over::default()).await;
        let mut phone = Page::of(&at, Some("phone"));
        let mut desk = Page::of(&at, None);
        at.mac.cut_off(&["phone".into()]);
        assert!(phone.ended());
        assert!(!desk.ended());
        at.opened().await;
        assert_eq!(phone.pictures(), 0);
        assert!(desk.pictures() > 0);
        vec![at]
    })
    .await;
}

// ── one mouse ──

/// makes a second session wait, then act once the first turn ends
#[tokio::test]
async fn makes_a_second_session_wait_then_act_once_the_first_turn_ends() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.mac.turn_on("b").await;
        let second = at.start("b", open("TextEdit"));
        until(|| at.state_of("b").phase == ComputerPhase::Waiting).await;
        assert_eq!(at.state_of("b").holder.as_deref(), Some("a"));
        assert_eq!(at.state_of("b").card, None);
        at.mac.turn_ended("a");
        at.answer_of(ComputerAnswer::Allow, "b").await;
        ok(second.await.unwrap());
        assert_eq!(at.state().holder.as_deref(), Some("b"));
        assert_eq!(at.state().phase, ComputerPhase::Ready);
        // turned off and on again it was not: the agreement of `a` stands
        at.mac.turn_ended("b");
        ok(at.act(ComputerRequest::Look).await);
        vec![at]
    })
    .await;
}

/// answers that it still waits, and keeps the place
#[tokio::test]
async fn answers_that_it_still_waits_and_keeps_the_place() {
    local(async {
        let at = computer(waits(200)).await;
        at.act(open("TextEdit")).await;
        at.mac.turn_on("b").await;
        at.mac.turn_on("c").await;
        assert_eq!(at.mac.act("b", open("TextEdit")).await, waiting(WaitingFor::Mouse, "a", None));
        at.mac.act("c", open("TextEdit")).await;
        at.mac.turn_ended("a");
        assert_eq!(at.state_of("c").holder.as_deref(), Some("b"));
        assert_eq!(at.state_of("c").phase, ComputerPhase::Waiting);
        vec![at]
    })
    .await;
}

/// frees the mouse after a while without an action
#[tokio::test]
async fn frees_the_mouse_after_a_while_without_an_action() {
    local(async {
        let mut over = Over::default();
        over.limits.mouse_idle = ms(300);
        let at = computer(over).await;
        at.opened().await;
        at.mac.turn_on("b").await;
        let second = at.start("b", open("TextEdit"));
        at.answer_of(ComputerAnswer::Allow, "b").await;
        ok(second.await.unwrap());
        until(|| at.state().holder.is_none()).await;
        assert_eq!(at.state_of("b").phase, ComputerPhase::Ready);
        vec![at]
    })
    .await;
}

/// lets no session act while a card is open
#[tokio::test]
async fn lets_no_session_act_while_a_card_is_open() {
    local(async {
        let at = computer(waits(300)).await;
        at.opened().await;
        at.screen(in_front(SAFARI));
        at.act(typed("x")).await;
        assert!(at.state().card.is_some());
        at.screen(json!({}));
        at.mac.turn_on("b").await;
        assert!(matches!(at.mac.act("b", open("TextEdit")).await, ComputerOutcome::Waiting { .. }));
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// pauses when the user moves the mouse, until they let it go on
#[tokio::test]
async fn pauses_when_the_user_moves_the_mouse_until_they_let_it_go_on() {
    local(async {
        let at = computer(waits(400)).await;
        at.opened().await;
        ok(at.act(click(10.0, 10.0)).await);
        pause(400).await;
        assert_eq!(at.state().phase, ComputerPhase::Acting, "the click itself is no move of the user");
        at.moves(700.0, 700.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        assert_eq!(at.act(typed("x")).await, waiting(WaitingFor::User, "a", None));
        assert_eq!(at.tools(), ["open", "click"]);
        at.mac.resume();
        ok(at.act(typed("x")).await);
        pause(400).await;
        assert_eq!(at.state().phase, ComputerPhase::Acting);
        vec![at]
    })
    .await;
}

/// A watcher the test drives: the same reading until it gives another.
struct Told {
    last: Rc<RefCell<Reading>>,
}

impl Watcher for Told {
    fn start(&self) {}
    fn stop(&self) {}

    fn last(&self) -> Option<Reading> {
        Some(self.last.borrow().clone())
    }

    fn secure_name(&self) -> String {
        "secure text field".into()
    }
}

/// does not judge on a reading of the very millisecond of the call: it may show the screen from before
#[tokio::test]
async fn does_not_judge_on_a_reading_of_the_very_millisecond_of_the_call() {
    local(async {
        fn seen_at(at: f64, app: App) -> Reading {
            Reading {
                at,
                pointer: Point { x: 0.0, y: 0.0 },
                front: Some(Front { pid: 601, bundle_id: app.0.into(), name: app.1.into() }),
                windows: vec![ScreenWindow {
                    id: 61,
                    pid: 601,
                    bundle_id: app.0.into(),
                    owner: app.1.into(),
                    layer: 0,
                    bounds: Bounds { x: 100.0, y: 100.0, width: 800.0, height: 600.0 },
                }],
                usable: vec![Bounds { x: 0.0, y: 25.0, width: 1440.0, height: 875.0 }],
                secure: false,
            }
        }
        let clock = Rc::new(Cell::new(1000.0));
        let last = Rc::new(RefCell::new(seen_at(1000.0, EDIT)));
        let tell: Rc<RefCell<Option<OnReading>>> = Rc::default();
        let mut over = Over::default();
        let now = clock.clone();
        over.server.now.replace(Some(Rc::new(move || now.get())));
        let (kept, shown) = (tell.clone(), last.clone());
        over.watch = Some(Box::new(move |on_reading| {
            kept.replace(Some(on_reading));
            Box::new(Told { last: shown })
        }));
        let at = computer(over).await;
        let typing = at.start("a", typed("x"));
        pause(100).await;
        assert_eq!(at.state().card, None, "nothing is judged yet");
        clock.set(1200.0);
        last.replace(seen_at(1200.0, SAFARI));
        let reading = last.borrow().clone();
        (tell.borrow().as_ref().unwrap())(Some(&reading));
        assert_eq!(at.card().await.app, app(SAFARI));
        at.mac.stop("a");
        typing.await.unwrap();
        vec![at]
    })
    .await;
}

/// stays paused when the mouse is freed: after a while, at the end of the turn, when the driver dies
#[tokio::test]
async fn stays_paused_when_the_mouse_is_freed() {
    local(async {
        let mut made = Vec::new();
        for way in ["idle", "turn ended", "driver died"] {
            let mut over = waits(300);
            over.limits.mouse_idle = ms(600);
            let at = computer(over).await;
            at.opened().await;
            at.moves(700.0, 700.0);
            until(|| at.state().phase == ComputerPhase::Paused).await;
            match way {
                "idle" => until(|| at.state().holder.is_none()).await,
                "turn ended" => at.mac.turn_ended("a"),
                _ => {
                    signal(at.driver_pid(), "SIGKILL");
                    pause(200).await;
                    at.act(ComputerRequest::Look).await;
                }
            }
            until(|| at.state().holder.is_none()).await;
            assert_eq!(at.state().phase, ComputerPhase::Paused, "the button to go on stays in sight ({way})");
            assert_eq!(at.act(typed("x")).await, waiting(WaitingFor::User, "a", None), "{way}");
            assert_eq!(at.tools(), ["open"]);
            at.mac.resume();
            ok(at.act(typed("x")).await);
            made.push(at);
        }
        made
    })
    .await;
}

/// lifts the pause when the paused session is stopped or turned off and no other one waits
#[tokio::test]
async fn lifts_the_pause_when_the_paused_session_is_stopped_or_turned_off() {
    local(async {
        let mut made = Vec::new();
        for stops in [true, false] {
            let at = computer(waits(300)).await;
            at.opened().await;
            at.moves(700.0, 700.0);
            until(|| at.state().phase == ComputerPhase::Paused).await;
            if stops {
                at.mac.stop("a");
            } else {
                at.mac.turn_off("a");
            }
            at.opened_by("b").await;
            assert_eq!(at.state_of("b").phase, ComputerPhase::Acting);
            made.push(at);
        }
        made
    })
    .await;
}

/// keeps the pause for the one that waits, and for any other session that is turned off
#[tokio::test]
async fn keeps_the_pause_for_the_one_that_waits_and_for_any_other_session_that_is_turned_off() {
    local(async {
        let at = computer(waits(300)).await;
        at.opened().await;
        at.mac.turn_on("b").await;
        at.mac.turn_on("c").await;
        at.moves(700.0, 700.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        assert!(matches!(at.mac.act("b", ComputerRequest::Look).await, ComputerOutcome::Waiting { .. }));
        at.mac.turn_off("c");
        at.mac.stop("a");
        assert_eq!(at.state_of("b").phase, ComputerPhase::Paused);
        assert_eq!(at.mac.act("b", ComputerRequest::Look).await, waiting(WaitingFor::User, "b", None));
        vec![at]
    })
    .await;
}

/// takes no pause from the move to the card
#[tokio::test]
async fn takes_no_pause_from_the_move_to_the_card() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(in_front(SAFARI));
        let typing = at.start("a", typed("x"));
        let card = at.card().await;
        at.moves(700.0, 700.0);
        pause(400).await;
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        ok(typing.await.unwrap());
        assert_eq!(at.state().phase, ComputerPhase::Acting);
        vec![at]
    })
    .await;
}

// ── the hand still on its way after a click in Atrium ──

/// pauses nothing just after an answer, and does once it moves later
#[tokio::test]
async fn pauses_nothing_just_after_an_answer_and_does_once_it_moves_later() {
    local(async {
        let mut over = Over::default();
        over.limits.settle = ms(3000);
        let at = computer(over).await;
        at.opened().await;
        at.moves(700.0, 700.0);
        pause(300).await;
        ok(at.act(press(&["cmd+n"])).await);
        at.moves(900.0, 720.0);
        pause(300).await;
        assert_eq!(at.state().phase, ComputerPhase::Acting);
        // where it settled is where it is expected from then on
        pause(3000).await;
        assert_eq!(at.state().phase, ComputerPhase::Acting);
        at.moves(300.0, 300.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        vec![at]
    })
    .await;
}

/// nor just after “Let it go on”
#[tokio::test]
async fn nor_just_after_let_it_go_on() {
    local(async {
        let mut over = Over::default();
        over.limits.settle = ms(1500);
        let at = computer(over).await;
        at.opened().await;
        pause(1700).await;
        at.moves(700.0, 700.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        at.mac.resume();
        ok(at.act(typed("x")).await);
        at.moves(900.0, 720.0);
        pause(300).await;
        assert_eq!(at.state().phase, ComputerPhase::Acting);
        vec![at]
    })
    .await;
}

// ── a panel over the app in front ──

/// takes no key of the agent, and is named
#[tokio::test]
async fn takes_no_key_of_the_agent_and_is_named() {
    local(async {
        let launcher = ("com.example.launcher", "Launcher");
        let mut panel = window_of(launcher, 700, 70);
        panel["layer"] = json!(8);
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "windows": [panel, window_of(EDIT, 501, 41)] }));
        let no = ComputerOutcome::Blocked { why: Blocked::Rules(Refusal::Floating), app: Some(app(launcher)), typed: 0 };
        assert_eq!(at.act(typed("a")).await, no);
        assert_eq!(at.act(press(&["return"])).await, no);
        assert_eq!(at.tools(), ["open"]);
        at.screen(json!({}));
        ok(at.act(typed("a")).await);
        vec![at]
    })
    .await;
}

/// is not Atrium’s own window over the app to bring back
#[tokio::test]
async fn is_not_atriums_own_window_over_the_app_to_bring_back() {
    local(async {
        let at = mac(Over::default()).await;
        at.opened().await;
        at.show(ATRIUM);
        let browser = ("com.example.browser", "Browser");
        at.screen(json!({ "front": { "pid": 601, "bundleId": browser.0, "name": browser.1 }, "windows": [window_of(browser, 601, 61), window_of(EDIT, 501, 41)] }));
        ok(at.act(typed("two")).await);
        assert_eq!(at.opens(1), [open_of(EDIT), "type".into()]);
        vec![at.at]
    })
    .await;
}

// ── stop ──

/// ends a hung action at once, kills the driver, interrupts the turn and frees the mouse
#[tokio::test]
async fn ends_a_hung_action_at_once_kills_the_driver_interrupts_the_turn_and_frees_the_mouse() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "hang": true }));
        let hung = at.start("a", typed("x"));
        pause(400).await;
        let pid = at.driver_pid();
        at.mac.stop("a");
        assert_eq!(quickly(hung).await, ComputerOutcome::Stopped);
        until_within(1000, || !alive(pid)).await;
        pause(10).await;
        assert_eq!(*at.server.interrupted.borrow(), ["a"]);
        assert!(!at.state().on);
        assert_eq!(at.state().holder, None);
        at.screen(json!({}));
        at.opened_by("b").await;
        vec![at]
    })
    .await;
}

/// ends the driver of an action under way whatever another session was turned on meanwhile
#[tokio::test]
async fn ends_the_driver_of_an_action_under_way_whatever_another_session_was_turned_on_meanwhile() {
    local(async {
        let mut made = Vec::new();
        for way in ["turn_off", "turn_ended", "rest"] {
            let at = computer(Over::default()).await;
            at.opened().await;
            at.screen(json!({ "hang": true }));
            let hung = at.start("a", typed("x"));
            pause(400).await;
            let pid = at.driver_pid();
            // its check of the permissions would hang too: the holder's call is under way
            let _on = spawn_local(at.mac.turn_on("b"));
            pause(200).await;
            match way {
                "turn_off" => at.mac.turn_off("a"),
                "turn_ended" => at.mac.turn_ended("a"),
                _ => at.mac.rest("a"),
            }
            quickly(hung).await;
            until_within(1000, || !alive(pid)).await;
            made.push(at);
        }
        made
    })
    .await;
}

/// ends a call that waits for the mouse, and leaves the holder alone
#[tokio::test]
async fn ends_a_call_that_waits_for_the_mouse_and_leaves_the_holder_alone() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let pid = at.driver_pid();
        at.mac.turn_on("b").await;
        let second = at.start("b", ComputerRequest::Look);
        pause(100).await;
        at.mac.stop("b");
        assert_eq!(quickly(second).await, ComputerOutcome::Stopped);
        assert!(alive(pid));
        assert_eq!(at.state().holder.as_deref(), Some("a"));
        ok(at.act(ComputerRequest::Look).await);
        vec![at]
    })
    .await;
}

/// ends a call that waits on a card, and closes the card
#[tokio::test]
async fn ends_a_call_that_waits_on_a_card_and_closes_the_card() {
    local(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        at.mac.stop("a");
        assert_eq!(quickly(opening).await, ComputerOutcome::Stopped);
        assert_eq!(at.state().card, None);
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        pause(300).await;
        assert!(at.done().is_empty());
        vec![at]
    })
    .await;
}

/// ends a call that waits on a pause
#[tokio::test]
async fn ends_a_call_that_waits_on_a_pause() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.moves(700.0, 700.0);
        until(|| at.state().phase == ComputerPhase::Paused).await;
        let typing = at.start("a", typed("x"));
        pause(100).await;
        at.mac.stop("a");
        assert_eq!(quickly(typing).await, ComputerOutcome::Stopped);
        assert_eq!(at.tools(), ["open"]);
        vec![at]
    })
    .await;
}

/// does not wait for the interrupt
#[tokio::test]
async fn does_not_wait_for_the_interrupt() {
    local(async {
        let over = Over::default();
        over.server.interrupt_hangs.set(true);
        let at = computer(over).await;
        at.mac.stop("a");
        assert!(!at.state().on);
        vec![at]
    })
    .await;
}

/// The turn ends between the judgement and the action, with the driver there and idle: the news of the app being acted
/// in is the last thing said before it is asked.
#[tokio::test]
async fn sends_nothing_once_ended_just_before_the_driver_is_asked() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(in_front(SAFARI));
        let mac = Rc::downgrade(&at.mac);
        at.server.heard.replace(Some(Rc::new(move |state: &ComputerState| {
            if state.app.as_ref().is_some_and(|app| app.name == "Safari")
                && let Some(mac) = mac.upgrade()
            {
                mac.turn_ended("a");
            }
        })));
        let typing = at.start("a", typed("x"));
        at.allow().await;
        assert_eq!(typing.await.unwrap(), ComputerOutcome::Failed { why: "turnEnded".into(), typed: 0 });
        pause(400).await;
        assert!(!at.tools().contains(&"type".to_owned()), "{:?}", at.tools());
        vec![at]
    })
    .await;
}

// ── a caller that goes away (its connection closed) while its call is under way ──

/// The call goes on to its end without it, and only then is the mouse free for the next one.
#[tokio::test]
async fn goes_on_to_its_end_without_its_caller() {
    local(async {
        let mut over = Over::default();
        over.limits.mouse_idle = ms(300);
        let at = computer(over).await;
        let opening = at.start("a", open("TextEdit"));
        at.card().await;
        opening.abort();
        let _ = opening.await;
        pause(600).await;
        assert_eq!(at.state().holder.as_deref(), Some("a"), "the call still waits on its card");
        at.allow().await;
        until(|| at.tools() == ["open"]).await;
        until(|| at.state().holder.is_none()).await;
        vec![at]
    })
    .await;
}

/// A yes for one action is used up by the call it was given to, even one nobody reads the end of.
#[tokio::test]
async fn keeps_no_yes_for_one_action_after_its_caller_left() {
    local(async {
        let at = computer(waits(2000)).await;
        at.screen(in_front(TERMINAL));
        let first = at.start("a", typed("ls"));
        let card = at.card().await;
        assert!(card.once);
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        // the caller goes away once the text is typed, before the call ends
        until(|| at.tools().contains(&"type".to_owned())).await;
        first.abort();
        let _ = first.await;
        let again = at.act(typed("ls")).await;
        assert!(matches!(again, ComputerOutcome::Waiting { on: WaitingFor::Card, .. }), "one yes served twice: {:?}", at.tools());
        assert_eq!(at.tools(), ["open", "type"]);
        vec![at]
    })
    .await;
}

/// The end of the turn ends the driver of a call whose caller left: what it was asked must not happen later.
#[tokio::test]
async fn ends_the_driver_at_the_end_of_the_turn_after_its_caller_left() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "hang": true }));
        let hung = at.start("a", typed("x"));
        let helper =
            || fs::read_to_string(at.fake.join("driver.json")).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).is_some_and(|started| !started["helper"].is_null());
        // the driver has the call once it has started its helper
        until(helper).await;
        let pid = at.driver_pid();
        hung.abort();
        let _ = hung.await;
        at.mac.turn_ended("a");
        // well before the 20 s a call may take
        until_within(10_000, || !alive(pid)).await;
        vec![at]
    })
    .await;
}

/// A call listens from the moment it is made: what ends the session's calls right after it ends that one too.
#[tokio::test]
async fn ends_a_call_made_just_before_its_session_ended_them() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let before = at.tools();
        let ended = ComputerOutcome::Failed { why: "turnEnded".into(), typed: 0 };
        let ways: [(fn(&Computers), _); 3] = [(|mac| mac.turn_ended("a"), ended), (|mac| mac.turn_off("a"), ComputerOutcome::Off), (|mac| mac.stop("a"), ComputerOutcome::Stopped)];
        for (end, outcome) in ways {
            at.mac.turn_on("a").await;
            let call = at.mac.act("a", typed("x"));
            end(&at.mac);
            assert_eq!(call.await, outcome);
        }
        assert_eq!(at.tools(), before, "nothing is typed");
        vec![at]
    })
    .await;
}

/// A click on a permission is carried out even when the page that sent it goes away at once.
#[tokio::test]
async fn asks_for_a_permission_whose_caller_left() {
    local(async {
        let at = computer(Over::default()).await;
        drop(at.mac.ask(Permission::Screen));
        until(|| at.tools() == ["permissions"]).await;
        drop(at.mac.open_pane(Permission::Screen));
        until(|| at.tools() == ["permissions", "open"]).await;
        vec![at]
    })
    .await;
}

// ── a driver or a watcher that dies ──

/// fails the action under way and frees the mouse
#[tokio::test]
async fn fails_the_action_under_way_and_frees_the_mouse() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "hang": true }));
        let typing = at.start("a", typed("x"));
        pause(400).await;
        signal(at.driver_pid(), "SIGKILL");
        assert!(matches!(quickly(typing).await, ComputerOutcome::Failed { .. }));
        assert_eq!(at.state().holder, None);
        at.screen(json!({}));
        ok(at.act(ComputerRequest::Look).await);
        vec![at]
    })
    .await;
}

/// reads the screen once the driver is there, not before it was started
#[tokio::test]
async fn reads_the_screen_once_the_driver_is_there_not_before_it_was_started() {
    local(async {
        let mut made = Vec::new();
        for password in [true, false] {
            let mut over = waits(1500);
            over.limits.driver_idle = ms(1500);
            let at = computer(over).await;
            at.opened().await;
            let pid = at.driver_pid();
            until_within(10_000, || !alive(pid)).await;
            at.hooks.slow_start.set(true);
            let call = at.start("a", if password { typed("secret") } else { scroll_down() });
            pause(400).await;
            if password {
                at.screen(json!({ "secure": true }));
            } else {
                at.moves(700.0, 700.0);
            }
            let expected = if password { rules(Refusal::Password) } else { waiting(WaitingFor::User, "a", None) };
            assert_eq!(call.await.unwrap(), expected);
            assert_eq!(at.tools(), ["open"]);
            made.push(at);
        }
        made
    })
    .await;
}

/// goes on with nothing once the screen cannot be read
#[tokio::test]
async fn goes_on_with_nothing_once_the_screen_cannot_be_read() {
    local(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        at.card().await;
        at.screen(json!({ "die": true }));
        assert_eq!(quickly(opening).await, ComputerOutcome::Failed { why: "noReading".into(), typed: 0 });
        assert_eq!(at.state().card, None);
        assert_eq!(at.state().holder, None);
        assert!(at.done().is_empty());
        vec![at]
    })
    .await;
}

// ── pictures ──

/// gives none of a password field, to the agent nor to the viewers, and drops the last one
#[tokio::test]
async fn gives_none_of_a_password_field_to_the_agent_nor_to_the_viewers_and_drops_the_last_one() {
    local(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        at.screen(json!({ "secure": true }));
        until(|| at.state().hidden == Some(ComputerHidden::Password)).await;
        let mut page = Page::of(&at, None);
        pause(400).await;
        assert_eq!(page.pictures(), 0);
        assert_eq!(at.act(ComputerRequest::Look).await, rules(Refusal::Password));
        assert_eq!(page.pictures(), 0);
        at.screen(json!({}));
        until_page(&mut page, 1).await;
        assert_eq!(at.state().hidden, None);
        vec![at]
    })
    .await;
}

async fn until_page(page: &mut Page, pictures: usize) {
    let limit = Instant::now() + ms(5000);
    while page.pictures() < pictures {
        assert!(Instant::now() < limit, "timed out");
        pause(10).await;
    }
}

/// gives none when the list of what is on screen is cut short: a password field may be missing from it
#[tokio::test]
async fn gives_none_when_the_list_of_what_is_on_screen_is_cut_short() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "cut": "truncated" }));
        let looked = ok(at.act(ComputerRequest::Look).await);
        assert_eq!(looked.picture, None);
        assert_eq!(looked.hidden, Some(ComputerHidden::Password));
        assert_eq!(Page::of(&at, None).pictures(), 0);
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::NoPicture));
        vec![at]
    })
    .await;
}

// ── of a window the driver cannot read ──

fn main_window() -> Value {
    window_of(EDIT, 501, 41)
}

/// what TextEdit lays over its window while one types: a window of its own, no window for Accessibility
fn bubble() -> Value {
    let mut bubble = main_window();
    bubble["id"] = json!(42);
    bubble["bounds"] = json!({ "x": 200, "y": 200, "width": 120, "height": 40 });
    bubble["unreadable"] = json!(true);
    bubble
}

fn with_windows(windows: &[Value]) -> Value {
    json!({ "front": { "pid": 501, "bundleId": EDIT.0, "name": EDIT.1 }, "windows": windows })
}

/// shows the window under the app’s suggestion bubble, which can be clicked and typed in
#[tokio::test]
async fn shows_the_window_under_the_apps_suggestion_bubble() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(with_windows(&[bubble(), main_window()]));
        let size = |done: Done1| done.picture.map(|picture| (picture.size.width, picture.size.height));
        assert_eq!(size(ok(at.act(typed("hello")).await)), Some((400.0, 300.0)));
        assert_eq!(size(ok(at.act(ComputerRequest::Look).await)), Some((400.0, 300.0)));
        ok(at.act(typed("again")).await);
        assert_eq!(at.last()["args"]["window_id"], 41);
        ok(at.act(click(10.0, 20.0)).await);
        assert_eq!(at.last()["at"], json!({ "x": 120, "y": 140 }));
        vec![at]
    })
    .await;
}

/// takes the picture again when the bubble came while it was taken
#[tokio::test]
async fn takes_the_picture_again_when_the_bubble_came_while_it_was_taken() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let fake = at.fake.clone();
        at.hooks.looked.replace(Some(Rc::new(move |seen| {
            fs::write(fake.join("screen.json"), with_windows(&[bubble(), main_window()]).to_string()).unwrap();
            seen
        })));
        assert!(ok(at.act(typed("hello")).await).picture.is_some());
        vec![at]
    })
    .await;
}

/// withholds the window under it too when it holds a password field
#[tokio::test]
async fn withholds_the_window_under_it_too_when_it_holds_a_password_field() {
    local(async {
        let over = Over::default();
        over.hooks.looked.replace(Some(Rc::new(|mut seen: Look| {
            let screen = ScreenElement { ax_role: Some("AXSecureTextField".into()), role_description: None };
            seen.elements = Some(vec![DriverElement { screen, id: "T1".into(), role: "textField".into(), label: None, title: None, value: None, bounds: None }]);
            seen
        })));
        let at = computer(over).await;
        at.screen(with_windows(&[bubble(), main_window()]));
        let opening = at.start("a", open("TextEdit"));
        at.allow().await;
        let opened = ok(opening.await.unwrap());
        assert_eq!((opened.picture, opened.hidden), (None, Some(ComputerHidden::Password)));
        vec![at]
    })
    .await;
}

/// never shows another document in its place
#[tokio::test]
async fn never_shows_another_document_in_its_place() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let mut other = main_window();
        other["id"] = json!(43);
        other["unreadable"] = json!(true);
        at.screen(with_windows(&[other, main_window()]));
        let typed = ok(at.act(typed("x")).await);
        assert_eq!((typed.picture, typed.unread), (None, true));
        vec![at]
    })
    .await;
}

/// tries once more
#[tokio::test]
async fn tries_once_more() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let mut window = main_window();
        window["unreadable"] = json!("once");
        at.screen(with_windows(&[window]));
        assert!(ok(at.act(ComputerRequest::Look).await).picture.is_some());
        vec![at]
    })
    .await;
}

/// says what was done all the same, and that the picture is missing
#[tokio::test]
async fn says_what_was_done_all_the_same_and_that_the_picture_is_missing() {
    local(async {
        let at = computer(Over::default()).await;
        let mut window = main_window();
        window["unreadable"] = json!(true);
        at.screen(with_windows(&[window]));
        let opening = at.start("a", open("TextEdit"));
        at.allow().await;
        let opened = ok(opening.await.unwrap());
        assert_eq!((opened.app, opened.picture, opened.hidden, opened.unread), (Some(app(EDIT)), None, None, true));
        assert!(matches!(at.act(ComputerRequest::Look).await, ComputerOutcome::Failed { .. }));
        vec![at]
    })
    .await;
}

/// streams the last one, then one now and then while someone watches and the session has the mouse
#[tokio::test]
async fn streams_the_last_one_then_one_now_and_then_while_someone_watches() {
    local(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        let taken = at.looks();
        pause(300).await;
        assert_eq!(at.looks(), taken, "nobody watches");
        let mut page = Page::of(&at, None);
        assert!(page.read().starts_with(b"--frame\r\nContent-Type: image/png\r\n\r\n"));
        assert_eq!(page.pictures(), 1);
        until_page(&mut page, 3).await;
        // the agent's click still goes through: it names the latest look
        ok(at.act(click(10.0, 10.0)).await);
        at.mac.turn_ended("a");
        pause(200).await;
        let after = at.looks();
        pause(300).await;
        assert_eq!(at.looks(), after, "no mouse, no look");
        drop(page);
        vec![at]
    })
    .await;
}

/// never looks at an app that was not agreed
#[tokio::test]
async fn never_looks_at_an_app_that_was_not_agreed() {
    local(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        let _page = Page::of(&at, None);
        at.screen(in_front(SAFARI));
        pause(400).await;
        let taken = at.looks();
        pause(300).await;
        assert_eq!(at.looks(), taken);
        vec![at]
    })
    .await;
}

// ── rest, forget and the end ──

/// forgets the agreements and the pictures when the session rests
#[tokio::test]
async fn forgets_the_agreements_and_the_pictures_when_the_session_rests() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let mut page = Page::of(&at, None);
        at.mac.rest("a");
        assert!(!at.state().on);
        assert_eq!(at.state().app, None);
        assert!(page.ended());
        assert_eq!(at.state().holder, None);
        at.mac.turn_on("a").await;
        assert_eq!(Page::of(&at, None).pictures(), 0);
        let _opening = at.start("a", open("TextEdit"));
        assert_eq!(at.card().await.app, app(EDIT));
        vec![at]
    })
    .await;
}

/// forgets a session
#[tokio::test]
async fn forgets_a_session() {
    local(async {
        let at = computer(Over::default()).await;
        at.mac.forget("a");
        assert_eq!(at.mac.state("a"), None);
        assert_eq!(at.server.states.borrow().get("a"), Some(&None));
        assert!(at.mac.states().is_empty());
        vec![at]
    })
    .await;
}

/// kills the driver long after the last action
#[tokio::test]
async fn kills_the_driver_long_after_the_last_action() {
    local(async {
        let mut over = Over::default();
        // longer than a reading takes on a loaded machine: the driver is armed before it
        over.limits.driver_idle = ms(1500);
        let at = computer(over).await;
        at.opened().await;
        let pid = at.driver_pid();
        // far less than the ten minutes of the default; a loaded machine takes its time
        until_within(10_000, || !alive(pid)).await;
        ok(at.act(ComputerRequest::Look).await);
        vec![at]
    })
    .await;
}

/// kills all and empties the pictures when the server stops, and at its start
#[tokio::test]
async fn kills_all_and_empties_the_pictures_when_the_server_stops_and_at_its_start() {
    local(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let pid = at.driver_pid();
        let pictures = at.folder.join("pictures");
        let left = pictures.join("left.png");
        fs::write(&left, "x").unwrap();
        at.mac.shutdown();
        until_within(1000, || !alive(pid)).await;
        assert!(!left.exists());
        fs::create_dir_all(&pictures).unwrap();
        fs::write(&left, "x").unwrap();
        let next = computer(Over { folder: Some(at.folder.clone()), ..Over::default() }).await;
        assert!(!left.exists());
        vec![next, at]
    })
    .await;
}

// ── what is missing ──

/// A driver that only says what is installed: nothing of it is ever run.
struct Without {
    installed: Box<dyn Fn() -> LocalBoxFuture<'static, bool>>,
    install: Box<dyn Fn() -> LocalBoxFuture<'static, Result<(), DriverError>>>,
}

struct Idle;

impl Driver for Idle {
    fn alive(&self) -> bool {
        true
    }
    fn permissions(&self) -> LocalBoxFuture<'_, Result<Permissions, DriverError>> {
        futures_util::future::ready(Ok(Permissions { screen: true, accessibility: true })).boxed_local()
    }
    fn look(&self, _: i64) -> LocalBoxFuture<'_, Result<Look, DriverError>> {
        unreachable!()
    }
    fn click(&self, _: Click) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        unreachable!()
    }
    fn type_text(&self, _: i64, _: String) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        unreachable!()
    }
    fn press(&self, _: i64, _: Vec<String>) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        unreachable!()
    }
    fn scroll(&self, _: Scroll) -> LocalBoxFuture<'_, Result<Done, DriverError>> {
        unreachable!()
    }
    fn open<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, Result<(), DriverError>> {
        unreachable!()
    }
    fn kill(&self) {}
}

impl ComputerDriver for Without {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        (self.installed)()
    }

    fn install(&self) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        (self.install)()
    }

    fn start(&self) -> LocalBoxFuture<'_, Result<Rc<dyn Driver>, DriverError>> {
        futures_util::future::ready(Ok(Rc::new(Idle) as Rc<dyn Driver>)).boxed_local()
    }

    fn ask(&self, _: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        futures_util::future::ready(Ok(())).boxed_local()
    }

    fn open_pane(&self, _: Permission) -> LocalBoxFuture<'_, Result<(), DriverError>> {
        futures_util::future::ready(Ok(())).boxed_local()
    }
}

/// says the permissions macOS has not given, and checks them again
#[tokio::test]
async fn says_the_permissions_macos_has_not_given_and_checks_them_again() {
    local(async {
        let at = computer(Over::default()).await;
        at.screen(json!({ "permissions": { "screen": false, "accessibility": false } }));
        at.mac.check().await;
        let missing = vec![ComputerMissing::Screen, ComputerMissing::Accessibility];
        assert_eq!(at.state().missing, missing);
        assert_eq!(at.state().phase, ComputerPhase::Missing);
        assert_eq!(at.act(ComputerRequest::Look).await, ComputerOutcome::Missing { missing });
        at.mac.ask(Permission::Screen).await;
        at.mac.open_pane(Permission::Accessibility).await;
        assert_eq!(at.tools(), ["permissions", "open"]);
        at.screen(json!({}));
        at.mac.check().await;
        assert!(at.state().missing.is_empty());
        assert_eq!(at.state().phase, ComputerPhase::Ready);
        assert_eq!(at.state().host, "Atrium");
        vec![at]
    })
    .await;
}

/// installs the driver, and says why it could not
#[tokio::test]
async fn installs_the_driver_and_says_why_it_could_not() {
    local(async {
        let installed = Rc::new(Cell::new(false));
        let failing = Rc::new(Cell::new(true));
        let phases: Rc<RefCell<Vec<ComputerPhase>>> = Rc::default();
        let mac: Rc<RefCell<Option<Rc<Computers>>>> = Rc::default();
        let (is, will, fails, seen, asked) = (installed.clone(), installed.clone(), failing.clone(), phases.clone(), mac.clone());
        let driver = Without {
            installed: Box::new(move || futures_util::future::ready(is.get()).boxed_local()),
            install: Box::new(move || {
                seen.borrow_mut().push(asked.borrow().as_ref().unwrap().state("a").unwrap().phase);
                let done = if fails.get() {
                    Err(DriverError::new(DriverReason::Network, "The registry was not reached."))
                } else {
                    will.set(true);
                    Ok(())
                };
                futures_util::future::ready(done).boxed_local()
            }),
        };
        let at = computer(Over { driver: Some(Rc::new(driver)), ..Over::default() }).await;
        mac.replace(Some(at.mac.clone()));
        assert_eq!(at.state().missing, [ComputerMissing::Install]);
        at.mac.install().await;
        assert_eq!(*phases.borrow(), [ComputerPhase::Installing]);
        assert_eq!(at.state().missing, [ComputerMissing::Install]);
        assert_eq!(at.state().failure.as_deref(), Some("The registry was not reached."));
        failing.set(false);
        at.mac.install().await;
        assert!(at.state().missing.is_empty());
        assert_eq!(at.state().failure, None);
        mac.replace(None);
        vec![at]
    })
    .await;
}

/// does not keep what a check saw while the install was under way
#[tokio::test]
async fn does_not_keep_what_a_check_saw_while_the_install_was_under_way() {
    local(async {
        let installed = Rc::new(Cell::new(false));
        let slow = Rc::new(Cell::new(false));
        let answer = Rc::new(tokio::sync::Notify::new());
        let mac: Rc<RefCell<Option<Rc<Computers>>>> = Rc::default();
        let (is, will, holds, held, answered, asked) = (installed.clone(), installed.clone(), slow.clone(), slow.clone(), answer.clone(), mac.clone());
        let driver = Without {
            installed: Box::new(move || {
                let (was, wait, answered) = (is.get(), holds.replace(false), answered.clone());
                Box::pin(async move {
                    if wait {
                        answered.notified().await;
                    }
                    was
                })
            }),
            install: Box::new(move || {
                let (will, held, asked, answer) = (will.clone(), held.clone(), asked.clone(), answer.clone());
                Box::pin(async move {
                    held.set(true);
                    let computers = asked.borrow().clone().unwrap();
                    let _checking = spawn_local(computers.check());
                    // the check reads before the driver is there
                    pause(10).await;
                    will.set(true);
                    spawn_local(async move {
                        pause(50).await;
                        answer.notify_one();
                    });
                    Ok(())
                })
            }),
        };
        let at = computer(Over { driver: Some(Rc::new(driver)), ..Over::default() }).await;
        mac.replace(Some(at.mac.clone()));
        at.mac.install().await;
        assert!(at.state().missing.is_empty());
        mac.replace(None);
        vec![at]
    })
    .await;
}

/// starts nothing on a Mac too old
#[tokio::test]
async fn starts_nothing_on_a_mac_too_old() {
    local(async {
        let driver = Without { installed: Box::new(|| panic!("asked the driver")), install: Box::new(|| panic!("installed")) };
        let at = computer(Over { support: ComputerSupport::OldMac, driver: Some(Rc::new(driver)), ..Over::default() }).await;
        assert_eq!(at.state().missing, [ComputerMissing::System]);
        vec![at]
    })
    .await;
}

// ── the name of an app ──

fn places() -> (TempDir, Vec<PathBuf>) {
    let root = tempfile::tempdir().unwrap();
    let folder = |name: &str, apps: &[(&str, &str)]| {
        let dir = root.path().join(name);
        for (app, bundle_id) in apps {
            fs::create_dir_all(dir.join(app)).unwrap();
            fs::write(dir.join(app).join("id"), bundle_id).unwrap();
        }
        dir
    };
    let places = vec![
        folder("system", &[("TextEdit.app", "com.apple.TextEdit"), ("Notes.app", "com.apple.Notes")]),
        folder("user", &[("Google Chrome.app", "com.google.Chrome"), ("Notes.app", "org.other.notes"), ("Broken.app", ""), ("TextEdit.app", "com.apple.TextEdit")]),
        root.path().join("absent"),
    ];
    (root, places)
}

async fn find(name: &str, places: &[PathBuf]) -> AppSearch {
    find_app(name, places, |app: PathBuf| async move { fs::read_to_string(app.join("id")).ok() }).await
}

fn close(names: &[&str]) -> AppSearch {
    AppSearch::Close(names.iter().map(|&name| name.to_owned()).collect())
}

/// finds it, whatever the case, with or without .app
#[tokio::test]
async fn finds_it_whatever_the_case_with_or_without_app() {
    let (_root, places) = places();
    assert_eq!(find(" textedit.app ", &places).await, AppSearch::App(app(EDIT)));
    assert_eq!(find("Google Chrome", &places).await, AppSearch::App(app(("com.google.Chrome", "Google Chrome"))));
}

/// refuses a doubtful or unknown name, with the close ones
#[tokio::test]
async fn refuses_a_doubtful_or_unknown_name_with_the_close_ones() {
    let (_root, places) = places();
    assert_eq!(find("chrome", &places).await, close(&["Google Chrome"]));
    assert_eq!(find("notes", &places).await, close(&["Notes"]));
    assert_eq!(find("Broken", &places).await, close(&["Broken"]));
    assert_eq!(find("Photoshop", &places).await, close(&[]));
    assert_eq!(find("", &places).await, close(&[]));
}
