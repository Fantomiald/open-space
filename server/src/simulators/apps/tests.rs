//! The engine with no Xcode: what it starts is held until the test ends it.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::ready;
use serde_json::{Value, json};
#[cfg(unix)]
use shared::types::MetroOwner;
use shared::types::{AppConfiguration, AppLog, AppLogLevel, AppPhase, BesideState, Num, PastLaunch, SimulatorApp, SimulatorAppAction as Action, SimulatorPhase};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::*;
use crate::simulators::Ran;
use crate::simulators::android::Adb;
use crate::simulators::phones::Kind;

/// A folder of its own with these files in it.
pub fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for (name, content) in files {
        let file = root.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }
    root
}

const TARGET: &str = "isa = PBXNativeTarget;\n name = Randos;\n productType = \"com.apple.product-type.application\";\n";
const UDID: &str = "AAAAAAAA-0000-0000-0000-000000000000";
const OTHER: &str = "CCCCCCCC-0000-0000-0000-000000000000";
const NEXT: &str = "BBBBBBBB-0000-0000-0000-000000000000";
const CODE_STARTS: &str = r#"{"eventMessage":"Running \"main\" with {}","subsystem":"com.facebook.react.log"}"#;

fn xcode_app() -> tempfile::TempDir {
    folder(&[("Randos.xcodeproj/project.pbxproj", TARGET)])
}

struct Fake {
    what: String,
    args: Vec<String>,
    stopped: Cell<bool>,
    on_line: RefCell<OnLine>,
    end: RefCell<Option<oneshot::Sender<i32>>>,
}

impl Fake {
    fn say(&self, line: &str) {
        (self.on_line.borrow_mut())(line);
    }

    fn end(&self, code: i32) {
        self.stopped.set(true);
        if let Some(end) = self.end.borrow_mut().take() {
            let _ = end.send(code);
        }
    }

    fn has(&self, arg: &str) -> bool {
        self.args.iter().any(|each| each == arg)
    }
}

/// What the test sets of the computer around the engine.
struct World {
    root: Option<PathBuf>,
    /// the code a build ends with
    code: i32,
    errors: Value,
    hold: bool,
    code_starts: bool,
    started: RefCell<Vec<Rc<Fake>>>,
    ran: RefCell<Vec<String>>,
    logs: RefCell<Vec<AppLog>>,
    mark: RefCell<String>,
    live: RefCell<Option<String>>,
    beside: RefCell<Vec<String>>,
    now: Cell<Option<i64>>,
    boot: Cell<i64>,
    install_takes: Cell<i64>,
    /// an install on this device fails
    refuses: RefCell<Option<&'static str>>,
    /// the kinds of device asked for
    wanted: RefCell<Vec<Option<Kind>>>,
    /// am start says it did not
    shut: Cell<bool>,
    /// the app's process is not there after its opening
    fallen: Cell<bool>,
    /// a Metro of ours serves once started
    serves: Cell<bool>,
    servers: RefCell<Vec<tokio::task::AbortHandle>>,
}

impl World {
    fn new(root: Option<&Path>) -> Self {
        Self {
            root: root.map(Path::to_owned),
            code: 0,
            errors: json!([]),
            hold: false,
            code_starts: true,
            started: RefCell::default(),
            ran: RefCell::default(),
            logs: RefCell::default(),
            mark: RefCell::new("a".to_owned()),
            live: RefCell::new(Some(UDID.to_owned())),
            beside: RefCell::default(),
            now: Cell::new(None),
            boot: Cell::new(0),
            install_takes: Cell::new(0),
            refuses: RefCell::default(),
            wanted: RefCell::default(),
            shut: Cell::default(),
            fallen: Cell::default(),
            serves: Cell::new(false),
            servers: RefCell::default(),
        }
    }

    fn started(&self, what: &str) -> Vec<Rc<Fake>> {
        self.started.borrow().iter().filter(|each| each.what == what).cloned().collect()
    }

    fn running(&self, what: &str) -> Vec<Rc<Fake>> {
        self.started(what).into_iter().filter(|each| !each.stopped.get()).collect()
    }

    /// What runs on a device.
    fn on(&self, udid: &str) -> Vec<Rc<Fake>> {
        self.started.borrow().iter().filter(|each| each.has(udid) && !each.stopped.get()).cloned().collect()
    }

    fn time(&self) -> i64 {
        self.now.get().unwrap_or_else(crate::base::now_ms)
    }

    fn pass(&self, ms: i64) {
        if let Some(now) = self.now.get() {
            self.now.set(Some(now + ms));
        }
    }

    fn told(&self, args: &[String]) -> Value {
        let has = |arg: &str| args.iter().any(|each| each == arg);
        if has("-list") {
            return json!({ "project": { "schemes": ["Randos"] } });
        }
        if has("-showBuildSettings") {
            let settings = json!({ "PRODUCT_TYPE": "com.apple.product-type.application", "TARGET_BUILD_DIR": "/b", "FULL_PRODUCT_NAME": "Randos.app", "PRODUCT_BUNDLE_IDENTIFIER": "com.exemple.randos", "EXECUTABLE_NAME": "Randos" });
            return json!([{ "target": "Randos", "buildSettings": settings }]);
        }
        if has("build-results") { json!({ "errors": self.errors }) } else { json!({}) }
    }

    /// An engine on this world. `file`: where the choices are kept, `times`: where the durations are.
    fn engine(self: &Rc<Self>, file: Option<PathBuf>, times: Option<PathBuf>, metro_port: u16) -> Rc<SimulatorApps> {
        let (run, start, folder, device, live, beside, mark, log, now) =
            (self.clone(), self.clone(), self.clone(), self.clone(), self.clone(), self.clone(), self.clone(), self.clone(), self.clone());
        let (asked, followed) = (self.clone(), self.clone());
        SimulatorApps::new(Deps {
            file,
            times_file: times,
            metro_port,
            node_for: Box::new(|_| ready(None).boxed_local()),
            run: Rc::new(move |program: &str, args: &[String], _| {
                let name = Path::new(program).file_name().unwrap().to_string_lossy().into_owned();
                run.ran.borrow_mut().push(format!("{name} {}", args.join(" ")));
                let install = args.iter().any(|each| each == "install");
                if install {
                    run.pass(run.install_takes.get());
                }
                let refused = install && run.refuses.borrow().is_some_and(|udid| args.iter().any(|each| each == udid));
                let ran = match refused {
                    true => Ran { code: 1, stdout: String::new(), stderr: "requires a newer iOS".to_owned() },
                    false => Ran { code: 0, stdout: run.told(args).to_string(), stderr: String::new() },
                };
                ready(ran).boxed_local()
            }),
            start: Rc::new(move |program: Program| start.start(program)),
            folder_of: Box::new(move |_| folder.root.clone()),
            device: Box::new(move |_, kind| {
                device.pass(device.boot.get());
                device.wanted.borrow_mut().push(kind);
                let udid = if kind == Some(Kind::Android) { ANDROID } else { UDID };
                ready(Ok(udid.to_owned())).boxed_local()
            }),
            adb: Box::new(move |_| asked.clone().adb()),
            follow_adb: Box::new(move |udid, args, on_line| {
                let args: Vec<String> = [udid.to_owned()].into_iter().chain(args).collect();
                Ok(followed.follow(args, on_line))
            }),
            live_device: Box::new(move |_| live.live.borrow().clone()),
            beside: Box::new(move |_| beside.beside.borrow().clone()),
            mark: Box::new(move |_| ready(mark.mark.borrow().clone()).boxed_local()),
            on_state: Box::new(|_, _| {}),
            on_log: Box::new(move |_, entries, _| log.logs.borrow_mut().extend(entries)),
            log: Box::new(|_, _| {}),
            now: Box::new(move || now.time()),
        })
    }

    /// An emulator, as `adb` answers about it.
    fn adb(self: Rc<Self>) -> Adb {
        Rc::new(move |args: Vec<String>, _| {
            let asked = args.join(" ");
            self.ran.borrow_mut().push(format!("adb {asked}"));
            let said = if asked.starts_with("install") {
                "Success"
            } else if asked.contains("resolve-activity") {
                "com.exemple.carnet/.MainActivity"
            } else if asked.contains("pidof") {
                if self.fallen.get() { "" } else { "4242" }
            } else if asked.contains("logcat") {
                "E/AndroidRuntime: java.lang.IllegalStateException: carte"
            } else if asked.contains("am start") && self.shut.get() {
                "Error: Activity not started"
            } else {
                ""
            };
            ready(Ran { code: 0, stdout: said.to_owned(), stderr: String::new() }).boxed_local()
        })
    }

    /// What follows `adb`: the log of an app, or its process.
    fn follow(&self, args: Vec<String>, on_line: OnLine) -> Started {
        let what = if args.iter().any(|each| each == "logcat") { "logcat" } else { "process" };
        let (end, ended) = oneshot::channel();
        let fake = Rc::new(Fake { what: what.to_owned(), args, stopped: Cell::new(false), on_line: RefCell::new(on_line), end: RefCell::new(Some(end)) });
        self.started.borrow_mut().push(fake.clone());
        Started::new(move || fake.end(143), async move { ended.await.unwrap_or(-1) })
    }

    fn start(self: &Rc<Self>, program: Program) -> Started {
        let args = program.args.clone();
        let has = |arg: &str| args.iter().any(|each| each == arg);
        let what = if has("stream") {
            "log".to_owned()
        } else if has("launch") {
            "app".to_owned()
        } else if has("build") || has(":app:assembleDebug") {
            "build".to_owned()
        } else {
            Path::new(&program.program).file_name().unwrap().to_string_lossy().into_owned()
        };
        let (end, ended) = oneshot::channel();
        let fake = Rc::new(Fake { what: what.clone(), args: args.clone(), stopped: Cell::new(false), on_line: RefCell::new(program.on_line), end: RefCell::new(Some(end)) });
        self.started.borrow_mut().push(fake.clone());
        if what == "build" && !self.hold {
            fake.end(self.code);
        }
        if let Some(at) = args.iter().position(|each| each == "--port").filter(|_| self.serves.get()) {
            let (port, root) = (args[at + 1].parse().unwrap(), self.root.clone().unwrap());
            let listening = listen(port);
            self.servers.borrow_mut().push(spawn_local(async move { answer(listening.await, root).await }).abort_handle());
        }
        if what == "app" || what == "log" {
            let (world, own) = (self.clone(), fake.clone());
            spawn_local(async move {
                if own.what == "log" {
                    return own.say("Filtering the log data using \"process\"");
                }
                own.say("com.exemple.randos: 4242");
                if world.code_starts {
                    world.running("log").iter().for_each(|each| each.say(CODE_STARTS));
                }
            });
        }
        let stop = fake.clone();
        Started::new(move || stop.end(143), async move { ended.await.unwrap_or(-1) })
    }
}

/// The port the engine found free, taken at once when it is. Another of this program can hold it a moment (a probe, a
/// child starting that still has a socket): asked again for 2 s.
fn listen(port: u16) -> impl Future<Output = TcpListener> {
    let bind = move || std::net::TcpListener::bind(("127.0.0.1", port));
    let mut bound = bind();
    async move {
        let until = tokio::time::Instant::now() + Duration::from_secs(2);
        while bound.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::AddrInUse) && tokio::time::Instant::now() < until {
            sleep(Duration::from_millis(10)).await;
            bound = bind();
        }
        let listener = bound.unwrap_or_else(|error| panic!("the fake Metro cannot listen on port {port}: {error}"));
        listener.set_nonblocking(true).unwrap();
        TcpListener::from_std(listener).unwrap()
    }
}

/// A Metro that says it serves `root`: its status, and the socket that asks the apps to reload.
async fn answer(listener: TcpListener, root: PathBuf) {
    while let Ok((mut stream, _)) = listener.accept().await {
        let root = root.to_string_lossy().replace(' ', "%20");
        spawn_local(async move {
            let mut asked = [0; 1024];
            let read = stream.read(&mut asked).await.unwrap_or(0);
            if String::from_utf8_lossy(&asked[..read]).starts_with("GET /status") {
                let answer = format!("HTTP/1.1 200 OK\r\nX-React-Native-Project-Root: {root}\r\nContent-Length: 23\r\nConnection: close\r\n\r\npackager-status:running");
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
    }
}

#[cfg(unix)]
fn serve(listener: TcpListener, root: PathBuf) -> tokio::task::AbortHandle {
    spawn_local(answer(listener, root)).abort_handle()
}

/// A port range of its own for each test that starts or finds a Metro.
async fn ports() -> (u16, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    (listener.local_addr().unwrap().port(), listener)
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..500 {
        if what() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("it never came");
}

fn launch(apps: &Rc<SimulatorApps>, id: &'static str) -> tokio::task::JoinHandle<Result<(), String>> {
    let apps = apps.clone();
    spawn_local(async move { apps.launch(id).await })
}

fn state(apps: &SimulatorApps) -> SimulatorApp {
    apps.state("s1").expect("the session's app")
}

fn choose(app: Option<String>, configuration: Option<AppConfiguration>, relaunch: Option<bool>) -> Action {
    Action::Choose { app, configuration, relaunch }
}

/// The engine tries a port then lets it go, and another of this program can hold it a moment before the Metro takes it.
#[tokio::test(flavor = "local")]
async fn a_metro_of_ours_waits_for_a_port_held_a_moment() {
    let root = xcode_app();
    let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let world = Rc::new(World::new(Some(root.path())));
    world.serves.set(true);
    let args = vec!["start".to_owned(), "--port".to_owned(), port.to_string()];
    let _metro = world.start(Program { program: "expo".to_owned(), args, cwd: None, node: None, on_line: Box::new(|_| {}) });
    sleep(Duration::from_millis(100)).await;
    drop(holder);
    sleep(Duration::from_millis(100)).await;
    let served = metro::metro_at(port).await.expect("the fake Metro serves");
    assert_eq!(Path::new(&served), root.path());
}

#[tokio::test(flavor = "local")]
async fn an_app_stays_the_one_chosen_after_a_restart() {
    let root = folder(&[("a/Randos.xcodeproj/project.pbxproj", TARGET), ("b/Randos.xcodeproj/project.pbxproj", TARGET)]);
    let kept = tempfile::tempdir().unwrap();
    let file = kept.path().join("choices.json");
    let world = Rc::new(World::new(Some(root.path())));
    let before = world.engine(Some(file.clone()), None, 1);
    before.look("s1");
    before.act("s1", choose(Some("b:Randos".to_owned()), Some(AppConfiguration::Release), Some(true))).await.unwrap();
    let after = world.engine(Some(file.clone()), None, 1);
    after.look("s1");
    let chosen = state(&after);
    assert_eq!((chosen.chosen.as_deref(), chosen.configuration, chosen.relaunch), (Some("b:Randos"), AppConfiguration::Release, true));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
}

#[tokio::test(flavor = "local")]
async fn an_app_is_built_installed_and_opened_on_the_sessions_device() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).phase, AppPhase::Running);
    assert!(world.started("build")[0].has(&format!("id={UDID}")));
    assert!(world.ran.borrow().contains(&format!("xcrun simctl install {UDID} {}", Path::new("/b").join("Randos.app").display())));
    let state = state(&apps);
    assert_eq!((state.relaunch, state.configuration, state.metro, state.bundle_id.as_deref()), (false, AppConfiguration::Debug, None, Some("com.exemple.randos")));
}

#[tokio::test(flavor = "local")]
async fn the_code_of_a_folder_that_is_not_trusted_never_runs() {
    let world = Rc::new(World::new(None));
    let apps = world.engine(None, None, 1);
    apps.look("s1");
    assert!(apps.state("s1").is_none());
    assert!(apps.launch("s1").await.unwrap_err().contains("may not run"));
    assert!(apps.reload("s1").await.unwrap_err().contains("may not run"));
    assert!(world.started.borrow().is_empty() && world.ran.borrow().is_empty());
}

#[tokio::test(flavor = "local")]
async fn a_launch_fails_with_the_errors_of_the_compiler_and_opens_nothing() {
    let root = xcode_app();
    let world = Rc::new(World { code: 65, errors: json!([{ "message": "Cannot find x" }]), ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    let state = state(&apps);
    assert_eq!((state.phase, state.failure.as_deref(), state.errors[0].message.as_str()), (AppPhase::Failed, Some("build"), "Cannot find x"));
    assert!(world.started("app").is_empty());
}

#[tokio::test(flavor = "local")]
async fn a_launch_is_given_up_for_the_next_one_and_when_it_is_stopped() {
    let root = xcode_app();
    let world = Rc::new(World { hold: true, ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    let first = launch(&apps, "s1");
    until(|| world.running("build").len() == 1).await;
    let second = launch(&apps, "s1");
    until(|| world.started("build").len() == 2).await;
    assert!(world.started("build")[0].stopped.get());
    apps.stop("s1");
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(state(&apps).phase, AppPhase::Stopped);
    assert!(world.started.borrow().iter().all(|each| each.stopped.get()));
}

#[tokio::test(flavor = "local")]
async fn an_app_that_crashed_is_told_from_one_the_user_stopped() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    world.running("app")[0].say("Randos/App.swift:15: Fatal error: rando introuvable");
    world.running("app")[0].end(1);
    until(|| state(&apps).phase == AppPhase::Crashed).await;
    assert!(state(&apps).output.contains("rando introuvable"));
    apps.launch("s1").await.unwrap();
    apps.stop("s1");
    until(|| world.running("app").is_empty()).await;
    assert_eq!(state(&apps).phase, AppPhase::Stopped);
}

#[tokio::test(flavor = "local")]
async fn nothing_is_left_running_once_the_simulator_goes_or_the_server_stops() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    apps.leave("s1", true);
    assert!(world.running("app").is_empty() && world.running("log").is_empty());
    assert!(apps.state("s1").is_none());
    apps.launch("s2").await.unwrap();
    apps.shutdown();
    assert!(world.running("app").is_empty() && world.running("log").is_empty() && apps.states().is_empty());
}

#[tokio::test(flavor = "local")]
async fn an_app_is_launched_again_after_changes_only_when_asked_and_only_when_the_files_changed() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    let builds = || world.started("build").len();
    let edit = || world.mark.borrow_mut().push('b');
    apps.launch("s1").await.unwrap();
    edit();
    apps.turn_ended("s1").await;
    assert_eq!(builds(), 1, "off by default");
    apps.act("s1", choose(None, None, Some(true))).await.unwrap();
    apps.turn_ended("s1").await;
    assert_eq!(builds(), 2);
    apps.turn_ended("s1").await;
    assert_eq!(builds(), 2, "nothing changed since");
    apps.stop("s1");
    edit();
    apps.turn_ended("s1").await;
    assert_eq!(builds(), 2, "the user stopped it");
}

fn beside(apps: &SimulatorApps) -> Option<BesideState> {
    state(apps).beside.get(OTHER).cloned()
}

#[tokio::test(flavor = "local")]
async fn the_app_is_opened_on_the_devices_beside_one_that_comes_later_too_and_closed_with_it() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    world.beside.borrow_mut().push(OTHER.to_owned());
    apps.launch("s1").await.unwrap();
    until(|| beside(&apps) == Some(BesideState::Running)).await;
    assert_eq!(world.on(OTHER).len(), 1);
    world.beside.borrow_mut().clear();
    apps.beside_changed("s1", None);
    assert!(state(&apps).beside.is_empty() && world.on(OTHER).is_empty());
    world.beside.borrow_mut().push(OTHER.to_owned());
    apps.beside_changed("s1", Some((OTHER, SimulatorPhase::Live)));
    until(|| beside(&apps) == Some(BesideState::Running)).await;
    apps.stop("s1");
    assert!(state(&apps).beside.is_empty() && world.on(OTHER).is_empty());
}

#[tokio::test(flavor = "local")]
async fn what_ends_beside_is_told_and_closed_even_once_the_sessions_own_has_crashed() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    world.beside.borrow_mut().push(OTHER.to_owned());
    apps.launch("s1").await.unwrap();
    until(|| beside(&apps) == Some(BesideState::Running)).await;
    world.running("app").iter().find(|each| !each.has(OTHER)).unwrap().end(1);
    until(|| state(&apps).phase == AppPhase::Crashed).await;
    assert_eq!(beside(&apps), Some(BesideState::Running), "it goes on there");
    apps.stop("s1");
    assert!(world.on(OTHER).is_empty());
    apps.launch("s1").await.unwrap();
    until(|| beside(&apps) == Some(BesideState::Running)).await;
    world.running("app").iter().find(|each| each.has(OTHER)).unwrap().end(1);
    until(|| beside(&apps) == Some(BesideState::Crashed)).await;
    assert_eq!(state(&apps).phase, AppPhase::Running);
}

#[tokio::test(flavor = "local")]
async fn a_device_beside_that_does_not_take_the_app_is_told_without_a_word_on_the_sessions_own() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    *world.refuses.borrow_mut() = Some(OTHER);
    let apps = world.engine(None, None, 1);
    world.beside.borrow_mut().push(OTHER.to_owned());
    apps.launch("s1").await.unwrap();
    until(|| beside(&apps) == Some(BesideState::Failed)).await;
    assert_eq!(state(&apps).phase, AppPhase::Running);
}

#[tokio::test(flavor = "local")]
async fn the_end_of_a_launch_is_told_however_it_ends_and_at_once_when_there_is_none() {
    let root = xcode_app();
    let world = Rc::new(World { hold: true, ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    apps.ended("s1").await;
    let ended = |apps: &Rc<SimulatorApps>| {
        let apps = apps.clone();
        spawn_local(async move { apps.ended("s1").await })
    };
    let first = launch(&apps, "s1");
    until(|| world.running("build").len() == 1).await;
    let over = ended(&apps);
    sleep(Duration::from_millis(20)).await;
    assert!(!over.is_finished());
    world.running("build")[0].end(0);
    first.await.unwrap().unwrap();
    over.await.unwrap();
    assert_eq!(state(&apps).phase, AppPhase::Running);
    let again = launch(&apps, "s1");
    until(|| world.running("build").len() == 1).await;
    let stopped = ended(&apps);
    sleep(Duration::from_millis(20)).await;
    apps.stop("s1");
    again.await.unwrap().unwrap();
    stopped.await.unwrap();
    assert_eq!(state(&apps).phase, AppPhase::Stopped);
}

#[tokio::test(flavor = "local")]
async fn a_launch_is_expected_to_take_as_long_as_the_last_one_like_it() {
    let root = xcode_app();
    let world = Rc::new(World { hold: true, ..World::new(Some(root.path())) });
    world.now.set(Some(1_000_000));
    let apps = world.engine(None, None, 1);
    let one = async |files: usize, ms: i64| {
        let done = launch(&apps, "s1");
        until(|| world.running("build").len() == 1).await;
        for at in 0..files {
            world.pass(1000);
            world.running("build")[0].say(&format!("CompileC /b/o.o /src/f{at}.m normal arm64 objective-c com.apple"));
        }
        let expected = state(&apps).usual.flatten();
        world.now.set(Some(state(&apps).since.0 as i64 + ms));
        world.running("build")[0].end(0);
        done.await.unwrap().unwrap();
        expected
    };
    assert_eq!(one(3, 200_000).await, None, "nothing is known of the first one");
    assert_eq!(state(&apps).built, Some(Num(3.0)));
    assert_eq!(one(1, 20_000).await, None, "the first one built the whole app");
    assert_eq!(one(1, 25_000).await, Some(PastLaunch { ms: Num(20_000.0), built: Num(1.0), whole: false }));
}

#[tokio::test(flavor = "local")]
async fn no_time_is_kept_of_a_launch_that_failed() {
    let kept = tempfile::tempdir().unwrap();
    let file = kept.path().join("times.json");
    for (code, phase, written) in [(65, AppPhase::Failed, false), (0, AppPhase::Running, true)] {
        let root = xcode_app();
        let world = Rc::new(World { code, ..World::new(Some(root.path())) });
        let apps = world.engine(None, Some(file.clone()), 1);
        apps.launch("s1").await.unwrap();
        assert_eq!((state(&apps).phase, file.exists()), (phase, written));
    }
}

#[tokio::test(flavor = "local")]
async fn the_start_of_the_device_is_left_out_of_the_time_kept_and_added_to_the_one_expected() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    world.now.set(Some(1_000_000));
    world.boot.set(60_000);
    world.install_takes.set(20_000);
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    world.boot.set(5000);
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).usual.flatten().unwrap().ms, Num(25_000.0));
}

#[tokio::test(flavor = "local")]
async fn nothing_is_expected_of_a_version_from_another_one() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    apps.launch("s1").await.unwrap();
    assert!(state(&apps).usual.flatten().is_some());
    apps.act("s1", choose(None, Some(AppConfiguration::Release), None)).await.unwrap();
    apps.launch("s1").await.unwrap();
    assert!(state(&apps).usual.flatten().is_none());
}

#[tokio::test(flavor = "local")]
async fn another_app_or_version_chosen_is_launched_again_rather_than_reloaded() {
    let root = folder(&[("Randos.xcodeproj/project.pbxproj", &format!("{TARGET}{}", TARGET.replace("Randos", "Admin")))]);
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    assert!(!state(&apps).outdated);
    let ids: Vec<String> = state(&apps).apps.into_iter().map(|app| app.id).collect();
    apps.act("s1", choose(Some(ids[1].clone()), None, None)).await.unwrap();
    assert!(state(&apps).outdated);
    apps.act("s1", choose(Some(ids[0].clone()), None, None)).await.unwrap();
    assert!(!state(&apps).outdated);
    apps.act("s1", choose(None, Some(AppConfiguration::Release), None)).await.unwrap();
    apps.reload("s1").await.unwrap();
    assert!(world.started("build")[1].has("Release"));
    assert!(!state(&apps).outdated);
}

#[tokio::test(flavor = "local")]
async fn a_launch_ends_with_the_device_it_was_for_and_is_not_said_stopped_on_another() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    apps.device_changed("s1", Some((UDID, SimulatorPhase::Live)));
    assert_eq!(state(&apps).phase, AppPhase::Running);
    apps.device_changed("s1", Some((NEXT, SimulatorPhase::Starting)));
    assert_eq!((state(&apps).phase, world.running("app").len()), (AppPhase::Idle, 0));
    apps.launch("s1").await.unwrap();
    apps.stop("s1");
    assert_eq!(state(&apps).phase, AppPhase::Stopped);
    apps.device_changed("s1", Some((NEXT, SimulatorPhase::Live)));
    assert_eq!(state(&apps).phase, AppPhase::Idle);
}

#[tokio::test(flavor = "local")]
async fn what_a_turn_changed_while_it_was_building_is_taken() {
    let root = xcode_app();
    let world = Rc::new(World { hold: true, ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    apps.look("s1");
    apps.act("s1", choose(None, None, Some(true))).await.unwrap();
    let first = launch(&apps, "s1");
    until(|| world.started("build").len() == 1).await;
    world.mark.borrow_mut().push('b');
    apps.turn_ended("s1").await;
    world.started("build")[0].end(0);
    first.await.unwrap().unwrap();
    until(|| world.started("build").len() == 2).await;
    apps.stop("s1");
}

#[tokio::test(flavor = "local")]
async fn the_same_project_is_never_built_twice_at_once() {
    let root = xcode_app();
    let world = Rc::new(World { hold: true, ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    let both = [launch(&apps, "s1"), launch(&apps, "s2")];
    until(|| world.started("build").len() == 1).await;
    sleep(Duration::from_millis(100)).await;
    assert_eq!(world.started("build").len(), 1);
    world.started("build")[0].end(0);
    until(|| world.started("build").len() == 2).await;
    world.started("build")[1].end(0);
    for each in both {
        each.await.unwrap().unwrap();
    }
}

#[tokio::test(flavor = "local")]
async fn no_file_out_of_the_folder_is_read_for_an_error_that_names_one() {
    let other = folder(&[("secret.txt", "top secret")]);
    let root = xcode_app();
    let source = format!("file://{}#StartingLineNumber=0", other.path().join("secret.txt").display());
    let world = Rc::new(World { code: 65, errors: json!([{ "message": "x", "sourceURL": source }]), ..World::new(Some(root.path())) });
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).errors[0].code, "");
}

#[tokio::test(flavor = "local")]
async fn the_log_counts_what_is_wrong_and_starts_over_when_cleared() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    world.running("log")[0].say(r#"{"eventMessage":"rando absente","messageType":"Error"}"#);
    world.running("app")[0].say("prête");
    until(|| world.logs.borrow().len() == 2).await;
    let lines: Vec<_> = apps.logs("s1").into_iter().map(|entry| (entry.level, entry.text)).collect();
    assert_eq!(lines, [(AppLogLevel::Error, "rando absente".to_owned()), (AppLogLevel::Info, "prête".to_owned())]);
    assert_eq!(state(&apps).failed, Num(1.0));
    apps.act("s1", Action::ClearLog).await.unwrap();
    assert!(apps.logs("s1").is_empty());
    assert_eq!(state(&apps).failed, Num(0.0));
}

#[tokio::test(flavor = "local")]
async fn an_app_built_elsewhere_is_installed_and_opened_and_what_is_not_one_is_refused() {
    let root = xcode_app();
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    assert!(apps.install("s1", Path::new("/a/randos.apk")).await.unwrap_err().contains("no iOS app"));
    // the fake plutil says nothing of an identifier
    assert!(apps.install("s1", Path::new("/a/Randos.app")).await.unwrap_err().contains("no iOS app"));
    assert!(!world.ran.borrow().iter().any(|each| each.contains("simctl install")));
    *world.live.borrow_mut() = None;
    assert!(apps.installed("s1").await.unwrap_err().contains("no simulator"));
}

#[cfg(unix)]
const EXPO: [(&str, &str); 4] = [
    ("package.json", r#"{"dependencies":{"expo":"57"}}"#),
    ("app.json", r#"{"expo":{"name":"Carnet"}}"#),
    ("node_modules/.bin/expo", ""),
    ("ios/Randos.xcodeproj/project.pbxproj", TARGET),
];

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn a_metro_of_the_user_is_used_as_it_is_and_never_stopped() {
    let root = folder(&EXPO);
    let (port, listener) = ports().await;
    serve(listener, root.path().to_owned());
    assert_eq!(metro::running_metro(root.path(), port).await, Some(port));
    assert_eq!(metro::running_metro(xcode_app().path(), port).await, None, "another folder's is not taken");
    assert_ne!(metro::free_port(&Default::default(), port).await.unwrap(), port, "taken on this computer only");
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, port);
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).metro, Some(MetroOwner::Theirs));
    assert!(world.started("expo").is_empty());
    assert!(world.ran.borrow().iter().any(|each| each.ends_with(&format!("RCT_jsLocation localhost:{port}"))));
    apps.leave("s1", true);
    assert!(metro::metro_at(port).await.is_some());
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn a_metro_of_ours_serves_both_sessions_of_a_folder_and_ends_with_the_last() {
    let root = folder(&EXPO);
    let (port, listener) = ports().await;
    drop(listener);
    let world = Rc::new(World::new(Some(root.path())));
    world.serves.set(true);
    let apps = world.engine(None, None, port);
    let both = [launch(&apps, "s1"), launch(&apps, "s2")];
    for each in both {
        each.await.unwrap().unwrap();
    }
    let metros = world.started("expo");
    assert_eq!((metros.len(), state(&apps).metro), (1, Some(MetroOwner::Ours)));
    assert!(metros[0].has("localhost"), "to this computer only");
    apps.leave("s1", true);
    assert!(!metros[0].stopped.get());
    apps.leave("s2", true);
    assert!(metros[0].stopped.get());
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn a_launch_is_told_once_the_app_runs_its_code_or_is_stopped_or_the_code_does_not_read() {
    let root = folder(&EXPO);
    let (port, listener) = ports().await;
    drop(listener);
    let world = Rc::new(World { code_starts: false, ..World::new(Some(root.path())) });
    world.serves.set(true);
    let apps = world.engine(None, None, port);
    for end in ["runs", "stopped", "broken"] {
        let launched = launch(&apps, "s1");
        until(|| apps.state("s1").is_some_and(|state| state.phase == AppPhase::Running)).await;
        sleep(Duration::from_millis(30)).await;
        assert!(!launched.is_finished(), "{end}: its screen is still empty");
        match end {
            "runs" => world.running("log")[0].say(CODE_STARTS),
            "stopped" => apps.stop("s1"),
            _ => world.running("expo")[0].say("iOS Bundling failed 120ms index.js"),
        }
        tokio::time::timeout(Duration::from_secs(2), launched).await.expect(end).unwrap().unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn code_that_never_starts_is_not_waited_for_more_than_15_s() {
    let gate = CodeGate::closed();
    let waiting = gate.wait();
    tokio::pin!(waiting);
    assert!(tokio::time::timeout(Duration::from_secs(14), &mut waiting).await.is_err());
    assert!(tokio::time::timeout(Duration::from_secs(2), &mut waiting).await.is_ok());
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn libraries_to_install_come_first_and_the_whole_app_is_then_built_with_them() {
    let root = folder(&EXPO);
    let native = root.path().join("ios");
    let (port, listener) = ports().await;
    serve(listener, root.path().to_owned());
    let kept = tempfile::tempdir().unwrap();
    let file = kept.path().join("pods.json");
    let (whole, short) = (json!({ "ms": 280_000, "built": 300, "whole": true }), json!({ "ms": 20_000, "built": 2, "whole": false }));
    let key = |target: &str| format!("{}\n{target}\nDebug", native.display());
    std::fs::write(&file, json!({ key("Randos"): [whole, short], key(".:expo"): [whole, short] }).to_string()).unwrap();
    let world = Rc::new(World::new(Some(root.path())));
    world.now.set(Some(0));
    let apps = world.engine(None, Some(file), port);
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).usual.flatten().unwrap().built, Num(2.0));
    std::fs::write(native.join("Podfile"), "").unwrap();
    let again = launch(&apps, "s1");
    until(|| world.running("pod").len() == 1).await;
    assert_eq!(state(&apps).usual.flatten().unwrap().built, Num(300.0));
    world.running("pod")[0].end(0);
    again.await.unwrap().unwrap();
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn the_code_is_asked_for_again_and_told_once_the_app_runs_it() {
    let root = folder(&EXPO);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Rc::new(RefCell::new(Vec::<String>::new()));
    let (heard, status) = (asked.clone(), root.path().to_string_lossy().into_owned());
    spawn_local(async move {
        use futures_util::StreamExt;
        while let Ok((mut stream, _)) = listener.accept().await {
            let (heard, status) = (heard.clone(), status.clone());
            spawn_local(async move {
                let mut start = [0; 11];
                stream.peek(&mut start).await.unwrap();
                if &start == b"GET /status" {
                    let mut request = [0; 1024];
                    let _ = stream.read(&mut request).await;
                    let answer = format!("HTTP/1.1 200 OK\r\nX-React-Native-Project-Root: {status}\r\nContent-Length: 23\r\nConnection: close\r\n\r\npackager-status:running");
                    let _ = stream.write_all(answer.as_bytes()).await;
                } else {
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(message)) = socket.next().await {
                        if let tokio_tungstenite::tungstenite::Message::Text(text) = message {
                            heard.borrow_mut().push(text.to_string());
                        }
                    }
                }
            });
        }
    });
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, port);
    apps.launch("s1").await.unwrap();
    let reload = {
        let apps = apps.clone();
        spawn_local(async move { apps.reload("s1").await })
    };
    until(|| asked.borrow().len() == 1).await;
    assert_eq!(serde_json::from_str::<Value>(&asked.borrow()[0]).unwrap(), json!({ "version": 2, "method": "reload" }));
    sleep(Duration::from_millis(30)).await;
    assert!(!reload.is_finished(), "the screen is still black");
    world.running("log")[0].say(CODE_STARTS);
    reload.await.unwrap().unwrap();
    assert_eq!(world.started("build").len(), 1);
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn a_warning_of_several_lines_gets_its_level_whichever_of_the_two_logs_tells_it_first() {
    let root = folder(&EXPO);
    let (port, listener) = ports().await;
    drop(listener);
    let world = Rc::new(World::new(Some(root.path())));
    world.serves.set(true);
    let apps = world.engine(None, None, port);
    apps.launch("s1").await.unwrap();
    let (metro, system) = (world.started("expo")[0].clone(), world.running("log")[0].clone());
    let cycle = |name: &str| {
        json!({ "eventMessage": format!("Require cycle: {name}\n\nRequire cycles are allowed."), "messageType": "Info", "subsystem": "com.facebook.react.log" }).to_string()
    };
    system.say(&cycle("a.ts"));
    for line in [" WARN  Require cycle: a.ts", "", "Require cycles are allowed.", " WARN  Require cycle: b.ts"] {
        metro.say(line);
    }
    system.say(&cycle("b.ts"));
    system.say(&cycle("c.ts"));
    let levels: Vec<_> = apps.logs("s1").into_iter().map(|entry| entry.level).collect();
    assert_eq!(levels, [AppLogLevel::Warn, AppLogLevel::Warn, AppLogLevel::Info]);
    assert_eq!(state(&apps).warned, Num(2.0));
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn release_asks_nothing_of_metro_and_packages_must_be_installed() {
    let root = folder(&EXPO);
    let world = Rc::new(World::new(Some(root.path())));
    let apps = world.engine(None, None, 1);
    apps.look("s1");
    apps.act("s1", choose(None, Some(AppConfiguration::Release), None)).await.unwrap();
    apps.launch("s1").await.unwrap();
    assert_eq!((state(&apps).phase, state(&apps).metro), (AppPhase::Running, None));
    assert!(world.started("expo").is_empty());
    std::fs::remove_dir_all(root.path().join("node_modules")).unwrap();
    apps.launch("s1").await.unwrap();
    assert_eq!(state(&apps).failure.as_deref(), Some("modules"));
}

#[tokio::test(flavor = "local")]
async fn a_server_that_starts_an_answer_and_never_ends_it_is_not_waited_for() {
    let (port, listener) = ports().await;
    spawn_local(async move {
        let mut kept = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut asked = [0; 1024];
            let _ = stream.read(&mut asked).await;
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npackager").await;
            kept.push(stream);
        }
    });
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), metro::metro_at(port)).await, Ok(None));
}

#[cfg(unix)]
#[tokio::test(flavor = "local")]
async fn a_program_is_run_with_the_environment_given_alone_and_stopped_with_all_it_started() {
    let start = starter([("PATH".to_owned(), "/usr/bin:/bin".to_owned()), ("MARK".to_owned(), "kept".to_owned())].into());
    let said = Rc::new(RefCell::new(Vec::new()));
    let heard = said.clone();
    let script = "echo \"$MARK $HOME $LANG\"; printf 'last'; exit 3";
    let program = Program {
        program: "/bin/sh".to_owned(),
        args: vec!["-c".to_owned(), script.to_owned()],
        cwd: None,
        node: None,
        on_line: Box::new(move |line| heard.borrow_mut().push(line.to_owned())),
    };
    assert_eq!(start(program).done().await, 3);
    assert_eq!(*said.borrow(), ["kept  en_US.UTF-8", "last"]);
    let sleeping =
        start(Program { program: "/bin/sh".to_owned(), args: vec!["-c".to_owned(), "sleep 30 & sleep 30".to_owned()], cwd: None, node: None, on_line: Box::new(|_| {}) });
    sleeping.stop();
    assert!(tokio::time::timeout(Duration::from_secs(5), sleeping.done()).await.is_ok(), "its children went too");
    let missing = start(Program { program: "/no/such/program".to_owned(), args: Vec::new(), cwd: None, node: None, on_line: Box::new(|_| {}) });
    assert_eq!(missing.done().await, -1);
}

#[tokio::test]
async fn the_mark_of_a_folder_changes_with_its_sources_and_not_with_what_a_build_writes() {
    let root = folder(&[("src/App.swift", "a")]);
    let mark = || super::mark::source_mark(root.path().to_owned());
    let before = mark().await;
    for written in ["node_modules/x.js", "ios/Pods/y", "build/z", ".hidden", "trace.log"] {
        let file = root.path().join(written);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "x").unwrap();
    }
    assert_eq!(mark().await, before);
    std::fs::write(root.path().join("src/App.swift"), "changed").unwrap();
    assert_ne!(mark().await, before);
}

const ANDROID: &str = "avd:Pixel_7";
const APK: &str = "app/build/outputs/apk/debug";

/// A Gradle project whose package is already built.
fn gradle_app() -> tempfile::TempDir {
    let metadata = format!("{APK}/output-metadata.json");
    let apk = format!("{APK}/a.apk");
    folder(&[
        ("gradlew", ""),
        ("gradlew.bat", ""),
        ("settings.gradle", ""),
        ("app/build.gradle", "plugins { id(\"com.android.application\") }"),
        (&metadata, r#"{"applicationId":"com.exemple.carnet","variantName":"debug","elements":[{"outputFile":"a.apk"}]}"#),
        (&apk, ""),
    ])
}

#[tokio::test(flavor = "local")]
async fn an_android_app_is_built_installed_opened_and_followed_on_an_emulator() {
    let root = gradle_app();
    let world = Rc::new(World::new(Some(root.path())));
    world.live.replace(Some(ANDROID.to_owned()));
    world.beside.replace(vec!["avd:Other".to_owned()]);
    let apps = world.engine(None, None, 1);
    apps.launch("s1").await.unwrap();
    assert_eq!(*world.wanted.borrow(), [Some(Kind::Android)]);
    let launched = state(&apps);
    assert_eq!((launched.phase, launched.bundle_id.as_deref(), launched.failure.as_deref()), (AppPhase::Running, Some("com.exemple.carnet"), None));
    let apk = root.path().join(APK).join("a.apk");
    let ran = world.ran.borrow().clone();
    assert!(ran.iter().any(|each| each.strip_prefix("adb install -r -t -d ").is_some_and(|sent| Path::new(sent) == apk)));
    assert!(ran.iter().any(|each| each.ends_with("am start -W -S -n 'com.exemple.carnet/.MainActivity'")));
    assert!(!ran.iter().any(|each| each.starts_with("xcrun")), "nothing of Apple's is asked");
    assert_eq!(world.running("logcat")[0].args, [ANDROID, "logcat", "-v", "tag", "--pid=4242"]);
    world.running("logcat")[0].say("W/Carnet : sentier fermé");
    assert_eq!(apps.logs("s1").last().unwrap().text, "Carnet: sentier fermé");
    until(|| state(&apps).beside.get("avd:Other") == Some(&BesideState::Running)).await;
    // the app ends on the device: it says so, and its log is no longer followed
    world.on(ANDROID).into_iter().find(|each| each.what == "process").unwrap().end(0);
    until(|| state(&apps).phase == AppPhase::Stopped).await;
    assert!(world.running("logcat").is_empty());
}

#[tokio::test(flavor = "local")]
async fn an_app_that_falls_at_its_opening_on_android_or_does_not_open_is_not_waited_for() {
    let root = gradle_app();
    for (opens, phase) in [(true, AppPhase::Crashed), (false, AppPhase::Failed)] {
        let world = Rc::new(World::new(Some(root.path())));
        world.fallen.set(true);
        world.shut.set(!opens);
        let apps = world.engine(None, None, 1);
        apps.launch("s1").await.unwrap();
        apps.ended("s1").await;
        let state = state(&apps);
        assert_eq!(state.phase, phase);
        let told = if opens { "java.lang.IllegalStateException: carte" } else { "Error: Activity not started" };
        assert!(state.output.contains(told), "{}", state.output);
    }
}

#[tokio::test(flavor = "local")]
async fn the_apps_of_an_emulator_are_asked_of_adb_and_one_system_refuses_the_others_packages() {
    let root = gradle_app();
    let world = Rc::new(World::new(Some(root.path())));
    world.live.replace(Some(ANDROID.to_owned()));
    let apps = world.engine(None, None, 1);
    apps.look("s1");
    assert!(apps.installed("s1").await.unwrap().is_empty());
    assert!(apps.install("s1", Path::new("/x/Randos.app")).await.unwrap_err().contains("no Android app"));
    apps.install("s1", Path::new("/x/a.apk")).await.unwrap();
    assert!(world.ran.borrow().contains(&"adb install -r -t -d /x/a.apk".to_owned()));
    apps.act("s1", Action::Close { bundle_id: "com.exemple.carnet".to_owned() }).await.unwrap();
    assert_eq!(world.ran.borrow().last().unwrap(), "adb shell am force-stop com.exemple.carnet");
}
