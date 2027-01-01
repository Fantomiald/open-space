//! Carried over from main's `computer.test.ts`, its titles in the comments. Nothing here touches the Mac:
//! fake-computer.mjs stands in for the driver and for the watcher, on the computer's own node.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use futures_util::future::LocalBoxFuture;
use futures_util::{FutureExt, StreamExt};
use serde_json::{Value, json};
use shared::types::{
    ComputerAnswer, ComputerApp, ComputerAsked, ComputerCard, ComputerHidden, ComputerMissing, ComputerPhase, ComputerPoint, ComputerReason, ComputerState, ComputerSupport,
};
use tempfile::TempDir;
use tokio::task::{JoinHandle, LocalSet, spawn_local};
use tokio::time::sleep;

use crate::base::environment::{self, Environment};

use super::super::driver::{
    AppWindow, Button, Click, Direction, Done, Driver, DriverElement, DriverError, DriverReason, Look, Looker, Permission, Permissions, Scroll, Size, Target,
};
use super::super::rules::gate::{Bounds, Front, Reading, Refusal, ScreenWindow};
use super::super::rules::watch::ComputerWatch;
use super::*;

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/fake-computer.mjs");

type App = (&'static str, &'static str);
const EDIT: App = ("com.apple.TextEdit", "TextEdit");
const SAFARI: App = ("com.apple.Safari", "Safari");
const TERMINAL: App = ("com.apple.Terminal", "Terminal");

fn app((bundle_id, name): App) -> ComputerApp {
    ComputerApp { bundle_id: bundle_id.into(), name: name.into() }
}

fn window_of((bundle_id, name): App, pid: i64, id: i64) -> Value {
    json!({ "id": id, "pid": pid, "bundleId": bundle_id, "owner": name, "layer": 0, "bounds": { "x": 100, "y": 100, "width": 800, "height": 600 } })
}

fn editing() -> Value {
    window_of(EDIT, 501, 41)
}

fn with(mut window: Value, more: Value) -> Value {
    window.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    window
}

fn all_open() -> Value {
    json!({ "windows": [editing(), window_of(SAFARI, 601, 61), window_of(TERMINAL, 701, 71)] })
}

/// the user works in this app, a hand on the keyboard
fn user_in(app: App) -> Value {
    json!({ "front": { "pid": 501, "bundleId": app.0, "name": app.1 }, "idleMs": 0 })
}

fn in_front(app: App) -> Value {
    json!({ "front": { "pid": 501, "bundleId": app.0, "name": app.1 } })
}

fn open(name: &str) -> ComputerRequest {
    ComputerRequest::Open { app: name.into() }
}
fn click(x: f64, y: f64) -> ComputerRequest {
    ComputerRequest::Click { at: ClickAt::Point { x, y }, button: Button::Left, double: false }
}
fn click_element(element: usize) -> ComputerRequest {
    ComputerRequest::Click { at: ClickAt::Element(element), button: Button::Left, double: false }
}
fn set(element: usize, text: &str) -> ComputerRequest {
    ComputerRequest::Set { element, text: text.into() }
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
    ComputerOutcome::Blocked { why, typed: 0 }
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

struct Seen {
    app: Option<ComputerApp>,
    confirmed: bool,
    picture: Option<Rc<Picture>>,
    controls: Vec<Control>,
    hidden: Option<ComputerHidden>,
    unread: bool,
}

#[track_caller]
fn ok(outcome: ComputerOutcome) -> Seen {
    match outcome {
        ComputerOutcome::Ok { app, confirmed, picture, controls, hidden, unread } => Seen { app, confirmed, picture, controls, hidden, unread },
        other => panic!("not done: {other:?}"),
    }
}

type Hook<T> = RefCell<Option<Rc<T>>>;

/// The server around Computers, as a test sets it.
struct Server {
    plan_mode: Cell<bool>,
    snowkite_in_browser: Cell<bool>,
    turn_over: Cell<bool>,
    now: Hook<dyn Fn() -> f64>,
    names: Hook<Vec<(String, String)>>,
    found: Hook<ComputerApp>,
    apps: RefCell<Vec<Vec<String>>>,
    interrupted: RefCell<Vec<String>>,
    interrupt_hangs: Cell<bool>,
    states: RefCell<HashMap<String, Option<ComputerState>>>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            plan_mode: Cell::new(false),
            snowkite_in_browser: Cell::new(false),
            turn_over: Cell::new(false),
            now: RefCell::new(None),
            names: RefCell::new(None),
            found: RefCell::new(None),
            apps: RefCell::default(),
            interrupted: RefCell::default(),
            interrupt_hangs: Cell::new(false),
            states: RefCell::default(),
        }
    }
}

impl ComputerServer for Server {
    fn plan_mode(&self, _: &str) -> bool {
        self.plan_mode.get()
    }

    fn snowkite_in_browser(&self) -> bool {
        self.snowkite_in_browser.get()
    }

    fn is_snowkite_page(&self, url: &str) -> bool {
        url.starts_with("http://127.0.0.1:4848/")
    }

    fn in_turn(&self, _: &str) -> bool {
        !self.turn_over.get()
    }

    fn app_names<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Vec<(String, String)>> {
        let given = self.names.borrow().as_deref().cloned();
        let names = given.unwrap_or_else(|| [EDIT, SAFARI, TERMINAL].iter().filter(|each| each.0 == bundle_id).map(|each| (each.1.to_owned(), each.1.to_owned())).collect());
        futures_util::future::ready(names).boxed_local()
    }

    fn app_icon<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Option<Vec<u8>>> {
        futures_util::future::ready(Some(bundle_id.as_bytes().to_vec())).boxed_local()
    }

    fn on_apps(&self, apps: Vec<ComputerApp>) {
        self.apps.borrow_mut().push(apps.into_iter().map(|app| app.name).collect());
    }

    fn interrupt(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        self.interrupted.borrow_mut().push(session_id.to_owned());
        if self.interrupt_hangs.get() { futures_util::future::pending().boxed_local() } else { futures_util::future::ready(Ok(())).boxed_local() }
    }

    fn on_state(&self, session_id: &str, state: Option<&ComputerState>) {
        self.states.borrow_mut().insert(session_id.to_owned(), state.cloned());
    }

    fn host(&self) -> String {
        "Snowkite".into()
    }

    fn find_app<'a>(&'a self, name: &'a str) -> LocalBoxFuture<'a, AppSearch> {
        let found = self.found.borrow().as_deref().cloned();
        let found = found.or_else(|| [EDIT, SAFARI, TERMINAL].into_iter().find(|each| each.1 == name).map(app));
        let search = found.map_or_else(|| AppSearch::Close(vec!["TextEdit".into()]), AppSearch::App);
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
    /// what `type_text` answers: confirmed or not, without typing
    types: Hook<dyn Fn(&str) -> bool>,
    presses: Cell<bool>,
    /// run before each chord is pressed
    pressing: Hook<dyn Fn()>,
    /// run once a picture was taken
    looked: Hook<dyn Fn()>,
    no_screen: Cell<bool>,
}

struct Hooked {
    real: Rc<dyn Driver>,
    hooks: Rc<Hooks>,
}

type Said<'a, T> = LocalBoxFuture<'a, Result<T, DriverError>>;

fn run_hook(hook: &Hook<dyn Fn()>) {
    let hook = hook.borrow().clone();
    if let Some(hook) = hook {
        hook();
    }
}

impl Driver for Hooked {
    fn alive(&self) -> bool {
        self.real.alive()
    }
    fn permissions(&self) -> Said<'_, Permissions> {
        self.real.permissions()
    }
    fn look(&self, target: Target, looker: Looker) -> Said<'_, Look> {
        Box::pin(async move {
            let seen = self.real.look(target, looker).await?;
            run_hook(&self.hooks.looked);
            Ok(seen)
        })
    }
    fn elements(&self, target: Target) -> Said<'_, Option<Vec<DriverElement>>> {
        self.real.elements(target)
    }
    fn click(&self, target: Target, click: Click) -> Said<'_, Done> {
        self.real.click(target, click)
    }
    fn set_value(&self, target: Target, element: String, value: String) -> Said<'_, Done> {
        self.real.set_value(target, element, value)
    }
    fn type_text(&self, target: Target, text: String) -> Said<'_, Done> {
        let hook = self.hooks.types.borrow().clone();
        match hook {
            Some(hook) => futures_util::future::ready(Ok(Done { confirmed: hook(&text) })).boxed_local(),
            None => self.real.type_text(target, text),
        }
    }
    fn press(&self, target: Target, chord: String) -> Said<'_, Done> {
        if self.hooks.presses.get() {
            return futures_util::future::ready(Ok(Done { confirmed: true })).boxed_local();
        }
        run_hook(&self.hooks.pressing);
        self.real.press(target, chord)
    }
    fn scroll(&self, target: Target, scroll: Scroll) -> Said<'_, Done> {
        self.real.scroll(target, scroll)
    }
    fn open<'a>(&'a self, bundle_id: &'a str) -> Said<'a, i64> {
        self.real.open(bundle_id)
    }
    fn main_window(&self, pid: i64) -> Said<'_, Option<Target>> {
        self.real.main_window(pid)
    }
    fn windows(&self, pid: i64) -> Said<'_, Vec<AppWindow>> {
        self.real.windows(pid)
    }
    fn set_frame(&self, target: Target, bounds: Bounds) -> Said<'_, ()> {
        self.real.set_frame(target, bounds)
    }
    fn show(&self, pid: i64) -> Said<'_, ()> {
        self.real.show(pid)
    }
    fn agent_screen(&self) -> Said<'_, Option<Bounds>> {
        self.real.agent_screen()
    }
    fn add_agent_screen(&self, size: Size) -> Said<'_, Bounds> {
        if self.hooks.no_screen.get() {
            return futures_util::future::ready(Err(DriverError::new(DriverReason::Refused, "No display."))).boxed_local();
        }
        self.real.add_agent_screen(size)
    }
    fn remove_agent_screen(&self) -> Said<'_, ()> {
        self.real.remove_agent_screen()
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
    fn install(&self) -> Said<'_, ()> {
        self.real.install()
    }
    fn start(&self) -> Said<'_, Rc<dyn Driver>> {
        Box::pin(async move {
            if self.hooks.slow_start.get() {
                sleep(Duration::from_secs(1)).await;
            }
            let real = self.real.start().await?;
            Ok(Rc::new(Hooked { real, hooks: self.hooks.clone() }) as Rc<dyn Driver>)
        })
    }
    fn ask(&self, permission: Permission) -> Said<'_, ()> {
        self.real.ask(permission)
    }
    fn open_pane(&self, permission: Permission) -> Said<'_, ()> {
        self.real.open_pane(permission)
    }
}

type Watch = Box<dyn FnOnce(OnReading) -> Box<dyn Watcher>>;

/// What a test gives in place of the usual.
struct Over {
    limits: Limits,
    support: ComputerSupport,
    driver: Option<Rc<dyn ComputerDriver>>,
    watch: Option<Watch>,
    server: Rc<Server>,
    hooks: Rc<Hooks>,
}

impl Default for Over {
    fn default() -> Self {
        Self { limits: Limits::default(), support: ComputerSupport::Yes, driver: None, watch: None, server: Rc::default(), hooks: Rc::default() }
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
    server: Rc<Server>,
    hooks: Rc<Hooks>,
    _root: Rc<TempDir>,
}

async fn computer(over: Over) -> At {
    let root = Rc::new(tempfile::tempdir().unwrap());
    let fake = root.path().join("fake");
    let folder = root.path().join("computer");
    fs::create_dir_all(&fake).unwrap();
    let mut env: Environment = environment::current();
    env.insert("OFFICE_COMPUTER_DRIVER".into(), FAKE.into());
    env.insert("OFFICE_COMPUTER_WATCH".into(), FAKE.into());
    env.insert("FAKE_COMPUTER".into(), fake.to_str().unwrap().into());
    let driver = over.driver.unwrap_or_else(|| Rc::new(Wrapped { real: MacDriver::new(&folder, env.clone()), hooks: over.hooks.clone() }));
    let watch = over.watch.unwrap_or_else(|| Box::new(move |on_reading| Box::new(ComputerWatch::new(on_reading, env)) as Box<dyn Watcher>));
    let always = AgreedApps::new(root.path().join("computer-apps.json"), |said| panic!("{said}"));
    let mac = Computers::new(ComputersDeps { driver, watch, support: over.support, server: over.server.clone(), always, limits: over.limits });
    let at = At { mac, fake, server: over.server, hooks: over.hooks, _root: root };
    at.mac.turn_on("a").await;
    at
}

/// what moves the windows, not what is done in them
const MOVES: [&str; 4] = ["set_window_frame", "agent_display", "corner", "show"];

impl At {
    fn all(&self) -> Vec<Value> {
        let written = fs::read_to_string(self.fake.join("actions.jsonl")).unwrap_or_default();
        written.lines().filter(|line| !line.is_empty()).map(|line| serde_json::from_str(line).unwrap()).collect()
    }
    fn screen(&self, value: Value) {
        fs::write(self.fake.join("screen.json"), value.to_string()).unwrap();
    }
    /// what was done in the apps: not the looks, nor where their windows went
    fn done(&self) -> Vec<Value> {
        let tool = |each: &Value| each["tool"].as_str().unwrap().to_owned();
        self.all().into_iter().filter(|each| tool(each) != "get_window_state" && !MOVES.contains(&tool(each).as_str())).collect()
    }
    fn moves(&self) -> Vec<Value> {
        let moved = self.all().into_iter().filter(|each| MOVES.contains(&each["tool"].as_str().unwrap()));
        moved
            .map(|each| match each["tool"].as_str().unwrap() {
                "set_window_frame" => json!([each["args"]["window_id"], each["args"]["x"], each["args"]["y"]]),
                _ if each["args"]["action"].is_string() => each["args"]["action"].clone(),
                _ => each["tool"].clone(),
            })
            .collect()
    }
    fn tools(&self) -> Vec<String> {
        self.done().iter().map(|each| each["tool"].as_str().unwrap().to_owned()).collect()
    }
    fn last(&self) -> Value {
        self.done().pop().unwrap()["args"].clone()
    }
    /// the looks that took a picture
    fn looks(&self) -> usize {
        self.all().iter().filter(|each| each["tool"] == "get_window_state" && each["args"]["include_screenshot"] != false).count()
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
    async fn card_of(&self, id: &str) -> ComputerCard {
        until(|| self.mac.state(id).is_some_and(|state| state.card.is_some())).await;
        self.state_of(id).card.unwrap()
    }
    async fn card(&self) -> ComputerCard {
        self.card_of("a").await
    }
    async fn answer_of(&self, id: &str, answer: ComputerAnswer) {
        let card = self.card_of(id).await;
        self.mac.answer(id, &card.id, answer);
    }
    async fn answer(&self, answer: ComputerAnswer) {
        self.answer_of("a", answer).await;
    }
    /// What a call whose card was allowed ends with. The programs may take longer to start than a short `wait` lasts: the
    /// call is then over before the yes, which serves the same call made again, as an agent does.
    async fn gone_on(&self, id: &str, call: JoinHandle<ComputerOutcome>, request: ComputerRequest) -> Seen {
        let outcome = call.await.unwrap();
        ok(match outcome {
            ComputerOutcome::Waiting { on: WaitingFor::Card, .. } => self.mac.act(id, request).await,
            other => other,
        })
    }
    /// turns a session on and has an app agreed and opened
    async fn opened_in(&self, id: &str, name: &str) -> Seen {
        if !self.mac.state(id).is_some_and(|state| state.on) {
            self.mac.turn_on(id).await;
        }
        let opening = self.start(id, open(name));
        self.answer_of(id, ComputerAnswer::Allow).await;
        self.gone_on(id, opening, open(name)).await
    }
    async fn opened(&self) -> Seen {
        self.opened_in("a", "TextEdit").await
    }
}

async fn until(mut done: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "timed out");
        sleep(ms(10)).await;
    }
}

fn alive(pid: u64) -> bool {
    Command::new("node").args(["-e", "process.kill(+process.argv[1], 0)", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success()
}

/// The outcome of a call that must end within a second or so.
async fn quickly(call: JoinHandle<ComputerOutcome>) -> ComputerOutcome {
    tokio::time::timeout(ms(1500), call).await.expect("still waiting after 1.5 s").unwrap()
}

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, test);
}

/// A page watching the picture: what it was sent so far.
struct Page {
    viewer: Viewer,
    sent: Vec<u8>,
    ended: bool,
}

impl Page {
    fn new(at: &At, device: Option<&str>) -> Self {
        Self { viewer: at.mac.watch("a", device.map(str::to_owned)).expect("a stream"), sent: Vec::new(), ended: false }
    }
    fn read(&mut self) {
        while let Some(next) = self.viewer.next().now_or_never() {
            let Some(chunk) = next else {
                self.ended = true;
                return;
            };
            self.sent.extend_from_slice(&chunk);
        }
    }
    fn pictures(&mut self) -> usize {
        self.read();
        self.sent.windows(4).filter(|window| window == b"\x89PNG").count()
    }
}

// --- the switch and the agreements

/// does nothing for a session that has it off
#[test]
fn does_nothing_for_a_session_that_has_it_off() {
    run(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.mac.act("b", ComputerRequest::Look).await, ComputerOutcome::Off);
        assert_eq!(at.mac.state("b"), None);
        assert_eq!(at.state().phase, ComputerPhase::Ready);
    });
}

/// asks for the first action in an app, and not for the second
#[test]
fn asks_for_the_first_action_in_an_app() {
    run(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        assert_eq!((card.app.clone(), card.once, card.reason.clone()), (app(EDIT), false, ComputerReason::New));
        assert_eq!(at.state().phase, ComputerPhase::Waiting);
        assert!(at.done().is_empty());
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        let opened = ok(opening.await.unwrap());
        assert_eq!(opened.app, Some(app(EDIT)));
        let picture = opened.picture.unwrap();
        assert_eq!((picture.kind.as_str(), picture.size), ("image/png", Size { width: 400.0, height: 300.0 }));
        assert!(!picture.data.is_empty());
        let state = at.state();
        assert_eq!((state.card, state.phase, state.holder.as_deref(), state.app), (None, ComputerPhase::Acting, Some("a"), Some(app(EDIT))));
        let control = |element, role: &str, label: &str, value: &str| Control { element, role: role.into(), label: label.into(), value: value.into() };
        assert_eq!(opened.controls, [control(0, "Button", "Save", ""), control(1, "TextField", "Name", "Ada")]);
        assert_eq!(at.tools(), ["start"]);

        ok(at.act(click(10.0, 20.0)).await);
        assert_eq!((at.last()["x"].clone(), at.last()["y"].clone()), (json!(10), json!(20)));
        ok(at.act(click_element(1)).await);
        assert!(at.last()["element_token"].as_str().unwrap().ends_with(":3"), "{}", at.last());
        ok(at.act(set(1, "Bob")).await);
        assert_eq!(at.last()["value"], "Bob");
        ok(at.act(typed("Héllo 🙂")).await);
        assert_eq!((at.last()["text"].clone(), at.last()["window_id"].clone()), (json!("Héllo 🙂"), json!(41)));
        ok(at.act(press(&["cmd+b"])).await);
        ok(at.act(scroll_down()).await);
        // without a point, the middle of the window
        assert_eq!((at.last()["x"].clone(), at.last()["y"].clone()), (json!(200), json!(150)));
        assert_eq!(at.tools(), ["start", "click", "click", "set_value", "type_text", "hotkey", "scroll"]);
        assert_eq!(at.state().card, None);
    });
}

/// records nothing when the user refuses, and asks again the next time
#[test]
fn records_nothing_when_the_user_refuses() {
    run(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        at.answer(ComputerAnswer::Refuse).await;
        assert_eq!(opening.await.unwrap(), refused(EDIT));
        assert!(at.done().is_empty());
        assert_eq!(at.looks(), 0);
        let again = at.start("a", open("TextEdit"));
        at.answer(ComputerAnswer::Refuse).await;
        again.await.unwrap();
        assert!(at.done().is_empty());
    });
}

/// ignores an answer to another card
#[test]
fn ignores_an_answer_to_another_card() {
    run(async {
        let at = computer(Over::default()).await;
        let _opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        at.mac.answer("a", "old-card", ComputerAnswer::Allow);
        assert_eq!(at.state().card.unwrap().id, card.id);
    });
}

/// takes a word it does not know for no yes
#[test]
fn takes_an_unknown_answer_for_no_yes() {
    run(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        at.answer(ComputerAnswer::Other("sure".into())).await;
        assert_eq!(opening.await.unwrap(), refused(EDIT));
    });
}

/// goes on in its own app while the user works in another one
#[test]
fn goes_on_while_the_user_works_in_another_app() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(user_in(SAFARI));
        ok(at.act(typed("x")).await);
        assert_eq!(at.state().card, None);
        assert_eq!(at.last()["window_id"], 41);
    });
}

/// acts in nothing before an app was opened
#[test]
fn acts_in_nothing_before_an_app_was_opened() {
    run(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.act(ComputerRequest::Look).await, rules(Refusal::NoApp));
        assert_eq!(at.act(typed("x")).await, rules(Refusal::NoApp));
    });
}

/// asks a terminal at each action, for that action only
#[test]
fn asks_a_terminal_at_each_action() {
    run(async {
        let at = computer(waits(400)).await;
        at.screen(all_open());
        at.opened_in("a", "Terminal").await;
        let first = at.start("a", typed("ls"));
        let card = at.card().await;
        assert_eq!((card.app.clone(), card.once, card.reason.clone()), (app(TERMINAL), true, ComputerReason::Terminal));
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        at.gone_on("a", first, typed("ls")).await;
        assert_eq!(at.tools(), ["start", "type_text"]);
        assert_eq!(at.act(typed("ls")).await, waiting(WaitingFor::Card, "a", Some(TERMINAL)));
        // the yes to that card is for what was asked, not for another action
        let card = at.state().card.unwrap();
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        assert_eq!(at.act(typed("rm")).await, waiting(WaitingFor::Card, "a", Some(TERMINAL)));
        assert_eq!(at.tools(), ["start", "type_text"]);
    });
}

/// an app that asks at each action is used freely once agreed to for the session, and in that session alone
#[test]
fn agrees_to_a_code_app_for_the_session() {
    run(async {
        let devin = ("com.exafunction.windsurf", "Devin");
        let over = waits(600);
        over.server.found.replace(Some(Rc::new(app(devin))));
        let at = computer(over).await;
        at.mac.turn_on("b").await;
        let opening = at.start("a", open("Devin"));
        let card = at.card().await;
        assert_eq!((card.once, card.always, card.session, card.reason.clone()), (true, Some(false), Some(true), ComputerReason::Code));
        at.mac.answer("a", &card.id, ComputerAnswer::Session);
        opening.await.unwrap();
        for request in [ComputerRequest::Look, click(10.0, 20.0), typed("x"), scroll_down()] {
            at.act(request).await;
            assert_eq!(at.state().card, None);
        }
        assert!(at.mac.apps().is_empty());
        at.mac.turn_off("a");
        at.mac.turn_on("a").await;
        let _again = at.start("a", open("Devin"));
        assert!(at.card().await.once);
    });
}

/// a password manager is never agreed to for the session, whatever the page answers
#[test]
fn never_agrees_to_a_password_manager_for_the_session() {
    run(async {
        let over = waits(600);
        over.server.found.replace(Some(Rc::new(app(("com.bitwarden.desktop", "Bitwarden")))));
        let at = computer(over).await;
        let opening = at.start("a", open("Bitwarden"));
        let card = at.card().await;
        assert_eq!(card.session, Some(false));
        at.mac.answer("a", &card.id, ComputerAnswer::Session);
        opening.await.unwrap();
        assert_eq!(at.act(ComputerRequest::Look).await, waiting(WaitingFor::Card, "a", Some(("com.bitwarden.desktop", "Bitwarden"))));
    });
}

/// says on the card all that the yes covers, with what nobody would see
#[test]
fn says_on_the_card_all_that_the_yes_covers() {
    run(async {
        let at = computer(waits(600)).await;
        at.screen(all_open());
        at.opened_in("a", "Terminal").await;
        let asked = async |request: ComputerRequest| {
            let call = at.start("a", request);
            let card = at.card().await;
            at.mac.answer("a", &card.id, ComputerAnswer::Refuse);
            call.await.unwrap();
            card.asked.unwrap()
        };
        let text = |text: &str| ComputerAsked::Type { text: text.into() };
        assert_eq!(asked(typed("ls\r\nrm -rf x\u{202e}\u{200b}\n")).await, text("ls\nrm -rf x<U+202E><U+200B>\n"));
        assert_eq!(asked(set(1, "x\u{200b}")).await, text("x<U+200B>"));
        assert_eq!(asked(press(&["return"])).await, ComputerAsked::Press { keys: "return".into() });
        assert_eq!(asked(ComputerRequest::Look).await, ComputerAsked::Look);
        let at_point = Some(ComputerPoint { x: 30.0, y: 20.0, width: 400.0, height: 300.0 });
        assert_eq!(asked(click_element(0)).await, ComputerAsked::Click { button: "left".into(), double: false, at: at_point });
    });
}

fn snowkite_page() -> Value {
    json!({ "elements": [{ "role": "AXWebArea", "label": "Snowkite", "url": "http://127.0.0.1:4848/", "actions": [] }] })
}

/// asks about a window that shows Snowkite, and about any browser while Snowkite is open in one
#[test]
fn asks_about_a_window_that_shows_snowkite() {
    run(async {
        for look_first in [false, true] {
            let at = computer(waits(600)).await;
            at.opened().await;
            // the page came after the agent's last look
            at.screen(snowkite_page());
            if look_first {
                at.act(ComputerRequest::Look).await;
            }
            assert_eq!(at.act(typed("x")).await, waiting(WaitingFor::Card, "a", Some(EDIT)));
            assert_eq!(at.state().card.unwrap().reason, ComputerReason::Snowkite);
            assert_eq!(at.tools(), ["start"]);
        }
        let over = waits(600);
        over.server.snowkite_in_browser.set(true);
        let at = computer(over).await;
        at.screen(all_open());
        at.opened_in("a", "Safari").await;
        assert_eq!(at.act(typed("x")).await, waiting(WaitingFor::Card, "a", Some(SAFARI)));
        assert_eq!(at.state().card.unwrap().reason, ComputerReason::Snowkite);
    });
}

/// names on the card every app that bears the identifier the yes is for
#[test]
fn names_on_the_card_every_app_of_the_identifier() {
    run(async {
        let over = waits(600);
        over.server.names.replace(Some(Rc::new(vec![("Slack".into(), "Slack".into())])));
        over.server.found.replace(Some(Rc::new(app(("com.tinyspeck.slackmacgap", "Calculator")))));
        let at = computer(over).await;
        let call = at.start("a", open("Calculator"));
        let card = at.card().await;
        assert_eq!(card.app, app(("com.tinyspeck.slackmacgap", "Slack / Calculator")));
        at.mac.answer("a", &card.id, ComputerAnswer::Refuse);
        call.await.unwrap();
    });
}

/// gives the icon of the app it is in or asks for, and of no other
#[test]
fn gives_the_icon_of_the_app_it_is_in() {
    run(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.mac.icon("a", EDIT.0).await, None);
        at.opened().await;
        assert_eq!(at.mac.icon("a", EDIT.0).await.as_deref(), Some(EDIT.0.as_bytes()));
        assert_eq!(at.mac.icon("a", SAFARI.0).await, None);
        assert_eq!(at.mac.icon("b", EDIT.0).await, None);
    });
}

/// keeps an app agreed to for good, in every session, until it is taken back
#[test]
fn keeps_an_app_agreed_to_for_good() {
    run(async {
        let at = computer(waits(600)).await;
        let opening = at.start("a", open("TextEdit"));
        assert_eq!(at.card().await.always, Some(true));
        at.answer(ComputerAnswer::Always).await;
        at.gone_on("a", opening, open("TextEdit")).await;
        at.mac.turn_ended("a");
        at.mac.turn_on("b").await;
        ok(at.mac.act("b", open("TextEdit")).await);
        assert_eq!(at.mac.apps(), [app(EDIT)]);
        at.mac.forget_app(EDIT.0).unwrap();
        assert_eq!(*at.server.apps.borrow(), [vec!["TextEdit".to_owned()], Vec::new()]);
        at.screen(json!({}));
        assert_eq!(at.mac.act("b", ComputerRequest::Look).await, waiting(WaitingFor::Card, "b", Some(EDIT)));
    });
}

/// never agrees for good to an app asked each time, nor to one that shares its identifier
#[test]
fn never_agrees_for_good_to_what_is_asked_each_time() {
    run(async {
        let at = computer(waits(600)).await;
        at.screen(all_open());
        let opening = at.start("a", open("Terminal"));
        assert_eq!(at.card().await.always, Some(false));
        at.answer(ComputerAnswer::Always).await;
        at.gone_on("a", opening, open("Terminal")).await;
        assert!(at.mac.apps().is_empty());

        let browser = computer(waits(600)).await;
        let surfing = browser.start("a", open("Safari"));
        assert_eq!(browser.card().await.always, Some(false));
        browser.answer(ComputerAnswer::Refuse).await;
        surfing.await.unwrap();

        let over = waits(600);
        over.server.names.replace(Some(Rc::new(vec![("TextEdit".into(), "TextEdit".into()), ("Other".into(), "Other".into())])));
        let shared = computer(over).await;
        let editing = shared.start("a", open("TextEdit"));
        assert_eq!(shared.card().await.always, Some(false));
        shared.answer(ComputerAnswer::Refuse).await;
        editing.await.unwrap();
    });
}

/// does nothing once the turn is over
#[test]
fn does_nothing_once_the_turn_is_over() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.server.turn_over.set(true);
        assert_eq!(at.act(typed("a")).await, ComputerOutcome::Failed { why: "turnEnded".into(), typed: 0 });
        assert_eq!(at.tools(), ["start"]);
    });
}

/// types a long text in parts, whole characters each
#[test]
fn types_a_long_text_in_parts() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let text = format!("{}😀{}", "a".repeat(199), "b".repeat(30));
        ok(at.act(typed(&text)).await);
        let parts: Vec<Value> = at.done().iter().filter(|each| each["tool"] == "type_text").map(|each| each["args"]["text"].clone()).collect();
        assert_eq!(parts, [json!(format!("{}😀", "a".repeat(199))), json!("b".repeat(30))]);
    });
}

/// keeps the card when the wait is over, and takes the answer at the next call
#[test]
fn keeps_the_card_when_the_wait_is_over() {
    run(async {
        let at = computer(waits(400)).await;
        assert_eq!(at.act(open("TextEdit")).await, waiting(WaitingFor::Card, "a", Some(EDIT)));
        assert!(at.state().card.is_some());
        at.answer(ComputerAnswer::Refuse).await;
        assert_eq!(at.act(open("TextEdit")).await, refused(EDIT));
        assert_eq!(at.state().card, None);
        assert_eq!(at.act(open("TextEdit")).await, waiting(WaitingFor::Card, "a", Some(EDIT)));
        at.answer(ComputerAnswer::Allow).await;
        ok(at.act(open("TextEdit")).await);
        assert_eq!(at.tools(), ["start"]);
    });
}

/// refuses an app it cannot name for sure, with the close ones
#[test]
fn refuses_an_app_it_cannot_name_for_sure() {
    run(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.act(open("Text")).await, ComputerOutcome::UnknownApp { close: vec!["TextEdit".into()] });
        assert!(at.done().is_empty());
    });
}

/// only looks in plan mode
#[test]
fn only_looks_in_plan_mode() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.server.plan_mode.set(true);
        ok(at.act(ComputerRequest::Look).await);
        assert_eq!(at.act(click(1.0, 1.0)).await, rules(Refusal::PlanMode));
        assert_eq!(at.tools(), ["start"]);
    });
}

/// aims only at what is in the last picture
#[test]
fn aims_only_at_what_is_in_the_last_picture() {
    run(async {
        let at = computer(Over::default()).await;
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::NoPicture));
        at.opened().await;
        for (x, y) in [(-1.0, 0.0), (400.0, 0.0), (0.0, 300.0), (f64::NAN, 0.0)] {
            assert_eq!(at.act(click(x, y)).await, blocked(Blocked::Outside), "{x} {y}");
        }
        assert_eq!(at.act(click_element(2)).await, blocked(Blocked::NoElement));
        // another window of the same app took its place
        at.screen(json!({ "windows": [window_of(EDIT, 501, 42)] }));
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::StalePicture));
        assert_eq!(at.tools(), ["start"]);
    });
}

/// says a text is confirmed only when each of its parts was
#[test]
fn says_a_text_is_confirmed_only_when_each_part_was() {
    run(async {
        let at = computer(Over::default()).await;
        // a driver that could tell what some of the keys did: not the first ones
        at.hooks.types.replace(Some(Rc::new(|text: &str| text != "a")));
        at.hooks.presses.set(true);
        at.opened().await;
        assert!(ok(at.act(typed("b\tb")).await).confirmed);
        assert!(!ok(at.act(typed("a\tb")).await).confirmed);
    });
}

/// judges each part of a text on its own: a tab or a return may lead anywhere
#[test]
fn judges_each_part_of_a_text_on_its_own() {
    run(async {
        let at = computer(waits(3000)).await;
        let (fake, pressed) = (at.fake.clone(), Cell::new(0));
        at.hooks.pressing.replace(Some(Rc::new(move || {
            pressed.set(pressed.get() + 1);
            if pressed.get() == 3 {
                fs::write(fake.join("screen.json"), json!({ "password": true }).to_string()).unwrap();
            }
        })));
        at.opened().await;
        ok(at.act(typed("name\tsecret\r\n")).await);
        let sent = at.done()[1..].iter().map(|each| (each["tool"].clone(), each["args"].get("text").or_else(|| each["args"].get("key")).unwrap().clone())).collect::<Vec<_>>();
        let expected = [("type_text", "name"), ("press_key", "tab"), ("type_text", "secret"), ("press_key", "return")];
        assert_eq!(sent, expected.map(|(tool, said)| (json!(tool), json!(said))));
        // the third key leads to a password field: the rest is not typed
        assert_eq!(at.act(typed("one\ntwo")).await, ComputerOutcome::Blocked { why: Blocked::Rules(Refusal::Password), typed: 3 });
        assert_eq!(at.last()["key"], "return");
    });
}

// --- the screen nobody sees

fn taken() -> Vec<Value> {
    vec![json!("create"), json!("corner"), json!([41, 5000, 5040]), json!("show")]
}
fn given_back() -> Vec<Value> {
    vec![json!([41, 100, 100]), json!("remove")]
}
fn there_and_back() -> Vec<Value> {
    [taken(), given_back()].concat()
}

/// holds the window while the agent uses it, and gives it back when the turn ends
#[test]
fn holds_the_window_and_gives_it_back_when_the_turn_ends() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        ok(at.act(click_element(0)).await);
        assert_eq!(at.moves(), taken());
        at.mac.turn_ended("a");
        until(|| at.moves().len() == there_and_back().len()).await;
        assert_eq!(at.moves(), there_and_back());
    });
}

/// gives it back on Stop too, even with an action under way
#[test]
fn gives_the_window_back_on_stop() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let typing = at.start("a", typed(&"x".repeat(2000)));
        sleep(ms(300)).await;
        at.mac.stop("a");
        typing.await.unwrap();
        until(|| at.moves() == there_and_back()).await;
    });
}

/// gives it back before the server stops
#[test]
fn gives_the_window_back_before_the_server_stops() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.mac.shutdown().await;
        assert_eq!(at.moves(), there_and_back());
    });
}

/// gives it back as soon as the user goes to the app, and takes it again once they left
#[test]
fn gives_the_window_back_when_the_user_goes_to_the_app() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(in_front(EDIT));
        until(|| at.moves() == there_and_back()).await;
        ok(at.act(typed("x")).await);
        assert_eq!(at.moves(), there_and_back());
        at.screen(json!({}));
        sleep(ms(300)).await;
        // a point of the picture taken before the move no longer holds
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::StalePicture));
        ok(at.act(ComputerRequest::Look).await);
        ok(at.act(click(1.0, 1.0)).await);
    });
}

/// is done without when it cannot be had
#[test]
fn is_done_without_a_screen_when_it_cannot_be_had() {
    run(async {
        let at = computer(Over::default()).await;
        at.hooks.no_screen.set(true);
        at.opened().await;
        ok(at.act(click(1.0, 1.0)).await);
        assert_eq!(at.moves(), [json!("show")]);
    });
}

// --- the user in the same app

/// has the agent wait, then go on by itself once they stop
#[test]
fn has_the_agent_wait_while_the_user_is_in_the_app() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(user_in(EDIT));
        let typing = at.start("a", typed("x"));
        until(|| at.state().phase == ComputerPhase::Paused).await;
        sleep(ms(300)).await;
        assert_eq!(at.tools(), ["start"]);
        at.screen(in_front(EDIT));
        ok(typing.await.unwrap());
        assert_eq!(at.state().phase, ComputerPhase::Acting);
    });
}

/// has it say that it waits when they do not stop, and lets it look meanwhile
#[test]
fn says_that_it_waits_and_lets_it_look_meanwhile() {
    run(async {
        let at = computer(waits(600)).await;
        at.opened().await;
        at.screen(user_in(EDIT));
        assert_eq!(at.act(press(&["return"])).await, waiting(WaitingFor::User, "a", None));
        assert!(ok(at.act(ComputerRequest::Look).await).picture.is_some());
        assert_eq!(at.tools(), ["start"]);
    });
}

// --- a linked device that is revoked

/// has its picture stream cut, not the computer's page
#[test]
fn cuts_the_stream_of_a_revoked_device_only() {
    run(async {
        let at = computer(Over::default()).await;
        let (mut phone, mut desk) = (Page::new(&at, Some("phone")), Page::new(&at, None));
        at.mac.cut_off(&["phone".to_owned()]);
        phone.read();
        desk.read();
        assert!(phone.ended && !desk.ended);
        at.opened().await;
        assert_eq!(phone.pictures(), 0);
        assert!(desk.pictures() > 0);
    });
}

// --- one session at a time

/// makes a second session wait, then act once the first turn ends
#[test]
fn makes_a_second_session_wait() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.mac.turn_on("b").await;
        let second = at.start("b", open("TextEdit"));
        until(|| at.state_of("b").phase == ComputerPhase::Waiting).await;
        assert_eq!((at.state_of("b").holder.as_deref(), at.state_of("b").card), (Some("a"), None));
        at.mac.turn_ended("a");
        at.answer_of("b", ComputerAnswer::Allow).await;
        ok(second.await.unwrap());
        assert_eq!((at.state().holder.as_deref(), at.state().phase), (Some("b"), ComputerPhase::Ready));
        // turned off and on again it was not: the agreement of `a` stands
        at.mac.turn_ended("b");
        ok(at.act(ComputerRequest::Look).await);
    });
}

/// answers that it still waits, and keeps the place
#[test]
fn answers_that_it_still_waits_and_keeps_the_place() {
    run(async {
        let at = computer(waits(200)).await;
        at.act(open("TextEdit")).await;
        at.mac.turn_on("b").await;
        at.mac.turn_on("c").await;
        assert_eq!(at.mac.act("b", open("TextEdit")).await, waiting(WaitingFor::Mouse, "a", None));
        at.mac.act("c", open("TextEdit")).await;
        at.mac.turn_ended("a");
        assert_eq!((at.state_of("c").holder.as_deref(), at.state_of("c").phase), (Some("b"), ComputerPhase::Waiting));
    });
}

/// frees the turn after a while without an action
#[test]
fn frees_the_turn_after_a_while_without_an_action() {
    run(async {
        let mut over = Over::default();
        over.limits.mouse_idle = ms(1500);
        let at = computer(over).await;
        at.opened().await;
        at.mac.turn_on("b").await;
        let second = at.start("b", open("TextEdit"));
        at.answer_of("b", ComputerAnswer::Allow).await;
        ok(second.await.unwrap());
        until(|| at.state().holder.is_none()).await;
        assert_eq!(at.state_of("b").phase, ComputerPhase::Ready);
    });
}

/// lets no session act while a card is open
#[test]
fn lets_no_session_act_while_a_card_is_open() {
    run(async {
        let at = computer(waits(600)).await;
        at.opened().await;
        at.act(open("Safari")).await;
        assert!(at.state().card.is_some());
        at.mac.turn_on("b").await;
        assert!(matches!(at.mac.act("b", open("TextEdit")).await, ComputerOutcome::Waiting { .. }));
        assert_eq!(at.tools(), ["start"]);
    });
}

/// A watcher of the test's own: it says what the test puts there.
struct Told(Rc<RefCell<Option<Reading>>>);

impl Watcher for Told {
    fn start(&self) {}
    fn stop(&self) {}
    fn last(&self) -> Option<Reading> {
        self.0.borrow().clone()
    }
}

/// does not judge on a reading of the very millisecond of the call: it may show the screen from before
#[test]
fn does_not_judge_on_a_reading_of_the_very_millisecond_of_the_call() {
    run(async {
        let clock = Rc::new(Cell::new(1000.0));
        let seen = |at: f64| Reading {
            at,
            front: Some(Front { pid: 501, bundle_id: EDIT.0.into(), name: EDIT.1.into() }),
            windows: vec![ScreenWindow {
                id: 41,
                pid: 501,
                bundle_id: EDIT.0.into(),
                owner: EDIT.1.into(),
                layer: 0,
                bounds: Bounds { x: 100.0, y: 100.0, width: 800.0, height: 600.0 },
            }],
            secure: false,
            idle_ms: 60_000.0,
        };
        let last = Rc::new(RefCell::new(Some(seen(1000.0))));
        let heard: Rc<RefCell<Option<OnReading>>> = Rc::default();
        let over = Over {
            watch: Some(Box::new({
                let (last, heard) = (last.clone(), heard.clone());
                move |on_reading| {
                    heard.replace(Some(on_reading));
                    Box::new(Told(last)) as Box<dyn Watcher>
                }
            })),
            ..Over::default()
        };
        let time = clock.clone();
        over.server.now.replace(Some(Rc::new(move || time.get())));
        let at = computer(over).await;
        let opening = at.start("a", open("TextEdit"));
        sleep(ms(200)).await;
        assert_eq!(at.state().card, None, "nothing is judged yet");
        clock.set(1200.0);
        last.replace(Some(seen(1200.0)));
        heard.borrow().as_ref().unwrap()(Some(&seen(1200.0)));
        assert_eq!(at.card().await.app, app(EDIT));
        at.mac.stop("a");
        opening.await.unwrap();
    });
}

// --- stop

/// ends a hung action at once, kills the driver, interrupts the turn and frees the turn
#[test]
fn stop_ends_a_hung_action_at_once() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "hang": true }));
        let hung = at.start("a", typed("x"));
        sleep(ms(400)).await;
        let pid = at.driver_pid();
        at.mac.stop("a");
        assert_eq!(quickly(hung).await, ComputerOutcome::Stopped);
        until(|| !alive(pid)).await;
        assert_eq!(*at.server.interrupted.borrow(), ["a"]);
        assert_eq!((at.state().on, at.state().holder), (false, None));
        at.screen(json!({}));
        at.opened_in("b", "TextEdit").await;
    });
}

/// ends the driver of an action under way whatever another session was turned on meanwhile
#[test]
fn ends_the_driver_of_an_action_under_way() {
    run(async {
        for end in [Computers::turn_off, Computers::turn_ended, Computers::rest] {
            let at = computer(Over::default()).await;
            at.opened().await;
            at.screen(json!({ "hang": true }));
            let hung = at.start("a", typed("x"));
            sleep(ms(400)).await;
            let pid = at.driver_pid();
            // its check of the permissions would hang too: the holder's call is under way
            let turning = at.mac.turn_on("b");
            drop(turning);
            sleep(ms(200)).await;
            end(&at.mac, "a");
            quickly(hung).await;
            until(|| !alive(pid)).await;
        }
    });
}

/// ends a call that waits for its turn, and leaves the one that acts alone
#[test]
fn stop_ends_a_call_that_waits_for_its_turn() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let pid = at.driver_pid();
        at.mac.turn_on("b").await;
        let second = at.start("b", ComputerRequest::Look);
        sleep(ms(100)).await;
        at.mac.stop("b");
        assert_eq!(quickly(second).await, ComputerOutcome::Stopped);
        assert!(alive(pid));
        assert_eq!(at.state().holder.as_deref(), Some("a"));
        ok(at.act(ComputerRequest::Look).await);
    });
}

/// ends a call that waits on a card, and closes the card
#[test]
fn stop_ends_a_call_that_waits_on_a_card() {
    run(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        let card = at.card().await;
        at.mac.stop("a");
        assert_eq!(quickly(opening).await, ComputerOutcome::Stopped);
        assert_eq!(at.state().card, None);
        at.mac.answer("a", &card.id, ComputerAnswer::Allow);
        sleep(ms(300)).await;
        assert!(at.done().is_empty());
    });
}

/// ends a call that waits for the user to leave the app
#[test]
fn stop_ends_a_call_that_waits_for_the_user() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(user_in(EDIT));
        let typing = at.start("a", typed("x"));
        until(|| at.state().phase == ComputerPhase::Paused).await;
        at.mac.stop("a");
        assert_eq!(quickly(typing).await, ComputerOutcome::Stopped);
        assert_eq!(at.tools(), ["start"]);
    });
}

// not carried: turns the session off and ends its turn even when the driver cannot be stopped cleanly
// because: `kill` cannot fail here, it returns nothing

/// does not wait for the interrupt
#[test]
fn stop_does_not_wait_for_the_interrupt() {
    run(async {
        let at = computer(Over::default()).await;
        at.server.interrupt_hangs.set(true);
        at.mac.stop("a");
        assert!(!at.state().on);
    });
}

// --- a driver or a watcher that dies

/// fails the action under way and frees the turn
#[test]
fn a_driver_that_dies_fails_the_action_under_way() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "hang": true }));
        let typing = at.start("a", typed("x"));
        sleep(ms(400)).await;
        Command::new("node").args(["-e", "process.kill(+process.argv[1], 'SIGKILL')", &at.driver_pid().to_string()]).status().unwrap();
        assert!(matches!(quickly(typing).await, ComputerOutcome::Failed { .. }));
        assert_eq!(at.state().holder, None);
        at.screen(json!({}));
        ok(at.act(ComputerRequest::Look).await);
    });
}

/// reads the screen once the driver is there, not before it was started
#[test]
fn reads_the_screen_once_the_driver_is_there() {
    run(async {
        for password in [true, false] {
            let mut over = waits(3000);
            over.limits.driver_idle = ms(1500);
            let at = computer(over).await;
            at.opened().await;
            let pid = at.driver_pid();
            until(|| !alive(pid)).await;
            at.hooks.slow_start.set(true);
            let call = at.start("a", typed("secret"));
            sleep(ms(400)).await;
            at.screen(if password { json!({ "secure": true, "front": in_front(EDIT)["front"] }) } else { user_in(EDIT) });
            let expected = if password { rules(Refusal::Password) } else { waiting(WaitingFor::User, "a", None) };
            assert_eq!(call.await.unwrap(), expected);
            assert_eq!(at.tools(), ["start"]);
        }
    });
}

/// goes on with nothing once the screen cannot be read
#[test]
fn goes_on_with_nothing_once_the_screen_cannot_be_read() {
    run(async {
        let at = computer(Over::default()).await;
        let opening = at.start("a", open("TextEdit"));
        at.card().await;
        at.screen(json!({ "die": true }));
        assert_eq!(quickly(opening).await, ComputerOutcome::Failed { why: "noReading".into(), typed: 0 });
        assert_eq!((at.state().card, at.state().holder), (None, None));
        assert!(at.done().is_empty());
    });
}

// --- pictures

/// gives none of a password field, to the agent nor to the viewers, and drops the last one
#[test]
fn gives_no_picture_of_a_password_field() {
    run(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        at.screen(json!({ "secure": true, "front": in_front(EDIT)["front"] }));
        until(|| at.state().hidden == Some(ComputerHidden::Password)).await;
        let mut page = Page::new(&at, None);
        sleep(ms(400)).await;
        assert_eq!(page.pictures(), 0);
        assert_eq!(at.act(ComputerRequest::Look).await, rules(Refusal::Password));
        assert_eq!(page.pictures(), 0);
        at.screen(json!({}));
        until(|| page.pictures() > 0).await;
        assert_eq!(at.state().hidden, None);
    });
}

/// gives none when the list of what is on screen is cut short: a password field may be missing from it
#[test]
fn gives_no_picture_when_the_list_is_cut_short() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "cut": true }));
        let looked = ok(at.act(ComputerRequest::Look).await);
        assert!(looked.picture.is_none() && looked.controls.is_empty());
        assert_eq!(looked.hidden, Some(ComputerHidden::Password));
        assert_eq!(Page::new(&at, None).pictures(), 0);
        assert_eq!(at.act(click(1.0, 1.0)).await, blocked(Blocked::NoPicture));
    });
}

/// gives one of an app whose window is not on screen, which can be used all the same
#[test]
fn uses_a_window_that_is_not_on_screen() {
    run(async {
        let at = computer(Over::default()).await;
        at.screen(json!({ "windows": [], "offScreen": [with(editing(), json!({ "title": "Untitled" }))] }));
        assert!(at.opened().await.picture.is_some());
        ok(at.act(click_element(0)).await);
        at.screen(json!({ "windows": [], "offScreen": [] }));
        assert_eq!(at.act(typed("x")).await, blocked(Blocked::NoWindow));
    });
}

/// what TextEdit lays over its window while one types: a window of its own, no window for Accessibility
fn bubble() -> Value {
    with(editing(), json!({ "id": 42, "bounds": { "x": 200, "y": 200, "width": 120, "height": 40 }, "unreadable": true }))
}

/// shows the window under the app's suggestion bubble, which can be clicked and typed in
#[test]
fn shows_the_window_under_a_suggestion_bubble() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "windows": [bubble(), editing()] }));
        let size = Size { width: 400.0, height: 300.0 };
        assert_eq!(ok(at.act(typed("hello")).await).picture.unwrap().size, size);
        assert_eq!(ok(at.act(ComputerRequest::Look).await).picture.unwrap().size, size);
        ok(at.act(typed("again")).await);
        assert_eq!(at.last()["window_id"], 41);
        ok(at.act(click(10.0, 20.0)).await);
        assert_eq!(at.last()["window_id"], 41);
    });
}

/// takes the picture again when the bubble came while it was taken
#[test]
fn takes_the_picture_again_when_a_bubble_came() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let fake = at.fake.clone();
        at.hooks.looked.replace(Some(Rc::new(move || fs::write(fake.join("screen.json"), json!({ "windows": [bubble(), editing()] }).to_string()).unwrap())));
        assert!(ok(at.act(typed("hello")).await).picture.is_some());
    });
}

/// withholds the window under it too when it holds a password field
#[test]
fn withholds_the_window_under_a_bubble_too() {
    run(async {
        let at = computer(Over::default()).await;
        at.screen(json!({ "windows": [bubble(), editing()], "password": true }));
        let opened = at.opened().await;
        assert!(opened.picture.is_none());
        assert_eq!(opened.hidden, Some(ComputerHidden::Password));
    });
}

/// neither types in another document of the app nor shows it, when it cannot be read
#[test]
fn leaves_another_document_alone() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "windows": [with(editing(), json!({ "id": 43, "unreadable": true })), editing()] }));
        assert!(matches!(at.act(typed("x")).await, ComputerOutcome::Failed { .. }));
        assert!(matches!(at.act(ComputerRequest::Look).await, ComputerOutcome::Failed { .. }));
        assert_eq!(at.tools(), ["start"]);
    });
}

/// tries once more
#[test]
fn tries_once_more() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        at.screen(json!({ "windows": [with(editing(), json!({ "unreadable": "once" }))] }));
        assert!(ok(at.act(ComputerRequest::Look).await).picture.is_some());
    });
}

/// says what was done all the same, and that the picture is missing
#[test]
fn says_what_was_done_when_the_picture_is_missing() {
    run(async {
        let at = computer(Over::default()).await;
        at.screen(json!({ "windows": [with(editing(), json!({ "unreadable": true }))] }));
        let opened = at.opened().await;
        assert_eq!(opened.app, Some(app(EDIT)));
        assert!(opened.picture.is_none() && opened.hidden.is_none() && opened.unread);
        assert!(matches!(at.act(ComputerRequest::Look).await, ComputerOutcome::Failed { .. }));
    });
}

/// streams the last one, then one now and then while someone watches and the session acts
#[test]
fn streams_the_picture_while_someone_watches() {
    run(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        let taken = at.looks();
        sleep(ms(300)).await;
        assert_eq!(at.looks(), taken, "nobody watches");
        let mut page = Page::new(&at, None);
        page.read();
        assert!(page.sent.starts_with(b"--frame\r\nContent-Type: image/png\r\n\r\n"));
        assert_eq!(page.pictures(), 1);
        until(|| page.pictures() >= 3).await;
        // the agent's click still goes through: it names an element of its own look
        ok(at.act(click_element(0)).await);
        at.mac.turn_ended("a");
        sleep(ms(200)).await;
        let after = at.looks();
        sleep(ms(300)).await;
        assert_eq!(at.looks(), after, "no turn, no look");
    });
}

/// never looks at an app that was not agreed
#[test]
fn never_looks_at_an_app_that_was_not_agreed() {
    run(async {
        let at = computer(looks(100)).await;
        at.opened().await;
        let _page = Page::new(&at, None);
        at.mac.forget_app(EDIT.0).unwrap();
        sleep(ms(400)).await;
        let taken = at.looks();
        sleep(ms(300)).await;
        assert_eq!(at.looks(), taken);
    });
}

// --- rest, forget and the end

/// forgets the agreements and the pictures when the session rests
#[test]
fn forgets_the_agreements_when_the_session_rests() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let mut page = Page::new(&at, None);
        at.mac.rest("a");
        assert_eq!((at.state().on, at.state().app, at.state().holder), (false, None, None));
        page.read();
        assert!(page.ended);
        at.mac.turn_on("a").await;
        assert_eq!(Page::new(&at, None).pictures(), 0);
        let _opening = at.start("a", open("TextEdit"));
        assert_eq!(at.card().await.app, app(EDIT));
    });
}

/// forgets a session
#[test]
fn forgets_a_session() {
    run(async {
        let at = computer(Over::default()).await;
        at.mac.forget("a");
        assert_eq!(at.mac.state("a"), None);
        assert_eq!(at.server.states.borrow().get("a"), Some(&None));
        assert!(at.mac.states().is_empty());
    });
}

/// kills the driver long after the last action
#[test]
fn kills_the_driver_long_after_the_last_action() {
    run(async {
        let mut over = Over::default();
        over.limits.driver_idle = ms(1500);
        let at = computer(over).await;
        at.opened().await;
        let pid = at.driver_pid();
        until(|| !alive(pid)).await;
        ok(at.act(ComputerRequest::Look).await);
    });
}

/// kills the driver when the server stops
#[test]
fn kills_the_driver_when_the_server_stops() {
    run(async {
        let at = computer(Over::default()).await;
        at.opened().await;
        let pid = at.driver_pid();
        at.mac.shutdown().await;
        until(|| !alive(pid)).await;
    });
}

// --- what is missing

/// says the permissions macOS has not given, and checks them again
#[test]
fn says_the_permissions_that_are_missing() {
    run(async {
        let at = computer(Over::default()).await;
        at.screen(json!({ "permissions": { "screen": false, "accessibility": false } }));
        at.mac.check().await;
        let missing = vec![ComputerMissing::Screen, ComputerMissing::Accessibility];
        assert_eq!((at.state().missing, at.state().phase), (missing.clone(), ComputerPhase::Missing));
        assert_eq!(at.act(ComputerRequest::Look).await, ComputerOutcome::Missing { missing });
        at.mac.ask(Permission::Screen).await;
        at.mac.open_pane(Permission::Accessibility).await;
        assert_eq!(at.tools(), ["permissions", "open"]);
        at.screen(json!({}));
        at.mac.check().await;
        let state = at.state();
        assert_eq!((state.missing, state.phase, state.host.as_str()), (Vec::new(), ComputerPhase::Ready, "Snowkite"));
    });
}

/// A driver that only says whether it is installed, installs, and gives its permissions.
struct Fake {
    installed: Cell<bool>,
    failure: RefCell<Option<DriverError>>,
    /// run at the install
    installing: Hook<dyn Fn()>,
    /// the next check answers what it saw only once it is let
    slow: RefCell<Option<tokio::sync::oneshot::Receiver<()>>>,
}

impl Fake {
    fn new() -> Rc<Self> {
        Rc::new(Self { installed: Cell::new(false), failure: RefCell::default(), installing: RefCell::new(None), slow: RefCell::default() })
    }
}

struct Permitted;

impl Driver for Permitted {
    fn alive(&self) -> bool {
        true
    }
    fn permissions(&self) -> Said<'_, Permissions> {
        futures_util::future::ready(Ok(Permissions { screen: true, accessibility: true })).boxed_local()
    }
    fn look(&self, _: Target, _: Looker) -> Said<'_, Look> {
        unimplemented!()
    }
    fn elements(&self, _: Target) -> Said<'_, Option<Vec<DriverElement>>> {
        unimplemented!()
    }
    fn click(&self, _: Target, _: Click) -> Said<'_, Done> {
        unimplemented!()
    }
    fn set_value(&self, _: Target, _: String, _: String) -> Said<'_, Done> {
        unimplemented!()
    }
    fn type_text(&self, _: Target, _: String) -> Said<'_, Done> {
        unimplemented!()
    }
    fn press(&self, _: Target, _: String) -> Said<'_, Done> {
        unimplemented!()
    }
    fn scroll(&self, _: Target, _: Scroll) -> Said<'_, Done> {
        unimplemented!()
    }
    fn open<'a>(&'a self, _: &'a str) -> Said<'a, i64> {
        unimplemented!()
    }
    fn main_window(&self, _: i64) -> Said<'_, Option<Target>> {
        unimplemented!()
    }
    fn windows(&self, _: i64) -> Said<'_, Vec<AppWindow>> {
        unimplemented!()
    }
    fn set_frame(&self, _: Target, _: Bounds) -> Said<'_, ()> {
        unimplemented!()
    }
    fn show(&self, _: i64) -> Said<'_, ()> {
        unimplemented!()
    }
    fn agent_screen(&self) -> Said<'_, Option<Bounds>> {
        unimplemented!()
    }
    fn add_agent_screen(&self, _: Size) -> Said<'_, Bounds> {
        unimplemented!()
    }
    fn remove_agent_screen(&self) -> Said<'_, ()> {
        unimplemented!()
    }
    fn kill(&self) {}
}

impl ComputerDriver for Fake {
    fn installed(&self) -> LocalBoxFuture<'_, bool> {
        Box::pin(async {
            let was = self.installed.get();
            let slow = self.slow.borrow_mut().take();
            if let Some(slow) = slow {
                let _ = slow.await;
            }
            was
        })
    }
    fn install(&self) -> Said<'_, ()> {
        let hook = self.installing.borrow().clone();
        if let Some(hook) = hook {
            hook();
        }
        let failed = self.failure.borrow().clone();
        self.installed.set(self.installed.get() || failed.is_none());
        futures_util::future::ready(failed.map_or(Ok(()), Err)).boxed_local()
    }
    fn start(&self) -> Said<'_, Rc<dyn Driver>> {
        futures_util::future::ready(Ok(Rc::new(Permitted) as Rc<dyn Driver>)).boxed_local()
    }
    fn ask(&self, _: Permission) -> Said<'_, ()> {
        futures_util::future::ready(Ok(())).boxed_local()
    }
    fn open_pane(&self, _: Permission) -> Said<'_, ()> {
        futures_util::future::ready(Ok(())).boxed_local()
    }
}

/// installs the driver, and says why it could not
#[test]
fn installs_the_driver_and_says_why_it_could_not() {
    run(async {
        let driver = Fake::new();
        driver.failure.replace(Some(DriverError::new(DriverReason::Network, "No network.")));
        let at = computer(Over { driver: Some(driver.clone()), ..Over::default() }).await;
        let phases: Rc<RefCell<Vec<ComputerPhase>>> = Rc::default();
        let (mac, seen) = (Rc::downgrade(&at.mac), phases.clone());
        driver.installing.replace(Some(Rc::new(move || seen.borrow_mut().push(mac.upgrade().unwrap().state("a").unwrap().phase))));
        assert_eq!(at.state().missing, [ComputerMissing::Install]);
        at.mac.install().await;
        assert_eq!(*phases.borrow(), [ComputerPhase::Installing]);
        assert_eq!((at.state().missing, at.state().failure.as_deref()), (vec![ComputerMissing::Install], Some("No network.")));
        driver.failure.replace(None);
        at.mac.install().await;
        assert_eq!((at.state().missing, at.state().failure), (Vec::new(), None));
    });
}

/// does not keep what a check saw while the install was under way
#[test]
fn does_not_keep_what_a_check_saw_during_the_install() {
    run(async {
        let driver = Fake::new();
        let at = computer(Over { driver: Some(driver.clone()), ..Over::default() }).await;
        let (mac, fake) = (Rc::downgrade(&at.mac), Rc::downgrade(&driver));
        driver.installing.replace(Some(Rc::new(move || {
            let (answer, slow) = tokio::sync::oneshot::channel();
            fake.upgrade().unwrap().slow.replace(Some(slow));
            drop(mac.upgrade().unwrap().check());
            spawn_local(async move {
                sleep(ms(50)).await;
                let _ = answer.send(());
            });
        })));
        at.mac.install().await;
        assert!(at.state().missing.is_empty());
    });
}

/// starts nothing on a Mac too old
#[test]
fn starts_nothing_on_a_mac_too_old() {
    run(async {
        let at = computer(Over { support: ComputerSupport::OldMac, driver: Some(Fake::new()), ..Over::default() }).await;
        assert_eq!(at.state().missing, [ComputerMissing::System]);
    });
}

// --- the name of an app

fn folder(root: &std::path::Path, name: &str, apps: &[(&str, &str)]) -> PathBuf {
    let folder = root.join(name);
    for (app, bundle_id) in apps {
        fs::create_dir_all(folder.join(app)).unwrap();
        fs::write(folder.join(app).join("id"), bundle_id).unwrap();
    }
    folder
}

async fn found(name: &str) -> AppSearch {
    let root = tempfile::tempdir().unwrap();
    let places = [
        folder(root.path(), "system", &[("TextEdit.app", "com.apple.TextEdit"), ("Notes.app", "com.apple.Notes")]),
        folder(root.path(), "user", &[("Google Chrome.app", "com.google.Chrome"), ("Notes.app", "org.other.notes"), ("Broken.app", ""), ("TextEdit.app", "com.apple.TextEdit")]),
        root.path().join("absent"),
    ];
    find_app(name, &places, async |app: PathBuf| fs::read_to_string(app.join("id")).ok()).await
}

/// finds it, whatever the case, with or without .app
#[test]
fn finds_an_app_by_its_name() {
    run(async {
        assert_eq!(found(" textedit.app ").await, AppSearch::App(app(EDIT)));
        assert_eq!(found("Google Chrome").await, AppSearch::App(app(("com.google.Chrome", "Google Chrome"))));
    });
}

/// refuses a doubtful or unknown name, with the close ones
#[test]
fn refuses_a_doubtful_name() {
    run(async {
        let close = |names: &[&str]| AppSearch::Close(names.iter().map(|&name| name.to_owned()).collect());
        assert_eq!(found("chrome").await, close(&["Google Chrome"]));
        assert_eq!(found("notes").await, close(&["Notes"]));
        assert_eq!(found("Broken").await, close(&["Broken"]));
        assert_eq!(found("Photoshop").await, close(&[]));
        assert_eq!(found("").await, close(&[]));
    });
}
