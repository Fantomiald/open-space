//! The app of a session's folder on its simulator or emulator: built by Xcode or Gradle, installed, opened, its log
//! followed, opened again when the session changed its code. The user and the agent launch the same one and read the same log.
//!
//! Building runs the code of the project (build scripts, packages), on the user's click or the agent's asking: never in a
//! session held without its folder's settings, and with an environment of its own. Everything started for a session (the
//! build, Metro, the log) is in process groups of its own, gone with its simulator.

pub mod build;
pub mod dropped;
pub mod find;
pub mod mark;
pub mod metro;
pub mod node;
pub mod projects;
pub mod times;

#[cfg(test)]
pub(crate) mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::{Rc, Weak};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use fancy_regex::Regex;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use shared::lists::simulator::is_bundle_id;
use shared::types::{
    AppConfiguration, AppKind, AppLog, AppLogLevel, AppPhase, AppStep, BesideState, InstalledApp, MetroOwner, Num, PastLaunch, SimulatorApp, SimulatorAppAction, SimulatorPhase,
};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{OwnedMutexGuard, oneshot, watch};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::{Instant, sleep, timeout, timeout_at};

use self::build::{BuiltApp, Said};
use self::find::{IosApp, find_apps, project_in, uses_swift_packages, xcode_arguments};
use self::times::LaunchTimes;
use super::android::apps::{
    app_modules, built_apk, close_android, dev_client_link, gradle_command, gradle_errors, gradle_task, install_android, installed_android, logcat_line, open_android, open_link,
    process_of, reach_metro, starts_code_on_android, uninstall_android,
};
use super::android::{Adb, is_android};
use super::phones::Kind;
use super::{Ask, Run, RunOptions, Tell};
use crate::base::environment::Environment;
use crate::base::json;
use crate::base::lines::Utf8Pieces;
use crate::base::process_tree::{self, Signal};
use crate::base::stored_file::write_whole;

const XCRUN: &str = "/usr/bin/xcrun";
const XCODEBUILD: &str = "/usr/bin/xcodebuild";
const PLUTIL: &str = "/usr/bin/plutil";
const BUILD: Duration = Duration::from_secs(60 * 60);
const PREPARE: Duration = Duration::from_secs(20 * 60);
const METRO_MS: i64 = 60_000;
const SETTINGS: Duration = Duration::from_secs(120);
const KILL: Duration = Duration::from_secs(3);
const LISTEN: Duration = Duration::from_secs(5);
/// log lines go to the pages at this pace, at most this many at a time: an app in a loop does not flood them
const LOG_EVERY: Duration = Duration::from_millis(200);
const LOG_EVERY_MS: i64 = 200;
const MAX_BATCH: usize = 200;
const MAX_OUTPUT: usize = 6000;
const MAX_SOURCE: u64 = 5 * 1024 * 1024;
/// how far apart Metro and the system's log may tell the same line, whichever comes first
const SAME_LINE_MS: i64 = 4000;
/// how long an app's code is waited for to start, before the app is told as it is
const CODE: Duration = Duration::from_secs(15);
/// an Android app gone this soon after an error fell by it
const FELL_MS: i64 = 5000;
const MAX_LOGS: usize = 1000;
const MAX_CHOICES: usize = 200;
const LANGUAGE: &str = "en_US.UTF-8";
const NOT_ALLOWED: &str = "this session may not run the code of its folder";
const NOT_LIVE: &str = "no simulator is live in this session";
const NOT_IOS: &str = "this is no iOS app";

/// What takes each line a program prints.
pub type OnLine = Box<dyn FnMut(&str)>;

/// What to run: in `cwd`, the folder of a Node ahead of the PATH, each line it prints given as it comes.
pub struct Program {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub node: Option<PathBuf>,
    pub on_line: OnLine,
}

/// A program running: how to stop it, and the code it ends with.
#[derive(Clone)]
pub struct Started {
    stop: Rc<dyn Fn()>,
    done: Shared<LocalBoxFuture<'static, i32>>,
}

impl Started {
    pub fn new(stop: impl Fn() + 'static, done: impl Future<Output = i32> + 'static) -> Self {
        Self { stop: Rc::new(stop), done: done.boxed_local().shared() }
    }

    pub fn stop(&self) {
        (self.stop)();
    }

    pub fn done(&self) -> Shared<LocalBoxFuture<'static, i32>> {
        self.done.clone()
    }

    fn is(&self, other: &Self) -> bool {
        std::ptr::addr_eq(Rc::as_ptr(&self.stop), Rc::as_ptr(&other.stop))
    }
}

pub type Start = Rc<dyn Fn(Program) -> Started>;

type Lines = Rc<RefCell<OnLine>>;

async fn read_lines(stream: Option<impl AsyncRead + Unpin>, on_line: Lines) {
    let Some(mut stream) = stream else { return };
    let (mut pieces, mut rest, mut chunk) = (Utf8Pieces::default(), String::new(), vec![0; 8192]);
    while let Ok(read @ 1..) = stream.read(&mut chunk).await {
        rest.push_str(&pieces.push(&chunk[..read]));
        while let Some(end) = rest.find('\n') {
            let line: String = rest.drain(..=end).collect();
            (on_line.borrow_mut())(&line[..end]);
        }
        if rest.len() > 100_000 {
            rest.clear();
        }
    }
    if !rest.is_empty() {
        (on_line.borrow_mut())(&rest);
    }
}

/// Runs a program in a process group of its own, with this environment and no other.
pub fn starter(environment: Environment) -> Start {
    Rc::new(move |program: Program| {
        let mut environment = environment.clone();
        if let Some(node) = &program.node {
            let node = node.to_string_lossy().into_owned();
            let ahead = match environment.get("PATH").filter(|path| !path.is_empty()) {
                Some(path) => format!("{node}{}{path}", if cfg!(windows) { ';' } else { ':' }),
                None => node,
            };
            environment.insert("PATH".to_owned(), ahead);
        }
        // CocoaPods refuses to run without a UTF-8 language, which an app opened from the Dock has not
        if !environment.get("LANG").is_some_and(|language| language.contains("UTF-8")) {
            environment.insert("LANG".to_owned(), LANGUAGE.to_owned());
        }
        let mut command = Command::new(&program.program);
        command.args(&program.args).env_clear().envs(&environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(cwd) = &program.cwd {
            command.current_dir(cwd);
        }
        let Ok((mut child, tree)) = process_tree::spawn(command) else { return Started::new(|| {}, futures_util::future::ready(-1)) };
        let (tree, ended) = (Rc::new(tree), Rc::new(Cell::new(false)));
        let on_line: Lines = Rc::new(RefCell::new(program.on_line));
        let (tell, over) = oneshot::channel();
        let done = ended.clone();
        spawn_local(async move {
            tokio::join!(read_lines(child.stdout.take(), on_line.clone()), read_lines(child.stderr.take(), on_line));
            let code = child.wait().await.ok().and_then(|status| status.code()).unwrap_or(-1);
            done.set(true);
            let _ = tell.send(code);
        });
        let stop = move || {
            if ended.get() {
                return;
            }
            tree.signal(Signal::Term);
            let (tree, ended) = (tree.clone(), ended.clone());
            spawn_local(async move {
                sleep(KILL).await;
                if !ended.get() {
                    tree.signal(Signal::Kill);
                }
            });
        };
        Started::new(stop, async move { over.await.unwrap_or(-1) })
    })
}

/// Whether an app's JavaScript runs: waited for by those who tell that a launch is over, for so long.
#[derive(Clone)]
struct CodeGate {
    started: watch::Sender<bool>,
    until: Instant,
}

impl CodeGate {
    fn closed() -> Self {
        Self { started: watch::Sender::new(false), until: Instant::now() + CODE }
    }

    fn open() -> Self {
        Self { started: watch::Sender::new(true), until: Instant::now() }
    }

    fn start(&self) {
        self.started.send_replace(true);
    }

    async fn wait(&self) {
        let mut heard = self.started.subscribe();
        // late or gone, the app is told as it is
        let _ = timeout_at(self.until, heard.wait_for(|started| *started)).await;
    }
}

/// A Metro of ours: one per folder, shared by the sessions that run it, gone with the last of them.
struct Metro {
    process: std::cell::OnceCell<Started>,
    port: u16,
    root: PathBuf,
    users: RefCell<BTreeSet<String>>,
    said: RefCell<String>,
    ended: Cell<bool>,
}

/// The app on a device beside: what it is, and its process once it is open.
struct Beside {
    number: u64,
    bundle_id: String,
    process: Option<Started>,
}

struct Open {
    number: u64,
    path: PathBuf,
    bundle_id: String,
    /// its code is served by Metro
    script: bool,
    expo: bool,
    id: String,
    configuration: AppConfiguration,
    process: Started,
    log: Started,
}

/// The launch under way, as its duration is kept: which app, whether it builds the whole of it, and how long its device
/// took to start, in ms, left out of what is kept.
#[derive(Default)]
struct Timed {
    app: String,
    whole: bool,
    device: i64,
}

struct Session {
    folder: PathBuf,
    found: Vec<IosApp>,
    state: SimulatorApp,
    /// which launch is under way: an older one gives up at its next step
    turn: u64,
    /// the build, or what prepares it
    work: Option<Started>,
    /// the end of the build stopped last: the next one waits for it, both write in the same folders
    ending: Option<Shared<LocalBoxFuture<'static, i32>>>,
    metro: Option<Rc<Metro>>,
    port: Option<u16>,
    /// the device the launch is for
    udid: Option<String>,
    node: Option<PathBuf>,
    open: Option<Open>,
    beside: HashMap<String, Beside>,
    logs: VecDeque<AppLog>,
    waiting: VecDeque<AppLog>,
    /// warnings Metro told before the system's log did, until when each is waited for
    warnings: Vec<(String, i64)>,
    sending: Option<AbortHandle>,
    /// the app's code asked for: until it starts its screen is empty
    code: CodeGate,
    /// told at each change once no launch is under way
    over: watch::Sender<()>,
    number: u64,
    timed: Timed,
    /// its files when the app was last launched, and whether a turn ended while it was
    mark: String,
    again: bool,
}

type Held = Rc<RefCell<Session>>;

#[derive(Clone)]
struct Choice {
    chosen: Option<String>,
    configuration: AppConfiguration,
    relaunch: bool,
}

/// The lines of a session's app, and whether they replace those shown.
pub type OnLog = Box<dyn Fn(&str, Vec<AppLog>, bool)>;

/// The device live in a session, started if it has none, of the kind the app needs; an error says why it cannot.
pub type Device = Box<dyn Fn(&str, Option<Kind>) -> LocalBoxFuture<'static, Result<String, String>>>;
/// Follows what `adb` prints about an emulator.
pub type FollowAdb = Box<dyn Fn(&str, Vec<String>, OnLine) -> Result<Started, String>>;

pub struct Deps {
    /// where the choices are kept
    pub file: Option<PathBuf>,
    /// where the durations of the launches are kept
    pub times_file: Option<PathBuf>,
    /// the first port a Metro is looked for and started on
    pub metro_port: u16,
    /// the Node that suits a project, None for the shell's
    pub node_for: Box<dyn Fn(PathBuf) -> LocalBoxFuture<'static, Option<PathBuf>>>,
    pub run: Run,
    pub start: Start,
    /// the session's folder, None for one that may not run its code (not trusted, over, unknown)
    pub folder_of: Ask<Option<PathBuf>>,
    pub device: Device,
    /// asks `adb` about an emulator live in a session
    pub adb: Ask<Adb>,
    pub follow_adb: FollowAdb,
    /// the device live in a session now
    pub live_device: Ask<Option<String>>,
    /// the devices live beside it
    pub beside: Ask<Vec<String>>,
    /// a folder's files as one text: another one means they changed
    pub mark: Box<dyn Fn(PathBuf) -> LocalBoxFuture<'static, String>>,
    pub on_state: Tell<Option<SimulatorApp>>,
    pub on_log: OnLog,
    pub log: Tell<String>,
    pub now: Box<dyn Fn() -> i64>,
}

/// Why a launch stops before its end.
enum Halt {
    /// it was stopped, or another one took its place: nothing to tell
    CalledOff,
    /// a step that did not go through, told in the app's state
    Failed(&'static str, String),
}

pub struct SimulatorApps {
    deps: Deps,
    /// for what it starts and comes back to
    own: Weak<SimulatorApps>,
    sessions: RefCell<HashMap<String, Held>>,
    metros: RefCell<HashMap<PathBuf, Rc<Metro>>>,
    /// one at a time in a native project
    // ponytail: never emptied, one entry per project ever built
    builds: RefCell<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    pods_tried: RefCell<HashMap<PathBuf, String>>,
    /// by session, the one kept last at the end
    choices: RefCell<Vec<(String, Choice)>>,
    times: RefCell<LaunchTimes>,
    /// tells apart the apps opened
    opened: Cell<u64>,
}

fn is_script(kind: &AppKind) -> bool {
    matches!(kind, AppKind::Expo | AppKind::ReactNative)
}

/// The system an app runs on, when it is one alone: Expo writes the project of either.
fn needed_by(app: &IosApp) -> Option<Kind> {
    match app.found.kind {
        AppKind::Xcode => Some(Kind::Ios),
        AppKind::Gradle => Some(Kind::Android),
        AppKind::ReactNative => match (app.root.join("ios").exists(), app.root.join("android").exists()) {
            (true, false) => Some(Kind::Ios),
            (false, true) => Some(Kind::Android),
            _ => None,
        },
        _ => None,
    }
}

fn android_folder(app: &IosApp) -> PathBuf {
    if is_script(&app.found.kind) { app.root.join("android") } else { app.native.clone() }
}

/// The end of a text that only grows.
fn tail(text: &mut String) {
    if let Some((at, _)) = text.char_indices().rev().nth(MAX_OUTPUT - 1) {
        text.drain(..at);
    }
}

fn add_line(text: &Rc<RefCell<String>>, line: &str) {
    let mut text = text.borrow_mut();
    text.push_str(line);
    text.push('\n');
    tail(&mut text);
}

/// What a text of the console has in common with what Metro prints of it: Metro's lines come one by one.
fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or_default().trim()
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn read_choices(file: &Path) -> Vec<(String, Choice)> {
    let listed = std::fs::read_to_string(file).ok().and_then(|text| json::parse(&text)).unwrap_or_default();
    json::as_json(&listed)
        .iter()
        .map(|(id, raw)| {
            let chosen = Some(json::as_string(&raw["chosen"], "")).filter(|chosen| !chosen.is_empty()).map(str::to_owned);
            let configuration = if raw["configuration"] == "Release" { AppConfiguration::Release } else { AppConfiguration::Debug };
            (id.clone(), Choice { chosen, configuration, relaunch: raw["relaunch"] == true })
        })
        .collect()
}

/// The folder whose changes launch the app again: its repository, within the session's folder or around it.
fn code_folder(session: &Session) -> PathBuf {
    let folder = &session.folder;
    let Some(app) = session.found.iter().find(|app| Some(&app.found.id) == session.state.chosen.as_ref()) else { return folder.clone() };
    if let Some(repository) = app.root.ancestors().take_while(|at| *at != folder && at.starts_with(folder)).find(|at| at.join(".git").exists()) {
        return repository.to_owned();
    }
    if folder.ancestors().any(|at| at.join(".git").exists()) { folder.clone() } else { app.root.clone() }
}

/// The libraries of an app that bring a pod its lock does not name yet.
fn missing_pods(root: &Path, locked: &str) -> Vec<String> {
    let manifest = std::fs::read_to_string(root.join("package.json")).ok().and_then(|text| json::parse(&text)).unwrap_or_default();
    let has_spec = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| entry.path().extension().is_some_and(|kind| kind == "podspec"));
    let mut missing: Vec<String> = json::as_json(&manifest["dependencies"])
        .keys()
        .filter(|name| {
            let listed = Regex::new(&format!(r#"(?m)node_modules/{}(?=[/"\s]|$)"#, fancy_regex::escape(name)));
            if listed.is_ok_and(|listed| listed.is_match(locked).unwrap_or(false)) {
                return false;
            }
            let library = root.join("node_modules").join(name);
            has_spec(library.join("ios")) || has_spec(library)
        })
        .cloned()
        .collect();
    missing.sort_unstable();
    missing
}

/// A folder as given and by its real path: Xcode names files by either.
fn folder_names(folder: &Path) -> Vec<PathBuf> {
    let real = metro::real(folder);
    // /private/tmp and /tmp are one folder, and Xcode says the short one
    let short = real.strip_prefix("/private").ok().map(|below| Path::new("/").join(below));
    [Some(folder.to_owned()), Some(real), short].into_iter().flatten().collect()
}

/// A source the compiler names, when it is a plain file of the session's folder: a project can make it name any other.
fn read_source(folder: &Path, named: &Path) -> Option<String> {
    let file = named.canonicalize().ok()?;
    let told = file.metadata().ok()?;
    let inside = file.starts_with(folder.canonicalize().ok()?) && told.is_file() && told.len() < MAX_SOURCE;
    inside.then(|| std::fs::read(file).ok()).flatten().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// `encodeURIComponent`.
fn encode(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

impl SimulatorApps {
    pub fn new(deps: Deps) -> Rc<Self> {
        let choices = deps.file.as_deref().map(read_choices).unwrap_or_default();
        let times = LaunchTimes::new(deps.times_file.clone());
        Rc::new_cyclic(|own| Self {
            deps,
            own: own.clone(),
            sessions: RefCell::default(),
            metros: RefCell::default(),
            builds: RefCell::default(),
            pods_tried: RefCell::default(),
            choices: RefCell::new(choices),
            times: RefCell::new(times),
            opened: Cell::default(),
        })
    }

    fn now(&self) -> i64 {
        (self.deps.now)()
    }

    fn held(&self, session_id: &str) -> Option<Held> {
        self.sessions.borrow().get(session_id).cloned()
    }

    fn is(&self, session_id: &str, held: &Held) -> bool {
        self.sessions.borrow().get(session_id).is_some_and(|each| Rc::ptr_eq(each, held))
    }

    fn number(&self) -> u64 {
        self.opened.replace(self.opened.get() + 1)
    }

    pub fn state(&self, session_id: &str) -> Option<SimulatorApp> {
        self.held(session_id).map(|held| held.borrow().state.clone())
    }

    pub fn states(&self) -> Vec<(String, SimulatorApp)> {
        self.sessions.borrow().iter().map(|(id, held)| (id.clone(), held.borrow().state.clone())).collect()
    }

    pub fn logs(&self, session_id: &str) -> Vec<AppLog> {
        self.held(session_id).map(|held| held.borrow().logs.iter().cloned().collect()).unwrap_or_default()
    }

    /// The user's buttons; the apps installed, dropped and picked are answered apart.
    pub async fn act(&self, session_id: &str, action: SimulatorAppAction) -> Result<(), String> {
        use SimulatorAppAction as A;
        match action {
            A::Look => drop(self.look(session_id)),
            A::Choose { app, configuration, relaunch } => self.choose(session_id, app.as_deref(), configuration, relaunch),
            A::Launch => self.launch(session_id).await?,
            A::Reload => self.reload(session_id).await?,
            A::Stop => self.stop(session_id),
            A::ReadLog => (self.deps.on_log)(session_id, self.logs(session_id), true),
            A::ClearLog => self.clear_log(session_id),
            A::Open { bundle_id } => self.manage(session_id, "launch", &bundle_id).await?,
            A::Close { bundle_id } => self.manage(session_id, "terminate", &bundle_id).await?,
            A::Uninstall { bundle_id } => self.manage(session_id, "uninstall", &bundle_id).await?,
            A::Install { .. } | A::Pick | A::Installed => {}
        }
        Ok(())
    }

    /// Looks for the apps of the session's folder; the one chosen stays while it is there. None for a session that may not
    /// run the code of its folder.
    fn look_for(&self, session_id: &str) -> Option<Held> {
        let folder = (self.deps.folder_of)(session_id)?;
        let found = find_apps(&folder);
        let apps: Vec<_> = found.iter().map(|app| app.found.clone()).collect();
        let first = apps.first().map(|app| app.id.clone());
        let known = |id: &Option<String>| apps.iter().any(|app| Some(&app.id) == id.as_ref());
        if let Some(held) = self.held(session_id) {
            let chosen = held.borrow().state.chosen.clone();
            let chosen = if known(&chosen) { chosen } else { first };
            held.borrow_mut().found = found;
            self.change(session_id, &held, |state| (state.apps, state.chosen) = (apps, chosen));
            return Some(held);
        }
        let kept = self.choices.borrow().iter().find(|(id, _)| id == session_id).map(|(_, choice)| choice.clone());
        let chosen = kept.as_ref().map(|choice| choice.chosen.clone()).filter(|chosen| known(chosen)).unwrap_or(first);
        let state = SimulatorApp {
            apps,
            chosen,
            configuration: kept.as_ref().map_or(AppConfiguration::Debug, |choice| choice.configuration.clone()),
            bundle_id: None,
            relaunch: kept.is_some_and(|choice| choice.relaunch),
            outdated: false,
            phase: AppPhase::Idle,
            step: None,
            file: String::new(),
            since: Num(self.now() as f64),
            built: None,
            usual: None,
            took: Num(0.0),
            failure: None,
            errors: Vec::new(),
            output: String::new(),
            metro: None,
            beside: Default::default(),
            warned: Num(0.0),
            failed: Num(0.0),
        };
        let session = Session {
            folder,
            found,
            state: state.clone(),
            turn: 0,
            work: None,
            ending: None,
            metro: None,
            port: None,
            udid: None,
            node: None,
            open: None,
            beside: HashMap::new(),
            logs: VecDeque::new(),
            waiting: VecDeque::new(),
            warnings: Vec::new(),
            sending: None,
            code: CodeGate::open(),
            over: watch::Sender::new(()),
            number: 0,
            timed: Timed::default(),
            mark: String::new(),
            again: false,
        };
        let held = Rc::new(RefCell::new(session));
        self.sessions.borrow_mut().insert(session_id.to_owned(), held.clone());
        (self.deps.on_state)(session_id, Some(state));
        Some(held)
    }

    pub fn look(&self, session_id: &str) -> Option<SimulatorApp> {
        self.look_for(session_id).map(|held| held.borrow().state.clone())
    }

    /// Whether the app open is the one chosen, in the version chosen.
    fn is_open(session: &Session) -> bool {
        session.open.as_ref().is_some_and(|open| Some(&open.id) == session.state.chosen.as_ref() && open.configuration == session.state.configuration)
    }

    fn choose(&self, session_id: &str, app: Option<&str>, configuration: Option<AppConfiguration>, relaunch: Option<bool>) {
        let Some(held) = self.held(session_id) else { return };
        let app = app.filter(|app| held.borrow().found.iter().any(|each| each.found.id == *app)).map(str::to_owned);
        self.change(session_id, &held, |state| {
            if let Some(app) = app {
                if state.chosen.as_ref() != Some(&app) {
                    state.bundle_id = None;
                }
                state.chosen = Some(app);
            }
            state.configuration = configuration.unwrap_or_else(|| state.configuration.clone());
            state.relaunch = relaunch.unwrap_or(state.relaunch);
        });
        let outdated = {
            let session = held.borrow();
            session.open.is_some() && !Self::is_open(&session)
        };
        self.change(session_id, &held, |state| state.outdated = outdated);
        self.keep_choice(session_id, &held);
    }

    fn keep_choice(&self, session_id: &str, held: &Held) {
        let Some(file) = &self.deps.file else { return };
        let choice = {
            let session = held.borrow();
            Choice { chosen: session.state.chosen.clone(), configuration: session.state.configuration.clone(), relaunch: session.state.relaunch }
        };
        let mut choices = self.choices.borrow_mut();
        choices.retain(|(id, _)| id != session_id);
        choices.push((session_id.to_owned(), choice));
        let spare = choices.len().saturating_sub(MAX_CHOICES);
        choices.drain(..spare);
        let listed: serde_json::Map<_, _> =
            choices.iter().map(|(id, each)| (id.clone(), serde_json::json!({ "chosen": each.chosen, "configuration": each.configuration, "relaunch": each.relaunch }))).collect();
        if let Err(why) = write_whole(file, &serde_json::Value::Object(listed).to_string()) {
            (self.deps.log)("cannot write the apps chosen down", why.to_string());
        }
    }

    fn current(held: &Held, turn: u64) -> Result<(), Halt> {
        if held.borrow().turn == turn { Ok(()) } else { Err(Halt::CalledOff) }
    }

    /// Builds and opens the app chosen, on the session's device, started if need be. Ends once it runs or has failed, its
    /// state saying which.
    pub async fn launch(&self, session_id: &str) -> Result<(), String> {
        let held = self.look_for(session_id).ok_or(NOT_ALLOWED)?;
        let app = {
            let session = held.borrow();
            session.found.iter().find(|app| Some(&app.found.id) == session.state.chosen.as_ref()).cloned()
        }
        .ok_or("no app for a phone in this folder")?;
        self.close(&held);
        self.halt(&held);
        let turn = {
            let mut session = held.borrow_mut();
            (session.udid, session.again) = (None, false);
            session.turn += 1;
            session.turn
        };
        self.wipe(session_id, &held);
        let since = Num(self.now() as f64);
        self.change(session_id, &held, |state| {
            (state.phase, state.step, state.since) = (AppPhase::Launching, Some(AppStep::Device), since);
            (state.built, state.usual, state.failure) = (Some(Num(0.0)), Some(None), None);
            (state.warned, state.failed, state.outdated) = (Num(0.0), Num(0.0), false);
            state.file.clear();
            state.errors.clear();
            state.output.clear();
        });
        match self.run_launch(session_id, &held, turn, app).await {
            Ok(()) => {}
            Err(Halt::CalledOff) => return Ok(()),
            Err(Halt::Failed(..)) if Self::current(&held, turn).is_err() => return Ok(()),
            Err(Halt::Failed(failure, mut output)) => {
                tail(&mut output);
                let took = Num((self.now() - since.0 as i64) as f64);
                self.change(session_id, &held, |state| {
                    (state.phase, state.step, state.took) = (AppPhase::Failed, None, took);
                    (state.failure, state.output) = (Some(failure.to_owned()), output);
                });
            }
        }
        if held.borrow().again
            && let Some(apps) = self.own.upgrade()
        {
            let session_id = session_id.to_owned();
            // boxed: it comes back to a launch
            let again: LocalBoxFuture<'static, ()> = Box::pin(async move { apps.turn_ended(&session_id).await });
            spawn_local(again);
        }
        Ok(())
    }

    fn step(&self, session_id: &str, held: &Held, turn: u64, next: AppStep) -> Result<(), Halt> {
        Self::current(held, turn)?;
        if matches!(next, AppStep::Project | AppStep::Pods) {
            held.borrow_mut().timed.whole = true;
            self.expect(session_id, held);
        }
        self.change(session_id, held, |state| {
            state.step = Some(next);
            state.file.clear();
        });
        Ok(())
    }

    /// What the launch under way is, known better as it goes: how long it should take follows.
    fn expect(&self, session_id: &str, held: &Held) {
        let built = held.borrow().state.built.map_or(0.0, |built| built.0);
        let usual = self.usual(held, built);
        self.change(session_id, held, |state| state.usual = Some(usual));
    }

    /// A past launch like the one under way, as long as it would be with the start of this one's device.
    fn usual(&self, held: &Held, built: f64) -> Option<PastLaunch> {
        let session = held.borrow();
        let past = self.times.borrow().usual(&session.timed.app, session.timed.whole, built)?;
        Some(PastLaunch { ms: Num(past.ms.0 + session.timed.device as f64), ..past })
    }

    fn keep_time(&self, held: &Held) {
        let session = held.borrow();
        let ms = Num((self.now() - session.state.since.0 as i64 - session.timed.device) as f64);
        let launch = PastLaunch { ms, built: session.state.built.unwrap_or(Num(0.0)), whole: session.timed.whole };
        if let Err(why) = self.times.borrow_mut().add(&session.timed.app, launch) {
            (self.deps.log)("cannot write down how long the launch took", why.to_string());
        }
    }

    /// Waits until nothing else of ours writes in a native project.
    async fn alone(&self, native: &Path) -> OwnedMutexGuard<()> {
        let lock = self.builds.borrow_mut().entry(native.to_owned()).or_default().clone();
        lock.lock_owned().await
    }

    async fn run_launch(&self, session_id: &str, held: &Held, turn: u64, mut app: IosApp) -> Result<(), Halt> {
        let ending = held.borrow().ending.clone();
        if let Some(ending) = ending {
            ending.await;
        }
        self.step(session_id, held, turn, AppStep::Device)?;
        let udid = (self.deps.device)(session_id, needed_by(&app)).await.map_err(|why| Halt::Failed("device", why))?;
        // stopped while the device started
        Self::current(held, turn)?;
        let device = self.now() - held.borrow().state.since.0 as i64;
        held.borrow_mut().udid = Some(udid.clone());
        let script = is_script(&app.found.kind);
        let node = if script { (self.deps.node_for)(app.root.clone()).await } else { None };
        let configuration = {
            let mut session = held.borrow_mut();
            session.node = node;
            session.state.configuration.clone()
        };
        let android = is_android(&udid);
        let native = if android { android_folder(&app) } else { app.native.clone() };
        let what = if app.target.is_empty() { &app.found.id } else { &app.target };
        let timed = [&native.to_string_lossy(), what.as_str(), configuration.as_str()].join("\n");
        let whole = !self.times.borrow().knows(&timed);
        held.borrow_mut().timed = Timed { app: timed, whole, device };
        self.expect(session_id, held);
        if script {
            let _alone = self.alone(&native).await;
            if android {
                self.prepare_android(session_id, held, turn, &app).await?;
            } else {
                self.prepare(session_id, held, turn, &mut app).await?;
            }
        }
        let folder = code_folder(&held.borrow());
        let mark = (self.deps.mark)(folder).await;
        held.borrow_mut().mark = mark;
        let reloads = script && configuration == AppConfiguration::Debug;
        if reloads {
            self.step(session_id, held, turn, AppStep::Metro)?;
            self.serve(session_id, held, turn, &app).await?;
        }
        self.step(session_id, held, turn, AppStep::Compile)?;
        let configuration = held.borrow().state.configuration.clone();
        let built = {
            let _alone = self.alone(&native).await;
            Self::current(held, turn)?;
            if android {
                self.build_android(session_id, held, turn, &app, &udid, &configuration).await?
            } else {
                self.build(session_id, held, turn, &app, &udid, &configuration).await?
            }
        };
        self.step(session_id, held, turn, AppStep::Install)?;
        self.change(session_id, held, |state| state.bundle_id = Some(built.bundle_id.clone()));
        self.install_on(&udid, &built.path).await?;
        self.step(session_id, held, turn, AppStep::Open)?;
        if reloads {
            let mut session = held.borrow_mut();
            session.code.start();
            session.code = CodeGate::closed();
        }
        let port = held.borrow().port;
        if let Some(port) = port.filter(|_| reloads && !android) {
            self.tell_metro(&udid, &built.bundle_id, port).await;
        }
        if android {
            self.open_on_android(session_id, held, turn, &app, &udid, &built, configuration, reloads).await?;
        } else {
            self.open(session_id, held, turn, &app, &udid, &built, configuration, reloads).await?;
        }
        if Self::current(held, turn).is_ok() && held.borrow().state.phase == AppPhase::Launching {
            self.keep_time(held);
            let since = Num(self.now() as f64);
            self.change(session_id, held, |state| (state.phase, state.step, state.since) = (AppPhase::Running, None, since));
        }
        if Self::current(held, turn).is_ok() {
            for udid in (self.deps.beside)(session_id) {
                self.spawn_beside(session_id, udid);
            }
        }
        let code = held.borrow().code.clone();
        code.wait().await;
        Ok(())
    }

    /// Where the app on a device looks for its code.
    async fn tell_metro(&self, udid: &str, bundle_id: &str, port: u16) {
        let args = words(&["simctl", "spawn", udid, "defaults", "write", bundle_id, "RCT_jsLocation", &format!("localhost:{port}")]);
        (self.deps.run)(XCRUN, &args, RunOptions::default()).await;
    }

    /// Runs what prepares a build, to its end.
    async fn work(&self, held: &Held, failure: &'static str, (program, args): (String, Vec<String>), cwd: &Path) -> Result<(), Halt> {
        let output = Rc::new(RefCell::new(String::new()));
        let heard = output.clone();
        let node = held.borrow().node.clone();
        let process = (self.deps.start)(Program { program, args, cwd: Some(cwd.to_owned()), node, on_line: Box::new(move |line| add_line(&heard, line)) });
        let code = self.ending_within(held, &process, PREPARE).await;
        if code != 0 {
            return Err(Halt::Failed(failure, output.take()));
        }
        Ok(())
    }

    /// The code of what builds, stopped when it takes too long.
    async fn ending_within(&self, held: &Held, process: &Started, limit: Duration) -> i32 {
        held.borrow_mut().work = Some(process.clone());
        let code = match timeout(limit, process.done()).await {
            Ok(code) => code,
            Err(_) => {
                process.stop();
                process.done().await
            }
        };
        let mut session = held.borrow_mut();
        if session.work.as_ref().is_some_and(|work| work.is(process)) {
            session.work = None;
        }
        code
    }

    async fn must(&self, failure: &'static str, program: &str, args: &[&str]) -> Result<(), Halt> {
        let done = (self.deps.run)(program, &words(args), RunOptions { timeout: Some(SETTINGS), ..RunOptions::default() }).await;
        if done.code != 0 {
            return Err(Halt::Failed(failure, done.stderr));
        }
        Ok(())
    }

    /// The iOS project of a JavaScript app: written when Expo has not yet, its libraries installed when they changed.
    async fn prepare(&self, session_id: &str, held: &Held, turn: u64, app: &mut IosApp) -> Result<(), Halt> {
        let missing_modules = || Halt::Failed("modules", String::new());
        let tool = metro::package_bin(&app.root, metro::tool_of(&app.found.kind)).ok_or_else(missing_modules)?;
        if app.found.kind == AppKind::Expo && project_in(&app.native).is_none() {
            self.step(session_id, held, turn, AppStep::Project)?;
            self.work(held, "project", metro::bin_command(&app.root, &tool, &["prebuild", "-p", "ios", "--no-install"]), &app.root).await?;
        }
        let lock = |file: &str| std::fs::read_to_string(app.native.join(file)).ok();
        if uses_swift_packages(&app.native) {
            if !app.native.join("build/generated/autolinking/Package.swift").exists() {
                self.step(session_id, held, turn, AppStep::Pods)?;
                let react_native = metro::package_bin(&app.root, "react-native").ok_or_else(missing_modules)?;
                self.work(held, "packages", metro::bin_command(&app.root, &react_native, &["spm", "update"]), &app.root).await?;
            }
        } else if app.native.join("Podfile").exists() {
            let locked = lock("Podfile.lock");
            let missing = missing_pods(&app.root, locked.as_deref().unwrap_or_default()).join(" ");
            let tried = self.pods_tried.borrow().get(&app.native) == Some(&missing);
            if locked.is_none() || locked != lock("Pods/Manifest.lock") || !missing.is_empty() && !tried {
                self.step(session_id, held, turn, AppStep::Pods)?;
                self.work(held, "pods", ("pod".to_owned(), words(&["install"])), &app.native).await?;
                self.pods_tried.borrow_mut().insert(app.native.clone(), missing);
            }
        }
        app.target = project_in(&app.native).and_then(|project| project.targets.into_iter().next()).unwrap_or_default();
        if let Some(found) = held.borrow_mut().found.iter_mut().find(|each| each.found.id == app.found.id) {
            found.target.clone_from(&app.target);
        }
        Ok(())
    }

    /// The app's code served: by the user's own Metro when one serves this folder, else by ours, kept from a launch to the
    /// next.
    async fn serve(&self, session_id: &str, held: &Held, turn: u64, app: &IosApp) -> Result<(), Halt> {
        let root = metro::real(&app.root);
        if held.borrow().metro.as_ref().is_some_and(|metro| metro.root != root) {
            self.release(session_id, held);
        }
        let first = self.deps.metro_port;
        let metro = loop {
            let ours = self.metros.borrow().get(&root).cloned();
            if let Some(metro) = ours {
                break metro;
            }
            let theirs = metro::running_metro(&app.root, first).await;
            if let Some(port) = theirs.filter(|_| !self.metros.borrow().contains_key(&root)) {
                Self::current(held, turn)?;
                held.borrow_mut().port = Some(port);
                self.change(session_id, held, |state| state.metro = Some(MetroOwner::Theirs));
                return Ok(());
            }
            let taken = || self.metros.borrow().values().map(|metro| metro.port).collect::<BTreeSet<_>>();
            let port = metro::free_port(&taken(), first).await;
            Self::current(held, turn)?;
            let ours = self.metros.borrow().get(&root).cloned();
            if let Some(metro) = ours {
                break metro;
            }
            let port = port.ok_or_else(|| Halt::Failed("metro", "no free port for Metro".to_owned()))?;
            if !taken().contains(&port) {
                let node = held.borrow().node.clone();
                break self.start_metro(app, root.clone(), port, node)?;
            }
        };
        metro.users.borrow_mut().insert(session_id.to_owned());
        {
            let mut session = held.borrow_mut();
            (session.port, session.metro) = (Some(metro.port), Some(metro.clone()));
        }
        let deadline = self.now() + METRO_MS;
        loop {
            let served = if metro.ended.get() { None } else { metro::metro_at(metro.port).await };
            Self::current(held, turn)?;
            if metro.ended.get() || self.now() > deadline {
                return Err(Halt::Failed("metro", metro.said.borrow().clone()));
            }
            if served.is_some_and(|served| served.is_empty() || metro::real(Path::new(&served)) == root) {
                break;
            }
            sleep(Duration::from_millis(300)).await;
        }
        self.change(session_id, held, |state| state.metro = Some(MetroOwner::Ours));
        Ok(())
    }

    fn start_metro(&self, app: &IosApp, root: PathBuf, port: u16, node: Option<PathBuf>) -> Result<Rc<Metro>, Halt> {
        let (program, args) = metro::metro_command(&app.found.kind, &app.root, port).ok_or_else(|| Halt::Failed("modules", String::new()))?;
        let metro = Rc::new(Metro { process: Default::default(), port, root: root.clone(), users: RefCell::default(), said: RefCell::default(), ended: Cell::default() });
        let (apps, heard) = (self.own.clone(), Rc::downgrade(&metro));
        let on_line = Box::new(move |line: &str| {
            let (Some(apps), Some(metro)) = (apps.upgrade(), heard.upgrade()) else { return };
            {
                let mut said = metro.said.borrow_mut();
                said.push_str(line);
                said.push('\n');
                tail(&mut said);
            }
            if let Some((said, broken)) = build::metro_line(line) {
                apps.for_users(&metro, |id, held| apps.hear_metro(id, held, said.clone(), broken));
            }
        });
        let process = (self.deps.start)(Program { program, args, cwd: Some(app.root.clone()), node, on_line });
        let done = process.done();
        let _ = metro.process.set(process);
        self.metros.borrow_mut().insert(root, metro.clone());
        let (apps, ending) = (self.own.clone(), metro.clone());
        spawn_local(async move {
            done.await;
            ending.ended.set(true);
            let Some(apps) = apps.upgrade() else { return };
            if apps.metros.borrow().get(&ending.root).is_some_and(|metro| Rc::ptr_eq(metro, &ending)) {
                apps.metros.borrow_mut().remove(&ending.root);
            }
            apps.for_users(&ending, |id, held| {
                if !held.borrow().metro.as_ref().is_some_and(|metro| Rc::ptr_eq(metro, &ending)) {
                    return;
                }
                held.borrow_mut().metro = None;
                apps.change(id, held, |state| state.metro = None);
            });
        });
        Ok(metro)
    }

    fn for_users(&self, metro: &Metro, mut tell: impl FnMut(&str, &Held)) {
        let users: Vec<String> = metro.users.borrow().iter().cloned().collect();
        for id in users {
            if let Some(held) = self.held(&id) {
                tell(&id, &held);
            }
        }
    }

    /// A file more is compiled: told to the pages at their pace.
    fn compiled(&self, session_id: &str, held: &Held, file: String, built: u64) {
        let built = built as f64;
        let usual = self.usual(held, built);
        self.change(session_id, held, |state| (state.file, state.built, state.usual) = (file, Some(Num(built)), Some(usual)));
    }

    async fn build(&self, session_id: &str, held: &Held, turn: u64, app: &IosApp, udid: &str, configuration: &AppConfiguration) -> Result<BuiltApp, Halt> {
        let slow = || RunOptions { timeout: Some(SETTINGS), ..RunOptions::default() };
        let container = xcode_arguments(&app.native).ok_or_else(|| Halt::Failed("project", String::new()))?;
        let project = project_in(&app.native).map(|project| ["-project".to_owned(), project.file.to_string_lossy().into_owned()]);
        let asked: Vec<String> = words(&["-list", "-json"]).into_iter().chain(project.unwrap_or_else(|| container.clone())).collect();
        let listed = (self.deps.run)(XCODEBUILD, &asked, slow()).await;
        let schemes = if listed.code == 0 { build::schemes_of(&listed.stdout) } else { Vec::new() };
        let scheme = build::scheme_for(&app.target, &schemes).ok_or_else(|| Halt::Failed("tool", listed.stderr.clone()))?;
        Self::current(held, turn)?;
        let what: Vec<String> = container.into_iter().chain(words(&["-scheme", scheme, "-configuration", configuration.as_str(), "-destination", &format!("id={udid}")])).collect();
        let results = dropped::own_folder("snowkite-build-").map_err(|why| Halt::Failed("tool", why.to_string()))?;
        let bundle = results.path().join("build.xcresult").to_string_lossy().into_owned();
        let output = Rc::new(RefCell::new(String::new()));
        let count = Rc::new(Cell::new(0_u64));
        let (heard, counted, apps, session, id) = (output.clone(), count.clone(), self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let mut told = 0;
        let on_line = Box::new(move |line: &str| {
            add_line(&heard, line);
            let Some(file) = build::compiled_file(line) else { return };
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            if Self::current(&held, turn).is_err() {
                return;
            }
            counted.set(counted.get() + 1);
            if apps.now() - told < LOG_EVERY_MS {
                return;
            }
            told = apps.now();
            apps.compiled(&id, &held, file, counted.get());
        });
        let args = what.iter().cloned().chain(words(&["-resultBundlePath", &bundle, "ENABLE_ONLY_ACTIVE_RESOURCES=NO", "build"])).collect();
        let node = held.borrow().node.clone();
        let process = (self.deps.start)(Program { program: XCODEBUILD.to_owned(), args, cwd: Some(app.native.clone()), node, on_line });
        let code = self.ending_within(held, &process, BUILD).await;
        Self::current(held, turn)?;
        let built = Num(count.get() as f64);
        self.change(session_id, held, |state| state.built = Some(built));
        if code != 0 {
            let read = (self.deps.run)(XCRUN, &words(&["xcresulttool", "get", "build-results", "--path", &bundle, "--compact"]), slow()).await;
            let folder = held.borrow().folder.clone();
            let errors = build::build_errors(&read.stdout, &folder_names(&folder), |file| read_source(&folder, file));
            self.change(session_id, held, |state| state.errors = errors);
            return Err(Halt::Failed("build", output.take()));
        }
        let asked: Vec<String> = what.into_iter().chain(words(&["-showBuildSettings", "-json"])).collect();
        let settings = (self.deps.run)(XCODEBUILD, &asked, slow()).await;
        let built = build::built_app(&settings.stdout, &app.target).filter(|built| settings.code == 0 && is_bundle_id(&built.bundle_id));
        built.ok_or(Halt::Failed("tool", settings.stderr))
    }

    /// Opens the app, its lines followed until it ends.
    #[allow(clippy::too_many_arguments)]
    async fn open(&self, session_id: &str, held: &Held, turn: u64, app: &IosApp, udid: &str, built: &BuiltApp, configuration: AppConfiguration, reloads: bool) -> Result<(), Halt> {
        let script = is_script(&app.found.kind);
        let (listens, listening) = oneshot::channel();
        let mut listens = Some(listens);
        let (apps, session, id) = (self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let on_line = Box::new(move |line: &str| {
            if line.starts_with("Filtering the log data")
                && let Some(listens) = listens.take()
            {
                let _ = listens.send(());
            }
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            if build::starts_code(line) {
                held.borrow().code.start();
            }
            if let Some(said) = build::system_line(line) {
                apps.say(&id, &held, said);
            }
        });
        let predicate = build::log_predicate(&built.executable, script);
        let args = words(&["simctl", "spawn", udid, "log", "stream", "--style", "ndjson", "--level", "info", "--predicate", &predicate]);
        let log = (self.deps.start)(Program { program: XCRUN.to_owned(), args, cwd: None, node: None, on_line });
        // the stream says its filter once it listens: opened before, the app's first lines would be lost
        let _ = timeout(LISTEN, listening).await;
        if Self::current(held, turn).is_err() {
            log.stop();
            return Err(Halt::CalledOff);
        }
        let printed = Rc::new(RefCell::new(String::new()));
        let (heard, apps, session, id) = (printed.clone(), self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let on_line = Box::new(move |line: &str| {
            add_line(&heard, line);
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            // a JavaScript app's own words come through its console: what else it prints is its libraries'
            if let Some(said) = build::printed_line(line).filter(|said| !script || said.level == AppLogLevel::Error) {
                apps.say(&id, &held, said);
            }
        });
        let args = words(&["simctl", "launch", "--console-pty", "--terminate-running-process", udid, &built.bundle_id]);
        let process = (self.deps.start)(Program { program: XCRUN.to_owned(), args, cwd: None, node: None, on_line });
        let number = self.number();
        let done = process.done();
        held.borrow_mut().open = Some(Open {
            number,
            path: built.path.clone(),
            bundle_id: built.bundle_id.clone(),
            script: reloads,
            expo: app.found.kind == AppKind::Expo,
            id: app.found.id.clone(),
            configuration,
            process,
            log,
        });
        let (apps, session, id) = (self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        spawn_local(async move {
            let code = done.await;
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            apps.closed_by_itself(&id, &held, number, code, &printed);
        });
        let port = held.borrow().port;
        if let Some(port) = port.filter(|_| reloads && app.found.kind == AppKind::Expo) {
            self.open_dev_client(udid, &built.path, port).await;
        }
        Ok(())
    }

    async fn install_on(&self, udid: &str, app: &Path) -> Result<(), Halt> {
        if !is_android(udid) {
            return self.must("install", XCRUN, &["simctl", "install", udid, &app.to_string_lossy()]).await;
        }
        install_android(&(self.deps.adb)(udid), app).await.map_err(|why| Halt::Failed("install", why))
    }

    /// The Android project of a JavaScript app, written when Expo has not yet; Gradle brings its libraries by itself.
    async fn prepare_android(&self, session_id: &str, held: &Held, turn: u64, app: &IosApp) -> Result<(), Halt> {
        let tool = metro::package_bin(&app.root, metro::tool_of(&app.found.kind)).ok_or_else(|| Halt::Failed("modules", String::new()))?;
        if app.found.kind != AppKind::Expo || app.root.join("android").exists() {
            return Ok(());
        }
        self.step(session_id, held, turn, AppStep::Project)?;
        self.work(held, "project", metro::bin_command(&app.root, &tool, &["prebuild", "-p", "android", "--no-install"]), &app.root).await
    }

    async fn build_android(&self, session_id: &str, held: &Held, turn: u64, app: &IosApp, udid: &str, configuration: &AppConfiguration) -> Result<BuiltApp, Halt> {
        static TOLD: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)error|^e: ").expect("a fixed pattern"));
        let native = android_folder(app);
        let module = if app.found.kind == AppKind::Gradle { Some(app.target.clone()) } else { app_modules(&native).into_iter().next() };
        let module = module.ok_or_else(|| Halt::Failed("project", String::new()))?;
        let said = (self.deps.adb)(udid)(words(&["shell", "getprop", "ro.product.cpu.abi"]), None).await.stdout;
        let abi = Some(said.trim()).filter(|abi| !abi.is_empty() && abi.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))).map(str::to_owned);
        let asked_abi = abi.as_deref().filter(|_| is_script(&app.found.kind));
        let command = gradle_command(&native, &module, configuration, asked_abi, std::env::consts::OS);
        let (program, args) = command.ok_or_else(|| Halt::Failed("tool", "gradlew".to_owned()))?;
        Self::current(held, turn)?;
        let output = Rc::new(RefCell::new(String::new()));
        let printed = Rc::new(RefCell::new(String::new()));
        let count = Rc::new(Cell::new(0_u64));
        let (heard, errors, counted, apps, session, id) = (output.clone(), printed.clone(), count.clone(), self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let mut told = 0;
        let on_line = Box::new(move |line: &str| {
            add_line(&heard, line);
            if errors.borrow().len() < MAX_SOURCE as usize && TOLD.is_match(line).unwrap_or(false) {
                let mut errors = errors.borrow_mut();
                errors.push_str(line);
                errors.push('\n');
            }
            let Some(task) = gradle_task(line) else { return };
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            if Self::current(&held, turn).is_err() {
                return;
            }
            counted.set(counted.get() + 1);
            if apps.now() - told < LOG_EVERY_MS {
                return;
            }
            told = apps.now();
            apps.compiled(&id, &held, task.to_owned(), counted.get());
        });
        let node = held.borrow().node.clone();
        let process = (self.deps.start)(Program { program, args, cwd: Some(native.clone()), node, on_line });
        let code = self.ending_within(held, &process, BUILD).await;
        Self::current(held, turn)?;
        let built = Num(count.get() as f64);
        self.change(session_id, held, |state| state.built = Some(built));
        if code != 0 {
            let folder = held.borrow().folder.clone();
            let errors = gradle_errors(&printed.borrow(), &folder_names(&folder), |file| read_source(&folder, file));
            self.change(session_id, held, |state| state.errors = errors);
            return Err(Halt::Failed("build", output.take()));
        }
        built_apk(&native.join(&module), configuration, abi.as_deref()).ok_or_else(|| Halt::Failed("tool", output.take()))
    }

    /// Opens the app on an emulator. Its log is that of its process, from its first line: Android keeps them.
    #[allow(clippy::too_many_arguments)]
    async fn open_on_android(
        &self,
        session_id: &str,
        held: &Held,
        turn: u64,
        app: &IosApp,
        udid: &str,
        built: &BuiltApp,
        configuration: AppConfiguration,
        reloads: bool,
    ) -> Result<(), Halt> {
        let (adb, script) = ((self.deps.adb)(udid), is_script(&app.found.kind));
        let failed = |why| Halt::Failed("open", why);
        let port = held.borrow().port;
        if let Some(port) = port.filter(|_| reloads) {
            reach_metro(&adb, port).await;
        }
        open_android(&adb, &built.bundle_id).await.map_err(failed)?;
        let link = dev_client_link(&android_folder(app)).filter(|_| reloads && app.found.kind == AppKind::Expo);
        if let Some(link) = link {
            open_link(&adb, &link).await;
        }
        let pid = process_of(&adb, &built.bundle_id).await;
        if Self::current(held, turn).is_err() {
            close_android(&adb, &built.bundle_id).await;
            return Err(Halt::CalledOff);
        }
        let Some(pid) = pid else {
            let said = adb(words(&["logcat", "-d", "-t", "200", "-v", "tag", "AndroidRuntime:E", "*:S"]), None).await.stdout;
            let fell: Vec<Said> = said.lines().filter_map(|line| logcat_line(line, script)).collect();
            let output: String = fell.iter().map(|each| each.text.as_str()).collect::<Vec<_>>().join("\n").chars().take(MAX_OUTPUT).collect();
            for each in fell {
                self.say(session_id, held, each);
            }
            let since = Num(self.now() as f64);
            self.change(session_id, held, |state| (state.phase, state.step, state.since, state.output) = (AppPhase::Crashed, None, since, output));
            return Ok(());
        };
        let (apps, session, id) = (self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let on_line = Box::new(move |line: &str| {
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            if starts_code_on_android(line) {
                held.borrow().code.start();
            }
            if let Some(said) = logcat_line(line, script) {
                apps.say(&id, &held, said);
            }
        });
        let log = (self.deps.follow_adb)(udid, words(&["logcat", "-v", "tag", &format!("--pid={pid}")]), on_line).map_err(failed)?;
        let process = self.while_open(udid, &built.bundle_id, &pid).map_err(failed)?;
        let number = self.number();
        let done = process.done();
        held.borrow_mut().open = Some(Open {
            number,
            path: built.path.clone(),
            bundle_id: built.bundle_id.clone(),
            script: reloads,
            expo: app.found.kind == AppKind::Expo,
            id: app.found.id.clone(),
            configuration,
            process,
            log,
        });
        let (apps, session, id) = (self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        spawn_local(async move {
            done.await;
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            apps.gone_from_android(&id, &held, number);
        });
        Ok(())
    }

    /// An app's process on an emulator, over when it is; stopped, the app closes.
    fn while_open(&self, udid: &str, bundle_id: &str, pid: &str) -> Result<Started, String> {
        let follow = (self.deps.follow_adb)(udid, words(&["shell", &format!("while [ -d /proc/{pid} ]; do sleep 1; done")]), Box::new(|_| {}))?;
        let (adb, bundle_id, stopping) = ((self.deps.adb)(udid), bundle_id.to_owned(), follow.clone());
        let stop = move || {
            let (adb, bundle_id) = (adb.clone(), bundle_id.clone());
            spawn_local(async move { close_android(&adb, &bundle_id).await });
            stopping.stop();
        };
        Ok(Started::new(stop, follow.done()))
    }

    /// The app's process on an emulator ended without being asked to.
    fn gone_from_android(&self, session_id: &str, held: &Held, number: u64) {
        let open = {
            let mut session = held.borrow_mut();
            if !session.open.as_ref().is_some_and(|open| open.number == number) {
                return;
            }
            session.open.take()
        };
        if let Some(open) = open {
            open.log.stop();
        }
        let now = self.now();
        let fell: Vec<String> = {
            let session = held.borrow();
            session.code.start();
            session.logs.iter().filter(|entry| entry.level == AppLogLevel::Error && now - (entry.at.0 as i64) < FELL_MS).map(|entry| entry.text.clone()).collect()
        };
        let phase = if fell.is_empty() { AppPhase::Stopped } else { AppPhase::Crashed };
        let mut output = fell.join("\n");
        if !output.is_empty() {
            tail(&mut output);
        }
        self.change(session_id, held, |state| (state.phase, state.step, state.since, state.outdated, state.output) = (phase, None, Num(now as f64), false, output));
    }

    /// The app's process ended without being asked to.
    fn closed_by_itself(&self, session_id: &str, held: &Held, number: u64, code: i32, printed: &Rc<RefCell<String>>) {
        let open = {
            let mut session = held.borrow_mut();
            if !session.open.as_ref().is_some_and(|open| open.number == number) {
                return;
            }
            session.open.take()
        };
        if let Some(open) = open {
            open.log.stop();
        }
        let now = self.now();
        let crashed = {
            let session = held.borrow();
            session.code.start();
            code != 0 || session.logs.iter().any(|entry| entry.level == AppLogLevel::Error && now - (entry.at.0 as i64) < 3000)
        };
        let output = if crashed { printed.borrow().clone() } else { String::new() };
        let phase = if crashed { AppPhase::Crashed } else { AppPhase::Stopped };
        self.change(session_id, held, |state| (state.phase, state.step, state.since, state.outdated, state.output) = (phase, None, Num(now as f64), false, output));
    }

    /// An app with Expo's development client opens on a list of servers: it is sent to ours.
    async fn open_dev_client(&self, udid: &str, app: &Path, port: u16) {
        static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(exp\+[\w.-]+)""#).expect("a fixed pattern"));
        let plist = app.join("Info.plist").to_string_lossy().into_owned();
        let info = (self.deps.run)(PLUTIL, &words(&["-extract", "CFBundleURLTypes", "json", "-o", "-", &plist]), RunOptions::default()).await;
        let Some(scheme) = SCHEME.captures(&info.stdout).ok().flatten().and_then(|found| Some(found.get(1)?.as_str().to_owned())) else { return };
        let url = format!("{scheme}://expo-development-client/?url={}", encode(&format!("http://localhost:{port}")));
        (self.deps.run)(XCRUN, &words(&["simctl", "openurl", udid, &url]), RunOptions::default()).await;
    }

    fn spawn_beside(&self, session_id: &str, udid: String) {
        let Some(apps) = self.own.upgrade() else { return };
        let session_id = session_id.to_owned();
        spawn_local(async move { apps.open_beside(&session_id, &udid).await });
    }

    /// The app just launched, on a device put beside the session's own: installed and opened as it is, followed until it
    /// ends, its log left aside.
    pub async fn open_beside(&self, session_id: &str, udid: &str) {
        let Some(held) = self.held(session_id) else { return };
        let number = self.number();
        let (path, bundle_id, script, expo) = {
            let mut session = held.borrow_mut();
            let Some(open) = &session.open else { return };
            // what was built for one system does not run on the other
            if session.state.phase != AppPhase::Running || Some(udid) == session.udid.as_deref() || is_android(udid) != session.udid.as_deref().is_some_and(is_android) {
                return;
            }
            let opened = (open.path.clone(), open.bundle_id.clone(), open.script, open.expo);
            let slot = Beside { number, bundle_id: opened.1.clone(), process: None };
            if let Some(Beside { process: Some(before), .. }) = session.beside.insert(udid.to_owned(), slot) {
                before.stop();
            }
            opened
        };
        self.tell_beside(session_id, &held, udid, number, BesideState::Installing);
        let there = || held.borrow().beside.get(udid).is_some_and(|slot| slot.number == number);
        let failed = |why: String| {
            (self.deps.log)("cannot launch the app on the device beside", why);
            self.tell_beside(session_id, &held, udid, number, BesideState::Failed);
        };
        if let Err(Halt::Failed(_, why)) = self.install_on(udid, &path).await {
            return failed(why);
        }
        if !there() {
            return;
        }
        let port = held.borrow().port;
        if is_android(udid) {
            let adb = (self.deps.adb)(udid);
            if let Some(port) = port.filter(|_| script) {
                reach_metro(&adb, port).await;
            }
            if let Err(why) = open_android(&adb, &bundle_id).await {
                return failed(why);
            }
            let pid = process_of(&adb, &bundle_id).await;
            if !there() {
                close_android(&adb, &bundle_id).await;
                return;
            }
            let process = match pid.ok_or_else(|| "the app closed at once".to_owned()).and_then(|pid| self.while_open(udid, &bundle_id, &pid)) {
                Ok(process) => process,
                Err(why) => return failed(why),
            };
            if let Some(slot) = held.borrow_mut().beside.get_mut(udid) {
                slot.process = Some(process.clone());
            }
            let (apps, session, id, device) = (self.own.clone(), Rc::downgrade(&held), session_id.to_owned(), udid.to_owned());
            spawn_local(async move {
                process.done().await;
                let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
                apps.ended_beside(&id, &held, &device, number, BesideState::Stopped);
            });
            return self.tell_beside(session_id, &held, udid, number, BesideState::Running);
        }
        if let Some(port) = port.filter(|_| script) {
            self.tell_metro(udid, &bundle_id, port).await;
        }
        if !there() {
            return;
        }
        let (opened, mut runs) = oneshot::channel();
        let mut opened = Some(opened);
        let on_line = Box::new(move |_: &str| {
            if let Some(opened) = opened.take() {
                let _ = opened.send(());
            }
        });
        let args = words(&["simctl", "launch", "--console-pty", "--terminate-running-process", udid, &bundle_id]);
        let process = (self.deps.start)(Program { program: XCRUN.to_owned(), args, cwd: None, node: None, on_line });
        if let Some(slot) = held.borrow_mut().beside.get_mut(udid) {
            slot.process = Some(process.clone());
        }
        // its first line is simctl's, once the app is open
        let open = tokio::select! {
            biased;
            said = &mut runs => said.is_ok(),
            _ = process.done() => false,
        };
        if !open {
            return failed("simctl launch".to_owned());
        }
        let (apps, session, id, device) = (self.own.clone(), Rc::downgrade(&held), session_id.to_owned(), udid.to_owned());
        let done = process.done();
        spawn_local(async move {
            let code = done.await;
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            apps.ended_beside(&id, &held, &device, number, if code == 0 { BesideState::Stopped } else { BesideState::Crashed });
        });
        if let Some(port) = port.filter(|_| script && expo) {
            self.open_dev_client(udid, &path, port).await;
        }
        self.tell_beside(session_id, &held, udid, number, BesideState::Running);
    }

    fn ended_beside(&self, session_id: &str, held: &Held, udid: &str, number: u64, phase: BesideState) {
        self.tell_beside(session_id, held, udid, number, phase);
        if held.borrow().beside.get(udid).is_some_and(|slot| slot.number == number) {
            held.borrow_mut().beside.remove(udid);
        }
    }

    fn tell_beside(&self, session_id: &str, held: &Held, udid: &str, number: u64, phase: BesideState) {
        if held.borrow().beside.get(udid).is_some_and(|slot| slot.number == number) {
            self.change(session_id, held, |state| {
                state.beside.insert(udid.to_owned(), phase);
            });
        }
    }

    /// The app ends on the devices beside: all of them, or one; what is told of it goes too.
    fn close_beside(held: &Held, only: Option<&str>) {
        let mut session = held.borrow_mut();
        let gone: Vec<String> = session.beside.keys().filter(|udid| only.is_none_or(|only| only == *udid)).cloned().collect();
        for udid in gone {
            if let Some(Beside { process: Some(process), .. }) = session.beside.remove(&udid) {
                process.stop();
            }
        }
        match only {
            Some(udid) => {
                session.state.beside.remove(udid);
            }
            None => session.state.beside = Default::default(),
        }
    }

    /// A device beside the session's own came or left: the app running is launched there too.
    pub fn beside_changed(&self, session_id: &str, simulator: Option<(&str, SimulatorPhase)>) {
        let Some(held) = self.held(session_id) else { return };
        let live = (self.deps.beside)(session_id);
        let gone: Vec<String> = held.borrow().state.beside.iter().map(|(udid, _)| udid.to_owned()).filter(|udid| !live.contains(udid)).collect();
        for udid in &gone {
            Self::close_beside(&held, Some(udid));
        }
        if !gone.is_empty() {
            self.change(session_id, &held, |_| {});
        }
        if let Some((udid, SimulatorPhase::Live)) = simulator
            && held.borrow().state.beside.get(udid).is_none()
        {
            self.spawn_beside(session_id, udid.to_owned());
        }
    }

    /// The code read again without a build, or a new launch where that cannot be.
    pub async fn reload(&self, session_id: &str) -> Result<(), String> {
        if let Some(held) = self.held(session_id) {
            let port = {
                let session = held.borrow();
                let app = session.found.iter().find(|app| Some(&app.found.id) == session.state.chosen.as_ref());
                let reloads = app.is_some_and(|app| is_script(&app.found.kind)) && session.state.configuration == AppConfiguration::Debug;
                session.port.filter(|_| reloads && Self::is_open(&session))
            };
            if let Some(port) = port {
                let code = {
                    let mut session = held.borrow_mut();
                    session.code.start();
                    session.code = CodeGate::closed();
                    session.code.clone()
                };
                if metro::reload_apps(port).await {
                    code.wait().await;
                    return Ok(());
                }
            }
        }
        self.launch(session_id).await
    }

    /// Ends once no launch is under way in the session, nor the code of its app about to start.
    pub async fn ended(&self, session_id: &str) {
        let Some(held) = self.held(session_id) else { return };
        let mut over = held.borrow().over.subscribe();
        while held.borrow().state.phase == AppPhase::Launching {
            if over.changed().await.is_err() {
                break;
            }
        }
        let code = held.borrow().code.clone();
        code.wait().await;
    }

    /// The launch under way is called off, or the app closed; Metro stays for the next launch.
    pub fn stop(&self, session_id: &str) {
        let Some(held) = self.held(session_id) else { return };
        {
            let mut session = held.borrow_mut();
            session.turn += 1;
            session.again = false;
        }
        self.halt(&held);
        self.close(&held);
        if matches!(held.borrow().state.phase, AppPhase::Launching | AppPhase::Running) {
            let since = Num(self.now() as f64);
            self.change(session_id, &held, |state| {
                (state.phase, state.step, state.outdated, state.since) = (AppPhase::Stopped, None, false, since);
                state.file.clear();
            });
        }
    }

    /// The session's simulator is gone, or the session itself (`forget`): nothing started for it stays.
    pub fn leave(&self, session_id: &str, forget: bool) {
        let Some(held) = self.held(session_id) else { return };
        self.stop(session_id);
        self.release(session_id, &held);
        {
            let mut session = held.borrow_mut();
            (session.port, session.udid) = (None, None);
        }
        if !forget {
            self.change(session_id, &held, |state| {
                (state.metro, state.bundle_id) = (None, None);
                if state.phase == AppPhase::Stopped {
                    state.phase = AppPhase::Idle;
                }
            });
            return;
        }
        if let Some(sending) = held.borrow_mut().sending.take() {
            sending.abort();
        }
        self.sessions.borrow_mut().remove(session_id);
        (self.deps.on_state)(session_id, None);
    }

    pub fn shutdown(&self) {
        let sessions: Vec<String> = self.sessions.borrow().keys().cloned().collect();
        for session_id in sessions {
            self.leave(&session_id, true);
        }
    }

    /// A turn of the session ended: its app is launched again if the user asked for it and its files changed since.
    pub async fn turn_ended(&self, session_id: &str) {
        let Some(held) = self.held(session_id) else { return };
        let (turn, mark, folder) = {
            let mut session = held.borrow_mut();
            if !session.state.relaunch {
                return;
            }
            if session.state.phase == AppPhase::Launching {
                session.again = true;
                return;
            }
            if !matches!(session.state.phase, AppPhase::Running | AppPhase::Crashed | AppPhase::Failed) {
                return;
            }
            (session.turn, session.mark.clone(), code_folder(&session))
        };
        let now = (self.deps.mark)(folder).await;
        let changed = {
            let session = held.borrow();
            now != mark && session.turn == turn && session.state.phase != AppPhase::Stopped
        };
        if !changed || (self.deps.live_device)(session_id).is_none() {
            return;
        }
        held.borrow_mut().mark = now;
        if let Err(why) = self.reload(session_id).await {
            (self.deps.log)("cannot launch the app again", why);
        }
    }

    fn need_device(&self, session_id: &str) -> Result<String, String> {
        (self.deps.live_device)(session_id).ok_or_else(|| NOT_LIVE.to_owned())
    }

    pub async fn installed(&self, session_id: &str) -> Result<Vec<InstalledApp>, String> {
        let udid = self.need_device(session_id)?;
        if is_android(&udid) {
            return installed_android(&(self.deps.adb)(&udid)).await;
        }
        let run = |program: &'static str, args: Vec<String>, input: Option<String>| (self.deps.run)(program, &args, RunOptions { input, ..RunOptions::default() });
        let (listed, running) = tokio::join!(run(XCRUN, words(&["simctl", "listapps", &udid]), None), run(XCRUN, words(&["simctl", "spawn", &udid, "launchctl", "list"]), None));
        let why = |said: String, otherwise: &str| if said.is_empty() { otherwise.to_owned() } else { said };
        if listed.code != 0 {
            return Err(why(listed.stderr, "simctl does not answer"));
        }
        let json = run(PLUTIL, words(&["-convert", "json", "-o", "-", "-"]), Some(listed.stdout)).await;
        if json.code != 0 {
            return Err(why(json.stderr, "the apps could not be read"));
        }
        Ok(build::installed_apps(&json.stdout, &build::running_apps(&running.stdout)))
    }

    /// Installs an app built elsewhere, and opens it.
    pub async fn install(&self, session_id: &str, app: &Path) -> Result<(), String> {
        let udid = self.need_device(session_id)?;
        let android = is_android(&udid);
        if android != app.extension().is_some_and(|kind| kind == "apk") {
            return Err(if android { "this is no Android app (.apk)" } else { NOT_IOS }.to_owned());
        }
        if android {
            return install_android(&(self.deps.adb)(&udid), app).await;
        }
        let plist = app.join("Info.plist").to_string_lossy().into_owned();
        let read = (self.deps.run)(PLUTIL, &words(&["-extract", "CFBundleIdentifier", "raw", "-o", "-", &plist]), RunOptions::default()).await;
        let bundle_id = read.stdout.trim().to_owned();
        if read.code != 0 || !is_bundle_id(&bundle_id) {
            return Err(NOT_IOS.to_owned());
        }
        if self.held(session_id).is_some_and(|held| held.borrow().open.as_ref().is_some_and(|open| open.bundle_id == bundle_id)) {
            self.stop(session_id);
        }
        if let Err(Halt::Failed(_, why)) = self.must("install", XCRUN, &["simctl", "install", &udid, &app.to_string_lossy()]).await {
            return Err(why);
        }
        self.manage(session_id, "launch", &bundle_id).await
    }

    /// `verb`: launch, terminate or uninstall, as simctl names them.
    async fn manage(&self, session_id: &str, verb: &str, bundle_id: &str) -> Result<(), String> {
        let udid = self.need_device(session_id)?;
        if !is_bundle_id(bundle_id) {
            return Err(NOT_IOS.to_owned());
        }
        if verb != "launch" {
            // the app launched here ends by its own process: its state then says stopped, not crashed
            if self.held(session_id).is_some_and(|held| held.borrow().open.as_ref().is_some_and(|open| open.bundle_id == bundle_id)) {
                self.stop(session_id);
            }
            let others: Vec<(String, Held)> = self.sessions.borrow().iter().map(|(id, held)| (id.clone(), held.clone())).collect();
            for (id, held) in others {
                if held.borrow().beside.get(&udid).is_none_or(|slot| slot.bundle_id != bundle_id) {
                    continue;
                }
                Self::close_beside(&held, Some(&udid));
                self.change(&id, &held, |state| {
                    state.beside.insert(udid.clone(), BesideState::Stopped);
                });
            }
        }
        if is_android(&udid) {
            let adb = (self.deps.adb)(&udid);
            return match verb {
                "launch" => open_android(&adb, bundle_id).await,
                "terminate" => {
                    close_android(&adb, bundle_id).await;
                    Ok(())
                }
                _ => uninstall_android(&adb, bundle_id).await,
            };
        }
        let done = (self.deps.run)(XCRUN, &words(&["simctl", verb, &udid, bundle_id]), RunOptions::default()).await;
        if done.code != 0 && verb != "terminate" {
            return Err(if done.stderr.is_empty() { format!("simctl {verb}") } else { done.stderr });
        }
        Ok(())
    }

    /// Stops the build under way; the next one waits for its end.
    fn halt(&self, held: &Held) {
        let work = held.borrow_mut().work.take();
        let Some(work) = work else { return };
        work.stop();
        held.borrow_mut().ending = Some(work.done());
    }

    /// The session no longer runs its Metro, which ends with the last that does.
    fn release(&self, session_id: &str, held: &Held) {
        let Some(metro) = held.borrow_mut().metro.take() else { return };
        metro.users.borrow_mut().remove(session_id);
        if !metro.users.borrow().is_empty() {
            return;
        }
        if self.metros.borrow().get(&metro.root).is_some_and(|ours| Rc::ptr_eq(ours, &metro)) {
            self.metros.borrow_mut().remove(&metro.root);
        }
        if let Some(process) = metro.process.get() {
            process.stop();
        }
    }

    /// The device of a session as it is now: what was launched on another one, or on one that failed, is over.
    pub fn device_changed(&self, session_id: &str, simulator: Option<(&str, SimulatorPhase)>) {
        let Some(held) = self.held(session_id) else { return };
        let gone = {
            let session = held.borrow();
            let waiting = session.state.phase == AppPhase::Launching && session.udid.is_none();
            if simulator.is_some() && waiting {
                return;
            }
            !simulator.is_some_and(|(udid, phase)| phase == SimulatorPhase::Live && session.udid.as_deref().is_none_or(|own| own == udid))
        };
        if gone {
            self.leave(session_id, false);
        }
    }

    fn close(&self, held: &Held) {
        Self::close_beside(held, None);
        let open = {
            let mut session = held.borrow_mut();
            session.code.start();
            session.open.take()
        };
        let Some(open) = open else { return };
        open.log.stop();
        // simctl passes the signal on: the app ends with it
        open.process.stop();
    }

    /// Metro knows a warning from a plain line, one line at a time, which the system's log does not; and it alone tells
    /// code that does not read.
    fn hear_metro(&self, session_id: &str, held: &Held, said: Said, broken: bool) {
        if broken {
            held.borrow().code.start();
            return self.say(session_id, held, said);
        }
        if said.level != AppLogLevel::Warn {
            return;
        }
        let now = self.now();
        let entry = {
            let mut session = held.borrow_mut();
            let same = |entry: &&mut AppLog| entry.level == AppLogLevel::Info && first_line(&entry.text) == first_line(&said.text) && now - (entry.at.0 as i64) < SAME_LINE_MS;
            match session.logs.iter_mut().rev().find(same) {
                Some(entry) => {
                    entry.level = AppLogLevel::Warn;
                    Some(entry.clone())
                }
                None => {
                    session.warnings.retain(|(_, until)| *until > now);
                    session.warnings.push((said.text, now + SAME_LINE_MS));
                    let spare = session.warnings.len().saturating_sub(MAX_BATCH);
                    session.warnings.drain(..spare);
                    None
                }
            }
        };
        let Some(entry) = entry else { return };
        self.send(session_id, held, entry);
        self.change(session_id, held, |state| state.warned.0 += 1.0);
    }

    fn say(&self, session_id: &str, held: &Held, Said { level, text }: Said) {
        let now = self.now();
        let entry = {
            let mut session = held.borrow_mut();
            let known = (level == AppLogLevel::Info).then(|| session.warnings.iter().position(|(warned, until)| first_line(warned) == first_line(&text) && *until > now)).flatten();
            let level = match known {
                Some(at) => {
                    session.warnings.remove(at);
                    AppLogLevel::Warn
                }
                None => level,
            };
            session.number += 1;
            match level {
                AppLogLevel::Warn => session.state.warned.0 += 1.0,
                AppLogLevel::Error => session.state.failed.0 += 1.0,
                _ => {}
            }
            let entry = AppLog { n: Num(session.number as f64), at: Num(now as f64), level, text };
            session.logs.push_back(entry.clone());
            if session.logs.len() > MAX_LOGS {
                session.logs.pop_front();
            }
            entry
        };
        self.send(session_id, held, entry);
    }

    fn send(&self, session_id: &str, held: &Held, entry: AppLog) {
        {
            let mut session = held.borrow_mut();
            match session.waiting.iter_mut().find(|each| each.n == entry.n) {
                Some(waiting) => *waiting = entry,
                None => session.waiting.push_back(entry),
            }
            if session.waiting.len() > MAX_LOGS {
                session.waiting.pop_front();
            }
        }
        self.send_later(session_id, held);
    }

    fn send_later(&self, session_id: &str, held: &Held) {
        if held.borrow().sending.is_some() {
            return;
        }
        let (apps, session, id) = (self.own.clone(), Rc::downgrade(held), session_id.to_owned());
        let sending = spawn_local(async move {
            sleep(LOG_EVERY).await;
            let (Some(apps), Some(held)) = (apps.upgrade(), session.upgrade()) else { return };
            let (entries, state, more) = {
                let mut session = held.borrow_mut();
                session.sending = None;
                let batch = session.waiting.len().min(MAX_BATCH);
                let entries: Vec<AppLog> = session.waiting.drain(..batch).collect();
                let counted = entries.iter().any(|entry| entry.level != AppLogLevel::Info);
                (entries, counted.then(|| session.state.clone()), !session.waiting.is_empty())
            };
            (apps.deps.on_log)(&id, entries, false);
            if state.is_some() {
                (apps.deps.on_state)(&id, state);
            }
            if more {
                apps.send_later(&id, &held);
            }
        });
        held.borrow_mut().sending = Some(sending.abort_handle());
    }

    fn clear_log(&self, session_id: &str) {
        let Some(held) = self.held(session_id) else { return };
        self.wipe(session_id, &held);
        self.change(session_id, &held, |state| (state.warned, state.failed) = (Num(0.0), Num(0.0)));
    }

    fn wipe(&self, session_id: &str, held: &Held) {
        {
            let mut session = held.borrow_mut();
            session.logs.clear();
            session.waiting.clear();
        }
        (self.deps.on_log)(session_id, Vec::new(), true);
    }

    fn change(&self, session_id: &str, held: &Held, changes: impl FnOnce(&mut SimulatorApp)) {
        if !self.is(session_id, held) {
            return;
        }
        let state = {
            let mut session = held.borrow_mut();
            changes(&mut session.state);
            session.state.clone()
        };
        let phase = state.phase.clone();
        (self.deps.on_state)(session_id, Some(state));
        let session = held.borrow();
        if matches!(phase, AppPhase::Crashed | AppPhase::Failed) {
            session.code.start();
        }
        if phase != AppPhase::Launching {
            session.over.send_replace(());
        }
    }
}
