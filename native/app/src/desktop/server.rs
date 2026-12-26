//! The server the window speaks to: joined when one already listens on the port, else started and watched.
//!
//! The app starts today's server with its own Node, from the files laid beside the program (in `Contents/Resources` on
//! macOS, in `resources` elsewhere):
//!
//! ```text
//! node (node.exe on Windows)
//! port.mjs                 native/package/port.mjs
//! app/server/index.js      what `vite build -c vite.desktop.config.ts` makes, with the rest of out/ beside it
//! ```
//!
//! They speak one JSON message a line (server/app-port.ts): the server on its stdout, the app on its stdin, which closed
//! stops the server in order, so that none stays behind an app that was killed. Everything else the server prints goes to
//! `server.log` in the data folder. A message may hold a key: none is ever printed.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use atrium_core::net::link::{self, Link, News, Outbox};
use atrium_core::words;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::channel::mpsc::UnboundedReceiver;
use rune::{Cx, El, Tx, Waker, col, text};
use serde_json::{Value, json};

use crate::desktop::{awake, keys, notify, update};
use crate::theme::sizes as type_;
use crate::{Atrium, Place};

/// A server that stops sooner than this after it started is broken: it is not started again.
const STEADY: Duration = Duration::from_secs(10);
/// A server that has not said it is ready after this long is said on screen; it is still waited for.
const PATIENCE: Duration = Duration::from_secs(60);
/// What the server has to stop by itself: its own shutdown gives up after 10 s.
const GRACE: Duration = Duration::from_secs(12);
/// How long a joined server is watched. One that was closing is gone by then: its own shutdown gives up after 10 s, and
/// port.mjs leaves after 12 s.
const CLOSING: Duration = Duration::from_secs(15);
/// How long the login shell has to say its PATH.
const SHELL_PATIENCE: Duration = Duration::from_secs(5);
/// The port of the server, when `PORT` names none (server/config.ts).
const PORT: u16 = 4848;

/// The one this program runs, for those that have no `Atrium` at hand.
static RUNNING: OnceLock<Arc<Watch>> = OnceLock::new();

#[derive(Default)]
pub struct Server {
    /// none when the window was given the link of a server (`ATRIUM_PAIR`)
    watch: Option<Arc<Watch>>,
    /// the cover is shown
    broken: bool,
    /// the last word of the updater passed on
    told: Option<Value>,
}

/// What `connect` gives the window.
pub struct Connected {
    pub server: Server,
    pub outbox: Outbox,
    pub news: UnboundedReceiver<News>,
    /// none yet when the server is still starting: `Server::link` has it once it listens
    pub link: Option<Link>,
}

/// Connects to the server of `ATRIUM_PAIR`; in the app, joins the one already on the port or starts one. It does not
/// wait for it: the window opens at once.
pub fn connect() -> Result<Connected, String> {
    let exe = std::env::current_exe().map_err(|why| why.to_string())?;
    let home = std::env::home_dir().ok_or("no home folder")?;
    match how(|name| std::env::var_os(name), &exe, &home)? {
        How::Pair => {
            let link = Link::pair()?;
            let (outbox, news) = link::start(link.clone());
            Ok(Connected { server: Server::default(), outbox, news, link: Some(link) })
        }
        How::Run(plan) => {
            let (watch, give) = Watch::start(*plan);
            let (outbox, news) = link::start_when(move || give.recv().ok());
            let watch = RUNNING.get_or_init(|| watch).clone();
            Ok(Connected { server: Server { watch: Some(watch), ..Server::default() }, outbox, news, link: None })
        }
    }
}

/// Ends the server this app started and waits for it, as the app quits or before it is replaced. A server that was joined
/// is left running.
pub fn stop() {
    if let Some(watch) = RUNNING.get() {
        watch.stop();
    }
}

impl Server {
    /// A server of a test: it says `working` sessions work, its settings are those of `data`.
    #[cfg(test)]
    pub(crate) fn of_a_test(data: &Path, working: u64) -> Self {
        let watch = Watch::new(data.join("server.log"));
        watch.said().working = working;
        Self { watch: Some(watch), ..Self::default() }
    }

    /// How many sessions work, as the server this app started says: none of one that was joined, which goes on.
    pub fn working(&self) -> u64 {
        self.watch.as_ref().map_or(0, |watch| watch.working())
    }

    /// The user's settings, as the server writes them.
    pub fn settings_file(&self) -> Option<PathBuf> {
        self.watch.as_ref().map(|watch| watch.log.with_file_name("settings.json"))
    }

    /// The link of the server started or joined, once it listens.
    pub fn link(&self) -> Option<Link> {
        self.watch.as_ref().and_then(|watch| watch.said().link.clone())
    }
}

impl Place for Server {
    fn overlay(app: &Atrium, _: &mut Cx<Atrium>) -> Option<El> {
        let watch = app.server.watch.as_ref().filter(|_| app.server.broken)?;
        let (title, details) = if words::language() == "fr" { ("Atrium n’a pas pu démarrer", "Le détail est dans") } else { ("Atrium could not start", "The details are in") };
        let details = format!("{details} {}", watch.log.display());
        let colors = &app.look.theme.colors;
        Some(
            col()
                .key("server-broken")
                .role("alertdialog")
                .label(format!("{title}. {details}"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .modal_trap()
                .fill(colors.floor)
                .px(48.0)
                .py(48.0)
                .gap(12.0)
                .child(text(title).font(type_::TITLE).color(colors.text))
                .child(text(details).font(type_::BODY).color(colors.text).wrap()),
        )
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        let Some(watch) = app.server.watch.clone() else { return false };
        if let Some(waker) = &app.waker {
            let _ = watch.waker.set(waker.clone());
        }
        let (asks, broken) = {
            let mut said = watch.said();
            (std::mem::take(&mut said.asks), said.broken)
        };
        for ask in asks {
            match ask {
                Ask::Notify { title, body, session_id } => notify::show(app, &title, &body, &session_id, tx),
                // only when asked from the page, and with a version to restart on
                Ask::Restart if matches!(update::status(app), Some(update::Status::Ready(_))) => update::install(app, tx),
                Ask::Restart => {}
                Ask::Check => update::check(app),
            }
        }
        // whoever looked, this window or a page: the server's pages say the same
        let told = update::told(app);
        if told != app.server.told {
            if let Some(update) = &told {
                watch.tell(update);
            }
            app.server.told = told;
        }
        std::mem::replace(&mut app.server.broken, broken) != broken
    }
}

/// What the app reads of the settings by itself, with or without a server: null where they cannot be read, and each
/// then holds its default.
pub fn read_settings(file: &Path) -> Value {
    std::fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

/// Seals and opens the values of the keys vault: `desktop::keys`, a stand-in in the tests.
#[derive(Clone, Copy)]
struct Cipher {
    seal: fn(&str) -> Option<Vec<u8>>,
    open: fn(&[u8]) -> Option<String>,
    /// none: no vault, and the keys stay in the server's memory
    storage: fn() -> Option<&'static str>,
}

/// A server of the repository asks nothing of the system's keys, as one started by `npm start`.
const NO_KEYS: Cipher = Cipher { seal: |_| None, open: |_| None, storage: || None };

/// How the server is run.
#[derive(Clone)]
struct Plan {
    node: PathBuf,
    port_mjs: PathBuf,
    entry: PathBuf,
    port: u16,
    /// the server's data folder: its secret, its log
    data: PathBuf,
    /// where it starts
    home: PathBuf,
    vault: PathBuf,
    /// the laid out app, not a server named by the variables
    own: bool,
    /// variables on top of the app's own
    env: Vec<(&'static str, OsString)>,
    /// false: the app's own variables are not passed on (the tests)
    inherit: bool,
    steady: Duration,
    patience: Duration,
    /// how long a joined server is watched: one that goes meanwhile was closing
    closing: Duration,
    cipher: Cipher,
    /// the program and its macOS bundle: the Keychain gives the key to the signed program whatever files are beside it,
    /// so the bundle is checked before each server is started. None for a server of the repository and a debug build
    #[cfg(target_os = "macos")]
    sealed: Option<(PathBuf, PathBuf)>,
    /// what holds the computer awake: the system's own, a stand-in in the tests
    take: awake::Take,
    /// an app opened from the Dock gets a bare PATH: the login shell is asked for its own
    login_path: bool,
}

enum How {
    Pair,
    Run(Box<Plan>),
}

fn how(var: impl Fn(&str) -> Option<OsString>, exe: &Path, home: &Path) -> Result<How, String> {
    let var = |name| var(name).filter(|value| !value.is_empty());
    if var("ATRIUM_PAIR").is_some() {
        return Ok(How::Pair);
    }
    let port = var("PORT").and_then(|port| port.to_str()?.parse().ok()).filter(|port| *port != 0).unwrap_or(PORT);
    let office = var("OFFICE_DIR").map(PathBuf::from);
    // as the server reads it (server/config.ts), which starts in the home folder
    let data = office.as_deref().map_or_else(|| home.join(".open-space"), |folder| home.join(folder.strip_prefix("~").unwrap_or(folder)));
    let plan = |node: PathBuf, port_mjs: PathBuf, entry: PathBuf, vault: PathBuf, own: bool| Plan {
        node,
        port_mjs,
        entry,
        port,
        data: data.clone(),
        home: home.to_owned(),
        vault,
        own,
        env: vec![],
        inherit: true,
        steady: STEADY,
        patience: PATIENCE,
        closing: CLOSING,
        cipher: if own { Cipher { seal: keys::seal, open: keys::open, storage: keys::storage } } else { NO_KEYS },
        take: awake::system,
        login_path: own && cfg!(target_os = "macos"),
        // a debug build is run from the sources and signs no bundle
        #[cfg(target_os = "macos")]
        sealed: exe.ancestors().nth(3).filter(|_| own && !cfg!(debug_assertions)).map(|bundle| (exe.to_owned(), bundle.to_owned())),
    };
    // a server of the repository, to try the app's way of running it: never on the everyday data
    if let Some(entry) = var("ATRIUM_SERVER") {
        if office.is_none() || port == PORT {
            return Err(format!("ATRIUM_SERVER runs a throwaway server: set OFFICE_DIR, and a PORT other than {PORT}"));
        }
        let node = var("ATRIUM_NODE").map_or_else(|| "node".into(), PathBuf::from);
        let port_mjs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../package/port.mjs");
        let entry = std::path::absolute(entry).map_err(|why| why.to_string())?;
        return Ok(How::Run(Box::new(plan(node, port_mjs, entry, data.join("keys-vault.json"), false))));
    }
    let beside = if cfg!(target_os = "macos") { exe.ancestors().nth(2).map(|contents| contents.join("Resources")) } else { exe.parent().map(|folder| folder.join("resources")) };
    let Some(resources) = beside.filter(|resources| resources.join("app/server/index.js").is_file()) else { return Ok(How::Pair) };
    // the Electron app's own folder, so that the keys saved there are still found
    let app_data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
    } else {
        var("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from)
    };
    let node = resources.join(if cfg!(windows) { "node.exe" } else { "node" });
    Ok(How::Run(Box::new(plan(node, resources.join("port.mjs"), resources.join("app/server/index.js"), app_data.join("open-space/keys-vault.json"), true))))
}

/// A file as Node's `--import` wants it: an address, where a space, a # or a % of a folder's name is written out.
fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy();
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() };
    let mut url = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/._-~:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

/// The PATH of the user's login shell, where claude, git and the MCP servers are found.
fn login_path() -> Option<String> {
    const MARK: &str = "__OPEN_SPACE_PATH__";
    let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
    let script = format!("printf '{MARK}%s{MARK}' \"$PATH\"");
    let mut child = Command::new(shell).args(["-ilc", &script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (said, hear) = channel();
    std::thread::spawn(move || {
        let mut all = vec![];
        let _ = out.read_to_end(&mut all);
        let _ = said.send(all);
    });
    let all = hear.recv_timeout(SHELL_PATIENCE);
    let _ = child.kill();
    let _ = child.wait();
    String::from_utf8(all.ok()?).ok()?.split(MARK).nth(1).filter(|path| !path.is_empty()).map(str::to_owned)
}

impl Plan {
    /// This plan, with no keys where the bundle is no longer what was signed.
    fn vetted(&self, note: impl FnOnce(&str)) -> Plan {
        #[cfg(target_os = "macos")]
        if let Some((program, bundle)) = &self.sealed
            && let Err(why) = update::signed_alike(program, bundle)
        {
            note(&format!("the saved keys stay closed, this Atrium is not as it was signed: {why}"));
            return Plan { cipher: NO_KEYS, ..self.clone() };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = note;
        self.clone()
    }

    fn command(&self, path: Option<&str>) -> Command {
        let mut command = Command::new(&self.node);
        // a signal would open Node's debugger on the program that holds the keys
        command.arg("--disable-sigusr1").arg("--import").arg(file_url(&self.port_mjs)).arg(&self.entry);
        if !self.inherit {
            command.env_clear();
        }
        let storage = (self.cipher.storage)();
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        command.env("OPEN_SPACE_APP", "stdio");
        command.env("OPEN_SPACE_VAULT", storage.map_or_else(Default::default, |_| self.vault.as_os_str()));
        command.env("OPEN_SPACE_VAULT_STORAGE", storage.unwrap_or_default());
        if let Some(path) = path {
            command.env("PATH", path);
        }
        if self.own {
            command.env_remove("NODE_OPTIONS");
        }
        if self.home.is_dir() {
            command.current_dir(&self.home);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
        let log = open_log(&self.data).map_or_else(|_| Stdio::null(), Stdio::from);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log);
        command
    }
}

fn answers(port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_secs(1)).is_ok()
}

fn open_log(data: &Path) -> std::io::Result<std::fs::File> {
    let mut folder = std::fs::DirBuilder::new();
    let mut file = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    }
    folder.recursive(true).create(data)?;
    file.create(true).append(true).open(data.join("server.log"))
}

/// What the server asks of the window.
#[derive(Debug, PartialEq)]
enum Ask {
    Notify { title: String, body: String, session_id: String },
    Restart,
    Check,
}

#[derive(Default)]
struct Said {
    link: Option<Link>,
    /// it cannot start, or takes so long that it is said
    broken: bool,
    asks: Vec<Ask>,
    /// how many sessions work, as the server that runs says
    working: u64,
    /// whether that keeps the computer awake
    awake: bool,
    /// the last word of the updater, for a server that starts
    update: Option<String>,
    /// the server this app started, while it runs
    pid: Option<u32>,
}

/// The thread that runs the server, and what it was said.
struct Watch {
    log: PathBuf,
    said: Mutex<Said>,
    /// the way to the server that runs, with its process number
    stdin: Mutex<Option<(u32, ChildStdin)>>,
    waker: OnceLock<Waker>,
    stopping: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Watch {
    fn new(log: PathBuf) -> Arc<Self> {
        Arc::new(Self { log, said: Mutex::default(), stdin: Mutex::default(), waker: OnceLock::new(), stopping: AtomicBool::new(false), thread: Mutex::default() })
    }

    /// Joins or starts the server on a thread of its own; its link comes on the channel.
    fn start(plan: Plan) -> (Arc<Self>, Receiver<Link>) {
        let watch = Self::new(plan.data.join("server.log"));
        let (give, link) = channel();
        let running = watch.clone();
        let thread = std::thread::spawn(move || {
            if let Err(why) = running.run(&plan, &give) {
                running.note(&why);
                running.change(|said| said.broken = true);
            }
        });
        *lock(&watch.thread) = Some(thread);
        (watch, link)
    }

    fn run(self: &Arc<Self>, plan: &Plan, give: &Sender<Link>) -> Result<(), String> {
        if answers(plan.port) {
            self.join(plan, give)?;
            // not ours to stop; but one that was closing leaves the port, and the window then has nobody
            if !self.left(plan.port, plan.closing) {
                return Ok(());
            }
            self.note("the server that was joined has gone: one is started");
        }
        let path = if plan.login_path { login_path() } else { None };
        // held on this thread, which lasts as long as the servers it watches
        let mut awake = awake::Awake::new(plan.take);
        while !self.stopping.load(Ordering::SeqCst) {
            let started = Instant::now();
            // checked at each start: files can be changed while the app runs
            let plan_now = plan.vetted(|why| self.note(why));
            let mut child = plan_now.command(path.as_deref()).spawn().map_err(|why| format!("the server could not be started: {why}"))?;
            let pid = child.id();
            *lock(&self.stdin) = child.stdin.take().map(|stdin| (pid, stdin));
            // asked to stop while it was being started
            if self.stopping.load(Ordering::SeqCst) {
                lock(&self.stdin).take();
            }
            self.change(|said| said.pid = Some(pid));
            let ready = Arc::new(AtomicBool::new(false));
            if let Some(stdout) = child.stdout.take() {
                let (watch, give, ready, cipher) = (self.clone(), give.clone(), ready.clone(), plan_now.cipher);
                std::thread::spawn(move || {
                    for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                        watch.hear(pid, &line, cipher, &give, &ready);
                    }
                });
            }
            let status = self.wait(&mut child, started + plan.patience, &ready, &mut awake);
            lock(&self.stdin).take();
            // gone with all its sessions
            self.change(|said| (said.pid, said.working, said.awake) = (None, 0, false));
            awake.hold(false);
            if self.stopping.load(Ordering::SeqCst) {
                break;
            }
            let status = status.map_or_else(|why| why.to_string(), |status| status.to_string());
            if started.elapsed() < plan.steady {
                return Err(format!("the server stopped as soon as it started ({status}): it is not started again"));
            }
            // the window connects again by itself
            self.note(&format!("the server stopped ({status})"));
        }
        Ok(())
    }

    /// An Atrium started with `npm start`: the same data folder, so the same secret.
    fn join(&self, plan: &Plan, give: &Sender<Link>) -> Result<(), String> {
        let secret =
            std::fs::read_to_string(plan.data.join("secret")).map_err(|why| format!("port {} is taken, and the secret of an Atrium there cannot be read: {why}", plan.port))?;
        let link = Link::own(&format!("http://127.0.0.1:{}/pair?secret={}", plan.port, secret.trim()))?.checked()?;
        self.change(|said| said.link = Some(link.clone()));
        let _ = give.send(link);
        Ok(())
    }

    /// Watches the port for `long`: true once nothing answers there, unless a stop was asked.
    fn left(&self, port: u16, long: Duration) -> bool {
        let until = Instant::now() + long;
        while Instant::now() < until && !self.stopping.load(Ordering::SeqCst) {
            if !answers(port) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        false
    }

    /// Until the server has gone. A stop that takes too long kills it.
    fn wait(&self, child: &mut Child, patience: Instant, ready: &AtomicBool, awake: &mut awake::Awake) -> std::io::Result<ExitStatus> {
        let (mut stopped_at, mut told) = (None, false);
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            let asked = self.said().awake;
            awake.hold(asked);
            if self.stopping.load(Ordering::SeqCst) {
                if stopped_at.get_or_insert_with(Instant::now).elapsed() > GRACE {
                    child.kill()?;
                }
            } else if !told && !ready.load(Ordering::SeqCst) && Instant::now() > patience {
                told = true;
                self.note("the server has not said it is ready yet");
                self.change(|said| said.broken = !ready.load(Ordering::SeqCst));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// One line of the server's stdout. What is not a message is left alone, its words never printed.
    fn hear(&self, pid: u32, line: &[u8], cipher: Cipher, give: &Sender<Link>, ready: &AtomicBool) {
        let Ok(message) = serde_json::from_slice::<Value>(line) else { return };
        let words = |name: &str| message[name].as_str().unwrap_or_default().to_owned();
        match message["t"].as_str() {
            Some("ready") => {
                let Ok(link) = Link::own(&words("link")) else { return };
                ready.store(true, Ordering::SeqCst);
                self.change(|said| (said.link, said.broken) = (Some(link.clone()), false));
                // taken once: the window keeps it, a server started again has the same
                let _ = give.send(link);
                let update = self.said().update.clone();
                if let Some(update) = update {
                    self.write(pid, &update);
                }
            }
            Some("notify") => {
                let ask = Ask::Notify { title: words("title"), body: words("body"), session_id: words("sessionId") };
                self.change(|said| said.asks.push(ask));
            }
            // what the server says once it has gone is not of the one that runs
            Some("host") => {
                let (working, awake) = (message["working"].as_u64().unwrap_or(0), message["awake"].as_bool().unwrap_or(false));
                self.change(|said| {
                    if said.pid == Some(pid) {
                        (said.working, said.awake) = (working, awake);
                    }
                });
            }
            Some("restart") => self.change(|said| said.asks.push(Ask::Restart)),
            Some("check") => self.change(|said| said.asks.push(Ask::Check)),
            Some("seal") => {
                let sealed = message["text"].as_str().and_then(|clear| (cipher.seal)(clear)).map(|bytes| BASE64.encode(bytes));
                self.write(pid, &json!({ "t": "sealed", "id": message["id"], "sealed": sealed }).to_string());
            }
            Some("open") => {
                let texts: Vec<Option<String>> =
                    message["sealed"].as_array().into_iter().flatten().map(|sealed| BASE64.decode(sealed.as_str()?).ok().and_then(|bytes| (cipher.open)(&bytes))).collect();
                self.write(pid, &json!({ "t": "opened", "id": message["id"], "texts": texts }).to_string());
            }
            _ => {}
        }
    }

    /// To the server `pid` only: an answer for one that has gone means nothing to the next.
    fn write(&self, pid: u32, line: &str) {
        if let Some((running, stdin)) = lock(&self.stdin).as_mut()
            && *running == pid
        {
            // a server that has gone is seen by `wait`
            let _ = writeln!(stdin, "{line}");
        }
    }

    /// Where the app is with a new version, for the server's pages; said again to a server that starts later.
    fn tell(&self, update: &Value) {
        let line = json!({ "t": "update", "update": update }).to_string();
        self.said().update = Some(line.clone());
        let pid = lock(&self.stdin).as_ref().map(|(pid, _)| *pid);
        if let Some(pid) = pid {
            self.write(pid, &line);
        }
    }

    /// Closes the server's stdin, which stops it in order, and waits for it.
    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        lock(&self.stdin).take();
        let thread = lock(&self.thread).take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    fn working(&self) -> u64 {
        self.said().working
    }

    fn said(&self) -> MutexGuard<'_, Said> {
        lock(&self.said)
    }

    #[cfg(test)]
    fn pid(&self) -> Option<u32> {
        self.said().pid
    }

    #[cfg(test)]
    fn broken(&self) -> bool {
        self.said().broken
    }

    /// Writes down what was said, and wakes the window.
    fn change(&self, write: impl FnOnce(&mut Said)) {
        write(&mut self.said());
        if let Some(waker) = self.waker.get() {
            waker();
        }
    }

    /// A line of the app in the server's log.
    fn note(&self, words: &str) {
        if let Some(Ok(mut log)) = self.log.parent().map(open_log) {
            let _ = writeln!(log, "  !  {words}");
        }
    }
}

/// Against today's server (Node and `npm ci` done), on a throwaway folder, free ports and a made up agent.
#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Read;
    use std::net::TcpListener;
    use std::process::Command;
    use std::sync::LazyLock;
    #[cfg(unix)]
    use std::sync::atomic::AtomicUsize;

    use atrium_core::net::link::{News, Outbox};
    use atrium_core::protocol::Message;
    use futures::channel::mpsc::UnboundedReceiver;
    use serde_json::json;

    use super::*;
    use crate::testing::{Window, nowhere};

    static REPOSITORY: LazyLock<PathBuf> = LazyLock::new(|| real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")));
    static NODE: LazyLock<PathBuf> = LazyLock::new(|| {
        let said = Command::new("node").args(["-p", "process.execPath"]).output().expect("Node, to run the server");
        PathBuf::from(String::from_utf8(said.stdout).unwrap().trim())
    });

    /// The path as Node takes it: on Windows `canonicalize` writes `\\?\`, which Node cannot open.
    fn real(path: &Path) -> PathBuf {
        if cfg!(windows) { std::path::absolute(path).unwrap() } else { path.canonicalize().unwrap() }
    }

    /// A folder of its own, removed with the server it was for.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("atrium-server-{}-{name}", std::process::id()));
            for folder in ["home", "tmp", "office", "root"] {
                std::fs::create_dir_all(path.join(folder)).unwrap();
            }
            Self(real(&path))
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.0.join("office/server.log")).unwrap_or_default()
        }

        fn secret(&self) -> String {
            std::fs::read_to_string(self.0.join("office/secret")).unwrap().trim().to_owned()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    fn reverse(bytes: &[u8]) -> Vec<u8> {
        bytes.iter().rev().copied().collect()
    }

    /// A stand-in for the system's keys: enough to see that what is written is not what was given.
    const CIPHER: Cipher = Cipher { seal: |clear| Some(reverse(clear.as_bytes())), open: |sealed| String::from_utf8(reverse(sealed)).ok(), storage: || Some("keychain") };

    /// The variables of a server that reads nothing of the person who runs the tests.
    fn variables(folder: &Folder, port: u16) -> HashMap<&'static str, OsString> {
        let path = std::env::join_paths([NODE.parent().unwrap(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        HashMap::from([
            ("PATH", path),
            ("HOME", folder.0.join("home").into()),
            ("USERPROFILE", folder.0.join("home").into()),
            ("TMPDIR", folder.0.join("tmp").into()),
            ("SystemRoot", std::env::var_os("SystemRoot").unwrap_or_default()),
            ("PORT", port.to_string().into()),
            ("OFFICE_HOOKS_PORT", free_port().to_string().into()),
            ("OFFICE_MODS_PORT", free_port().to_string().into()),
            ("OFFICE_DIR", folder.0.join("office").into()),
            ("OFFICE_ROOTS", folder.0.join("root").into()),
            ("CLAUDE_BIN", REPOSITORY.join("scripts/bench/fake-claude.ts").into()),
        ])
    }

    fn plan(folder: &Folder) -> Plan {
        let port = free_port();
        Plan {
            node: NODE.clone(),
            port_mjs: REPOSITORY.join("native/package/port.mjs"),
            entry: REPOSITORY.join("server/index.ts"),
            port,
            data: folder.0.join("office"),
            home: folder.0.join("home"),
            vault: folder.0.join("office/keys-vault.json"),
            own: false,
            env: variables(folder, port).into_iter().collect(),
            inherit: false,
            steady: STEADY,
            patience: PATIENCE,
            closing: CLOSING,
            cipher: CIPHER,
            take: || None,
            login_path: false,
            #[cfg(target_os = "macos")]
            sealed: None,
        }
    }

    /// A made up server: `script` speaks through the channel as `app-port.ts` does.
    fn made_up(folder: &Folder, script: &str) -> Plan {
        let entry = folder.0.join("made-up.mjs");
        std::fs::write(&entry, format!("const port = process.parentPort;\n{script}\n")).unwrap();
        Plan { entry, ..plan(folder) }
    }

    fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(value) = ready() {
                return value;
            }
            assert!(Instant::now() < deadline, "waited too long for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The window's connection to the server, once it is up.
    struct Connection {
        outbox: Outbox,
        news: UnboundedReceiver<News>,
    }

    impl Connection {
        fn to(give: Receiver<Link>) -> Self {
            let (outbox, news) = atrium_core::net::link::start_when(move || give.recv().ok());
            let mut window = Self { outbox, news };
            window.hears("hello", |news| matches!(news, News::Message(message) if matches!(**message, Message::Hello { .. })));
            window
        }

        fn hears(&mut self, what: &str, mut wanted: impl FnMut(&News) -> bool) -> News {
            until(what, || std::iter::from_fn(|| self.news.try_recv().ok()).find(|news| wanted(news)))
        }

        fn hears_text(&mut self, part: &str) -> String {
            match self.hears(part, |news| matches!(news, News::Other(text) if text.contains(part))) {
                News::Other(text) => text,
                _ => unreachable!(),
            }
        }

        fn says(&self, message: serde_json::Value) {
            assert!(self.outbox.send(&message), "not connected");
        }
    }

    fn asked(watch: &Watch, what: &str, wanted: impl Fn(&Ask) -> bool) -> Ask {
        until(what, || {
            let mut said = watch.said();
            let at = said.asks.iter().position(&wanted)?;
            Some(said.asks.remove(at))
        })
    }

    #[test]
    fn it_is_ready_heard_and_stopped_in_order_and_the_link_is_in_no_log() {
        let folder = Folder::new("ready");
        let plan = plan(&folder);
        let port = plan.port;
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        assert!(!watch.broken());
        drop(window);
        watch.stop();
        assert!(!answers(port), "still there after the stop");
        let log = folder.log();
        assert!(log.contains("/pair?secret=…"), "the server's own lines are kept: {log}");
        assert!(!log.contains(&folder.secret()), "{log}");
        assert!(!log.contains("the server stopped"), "a stop that was asked is not a failure: {log}");
    }

    #[test]
    fn its_keys_are_sealed_and_opened_by_the_app_and_are_in_no_log() {
        static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let folder = Folder::new("keys");
        let cipher = Cipher {
            open: |sealed| {
                let clear = (CIPHER.open)(sealed)?;
                OPENED.lock().unwrap().push(clear.clone());
                Some(clear)
            },
            ..CIPHER
        };
        let vault = folder.0.join("office/keys-vault.json");
        let (watch, give) = Watch::start(Plan { cipher, ..plan(&folder) });
        let window = Connection::to(give);
        window.says(json!({ "t": "saveKey", "name": "MADE_UP_TOKEN", "value": "made-up-value-0123", "scope": { "kind": "all" } }));
        // base64 of the value reversed: what the stand-in seals
        let sealed = BASE64.encode(reverse(b"made-up-value-0123"));
        let written = until("the sealed key", || std::fs::read_to_string(&vault).ok().filter(|text| text.contains(&sealed)));
        assert!(!written.contains("made-up-value-0123"), "{written}");
        watch.stop();

        let (watch, give) = Watch::start(Plan { cipher, ..plan(&folder) });
        let window = Connection::to(give);
        until("the key opened", || OPENED.lock().unwrap().iter().any(|clear| clear == "made-up-value-0123").then_some(()));
        drop(window);
        watch.stop();
        let log = folder.log();
        assert!(!log.contains("made-up-value-0123") && !log.contains(&sealed), "{log}");
    }

    #[test]
    fn where_the_system_keeps_no_key_the_server_is_given_no_vault() {
        let folder = Folder::new("novault");
        let plan = made_up(&folder, "console.log(`vault[${process.env.OPEN_SPACE_VAULT}][${process.env.OPEN_SPACE_VAULT_STORAGE}]`);");
        let (watch, _give) = Watch::start(Plan { cipher: NO_KEYS, ..plan });
        until("the line", || folder.log().contains("vault[][]").then_some(()));
        watch.stop();
    }

    #[test]
    fn a_finished_session_is_notified_and_its_restart_and_check_reach_the_app() {
        let folder = Folder::new("notify");
        let (watch, give) = Watch::start(plan(&folder));
        let mut window = Connection::to(give);

        window.says(json!({ "t": "checkApp" }));
        asked(&watch, "the check", |ask| matches!(ask, Ask::Check));

        watch.tell(&json!({ "state": "ready", "version": "9.9.9" }));
        assert!(window.hears_text("appUpdate").contains("9.9.9"));
        window.says(json!({ "t": "restartApp" }));
        asked(&watch, "the restart", |ask| matches!(ask, Ask::Restart));

        window.says(json!({ "t": "create", "options": { "cwd": folder.0.join("root"), "text": "hello" } }));
        let notified = asked(&watch, "the notification", |ask| matches!(ask, Ask::Notify { .. }));
        assert!(matches!(notified, Ask::Notify { title, session_id, .. } if !title.is_empty() && !session_id.is_empty()));
        watch.stop();
    }

    #[cfg(unix)]
    fn kill(pid: u32) {
        assert!(Command::new("kill").args(["-9", &pid.to_string()]).status().unwrap().success());
    }

    #[cfg(unix)]
    #[test]
    fn killed_it_comes_back_and_the_window_with_it() {
        let folder = Folder::new("killed");
        let (watch, give) = Watch::start(Plan { steady: Duration::from_millis(100), ..plan(&folder) });
        let mut window = Connection::to(give);
        watch.tell(&json!({ "state": "ready", "version": "9.9.9" }));
        let first = watch.pid().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        kill(first);
        window.hears("the loss", |news| matches!(news, News::Gone));
        window.hears("hello again", |news| matches!(news, News::Message(message) if matches!(**message, Message::Hello { .. })));
        assert_ne!(watch.pid().unwrap(), first);
        // the new one was told of the version ready: only then does it ask for the restart
        window.says(json!({ "t": "restartApp" }));
        asked(&watch, "the restart", |ask| matches!(ask, Ask::Restart));
        watch.stop();
        assert!(folder.log().contains("the server stopped"));
    }

    #[cfg(unix)]
    #[test]
    fn killed_at_once_it_says_so_and_does_not_loop() {
        let folder = Folder::new("atonce");
        let plan = plan(&folder);
        let port = plan.port;
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        kill(watch.pid().unwrap());
        until("the failure", || watch.broken().then_some(()));
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(watch.pid(), None);
        assert!(!answers(port));
        drop(window);
    }

    #[test]
    fn a_server_that_cannot_start_says_so() {
        let folder = Folder::new("nostart");
        for plan in [Plan { entry: folder.0.join("not-there.js"), ..plan(&folder) }, Plan { node: folder.0.join("no-node"), ..plan(&folder) }] {
            let (watch, give) = Watch::start(plan);
            until("the failure", || watch.broken().then_some(()));
            assert!(give.recv().is_err(), "no link for a server that is not there");
        }
        assert!(folder.log().contains("not-there.js"));
    }

    #[test]
    fn a_server_that_never_says_it_is_ready_is_said_and_taken_back_once_it_is() {
        let folder = Folder::new("slow");
        let slow = "setTimeout(() => port.postMessage({ t: 'ready', link: 'http://127.0.0.1:9/pair?secret=made-up' }), 1500);";
        let (watch, give) = Watch::start(Plan { patience: Duration::from_millis(300), ..made_up(&folder, slow) });
        until("the word", || watch.broken().then_some(()));
        give.recv_timeout(Duration::from_secs(30)).expect("the link, later");
        assert!(!watch.broken());
        watch.stop();
    }

    #[test]
    fn a_line_of_the_log_that_looks_like_a_message_is_not_taken_for_one() {
        let folder = Folder::new("lookalike");
        let script = r#"
            console.log('{"t":"restart"}');
            console.info('{"t":"check"}');
            process.stdout.write('{"t":"notify","title":"no","body":"","sessionId":""}\n');
            console.error('  Pairing: http://127.0.0.1:9/pair?secret=made-up-secret');
            port.postMessage({ t: 'notify', title: 'yes', body: 'two\nlines', sessionId: 's1' });
        "#;
        let (watch, _give) = Watch::start(made_up(&folder, script));
        let notified = asked(&watch, "the message", |_| true);
        assert!(matches!(notified, Ask::Notify { title, body, .. } if title == "yes" && body == "two\nlines"));
        until("the lines", || folder.log().contains("secret=…").then_some(()));
        assert!(watch.said().asks.is_empty());
        let log = folder.log();
        assert!(log.contains(r#"{"t":"restart"}"#) && log.contains(r#""title":"no""#) && !log.contains("made-up-secret"), "{log}");
        watch.stop();
    }

    /// The paths of an app can hold a space, a # or a %, which mean something in the address Node imports from.
    #[test]
    fn a_folder_with_signs_in_its_name_still_starts() {
        let folder = Folder::new("signs");
        let signs = folder.0.join("My Apps #1 100%");
        std::fs::create_dir(&signs).unwrap();
        std::fs::copy(REPOSITORY.join("native/package/port.mjs"), signs.join("port.mjs")).unwrap();
        let plan = made_up(&folder, "port.postMessage({ t: 'restart' });");
        let (watch, _give) = Watch::start(Plan { port_mjs: signs.join("port.mjs"), ..plan });
        asked(&watch, "the message", |_| true);
        watch.stop();
    }

    /// A server a test started itself: not left behind when the test fails.
    struct Owned(Child);

    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn a_server_already_there_is_joined_and_left_running() {
        let folder = Folder::new("joined");
        let plan = plan(&folder);
        let port = plan.port;
        let mut by_hand = Owned(Command::new(&plan.node).arg(&plan.entry).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("the server started by hand", || answers(port).then_some(()));
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        assert_eq!(watch.pid(), None, "nothing was started");
        drop(window);
        watch.stop();
        assert!(answers(port) && by_hand.0.try_wait().unwrap().is_none());
    }

    /// The app was killed and opened again at once: the server it left still answers, and is about to go.
    #[test]
    fn a_server_that_was_closing_as_it_was_joined_is_replaced() {
        let folder = Folder::new("closing");
        let plan = plan(&folder);
        let port = plan.port;
        let mut old = Owned(Command::new(&plan.node).arg(&plan.entry).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("the old server", || answers(port).then_some(()));
        let (watch, give) = Watch::start(plan);
        let mut window = Connection::to(give);
        old.0.kill().unwrap();
        old.0.wait().unwrap();
        until("a server of its own", || watch.pid());
        window.hears("the loss", |news| matches!(news, News::Gone));
        window.hears("hello again", |news| matches!(news, News::Message(message) if matches!(**message, Message::Hello { .. })));
        assert!(!watch.broken());
        watch.stop();
        assert!(!answers(port), "what it started, it stops");
    }

    /// Whoever stops a server they have run for a while may start it again: the port is left to them.
    #[test]
    fn a_server_joined_for_long_is_left_to_whoever_runs_it() {
        let folder = Folder::new("theirs");
        let plan = Plan { closing: Duration::from_millis(300), ..plan(&folder) };
        let port = plan.port;
        let mut theirs = Owned(Command::new(&plan.node).arg(&plan.entry).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("the server", || answers(port).then_some(()));
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        std::thread::sleep(Duration::from_millis(600));
        theirs.0.kill().unwrap();
        theirs.0.wait().unwrap();
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(watch.pid(), None);
        assert!(!answers(port) && !watch.broken());
        drop(window);
        watch.stop();
    }

    #[test]
    fn something_else_on_the_port_is_not_taken_for_the_server() {
        let folder = Folder::new("other");
        std::fs::write(folder.0.join("office/secret"), "made-up-secret-that-is-long-enough-000000000\n").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 2048]);
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        });
        let (watch, give) = Watch::start(Plan { port, ..plan(&folder) });
        until("the failure", || watch.broken().then_some(()));
        assert!(give.recv().is_err());
    }

    /// An app that was killed says nothing more: its end of the channel closes, and the server goes.
    #[test]
    fn once_the_app_is_gone_no_server_is_left() {
        let folder = Folder::new("gone");
        // the second one waits for an answer of the app before it listens to anything else
        let stuck = made_up(&folder, "setInterval(() => {}, 1000); await new Promise(() => port.postMessage({ t: 'seal', id: 0, text: 'x' }));");
        for plan in [plan(&folder), stuck] {
            let mut child = Owned(plan.command(None).stdout(Stdio::piped()).spawn().unwrap());
            drop(child.0.stdout.take());
            drop(child.0.stdin.take());
            until("the server gone", || child.0.try_wait().unwrap());
            assert!(!answers(plan.port));
        }
    }

    #[cfg(unix)]
    static HELD: AtomicUsize = AtomicUsize::new(0);

    #[cfg(unix)]
    struct Held;

    #[cfg(unix)]
    impl Drop for Held {
        fn drop(&mut self) {
            HELD.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_computer_is_held_awake_while_the_server_says_so_and_let_go_with_it() {
        let folder = Folder::new("awake");
        // says back what the app tells it: the test speaks as the server through it
        let obeys = "port.on('message', ({ data }) => { if (data.t === 'update') port.postMessage(data.update); else if (data.t === 'shutdown') process.exit(0); });
            port.postMessage({ t: 'ready', link: 'http://127.0.0.1:9/pair?secret=made-up' });";
        let take: awake::Take = || {
            HELD.fetch_add(1, Ordering::SeqCst);
            Some(Box::new(Held))
        };
        let (watch, give) = Watch::start(Plan { take, steady: Duration::from_millis(100), ..made_up(&folder, obeys) });
        give.recv_timeout(Duration::from_secs(30)).expect("ready");
        let host = |working: u64, awake: bool| watch.tell(&json!({ "t": "host", "working": working, "awake": awake }));
        let now = |working: u64, held: usize| {
            until(&format!("{working} working, {held} held"), || (watch.working() == working && HELD.load(Ordering::SeqCst) == held).then_some(()));
        };
        host(1, true);
        now(1, 1);
        host(2, true);
        now(2, 1);
        // the preference off: they work, and the computer may sleep
        host(2, false);
        now(2, 0);
        host(1, true);
        now(1, 1);
        // said to the next server too, as any update: nothing for this one to hold
        watch.tell(&json!({ "t": "nothing" }));
        let first = watch.pid().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        kill(first);
        now(0, 0);
        until("the next server", || watch.pid().filter(|pid| *pid != first));
        host(1, true);
        now(1, 1);
        watch.stop();
        assert_eq!((watch.working(), HELD.load(Ordering::SeqCst)), (0, 0));
    }

    #[test]
    fn what_starts_the_server_is_read_from_the_variables_and_the_app() {
        let home = Path::new("/home/ada");
        let how = |given: &[(&str, &str)], exe: &Path| {
            let given: HashMap<&str, &str> = given.iter().copied().collect();
            super::how(|name| given.get(name).map(OsString::from), exe, home)
        };
        let nowhere = Path::new("/nowhere/atrium-rune");
        // nothing says so: the window is for a test server, as before
        assert!(matches!(how(&[], nowhere), Ok(How::Pair)));
        assert!(matches!(how(&[("ATRIUM_PAIR", "x"), ("ATRIUM_SERVER", "server/index.ts")], nowhere), Ok(How::Pair)));
        for given in [&[("ATRIUM_SERVER", "s.ts")][..], &[("ATRIUM_SERVER", "s.ts"), ("PORT", "5000")], &[("ATRIUM_SERVER", "s.ts"), ("OFFICE_DIR", "/x")]] {
            assert!(how(given, nowhere).is_err(), "{given:?} could be the everyday Atrium");
        }
        let Ok(How::Run(plan)) = how(&[("ATRIUM_SERVER", "s.ts"), ("PORT", "5000"), ("OFFICE_DIR", "~/made-up")], nowhere) else { panic!("run") };
        assert_eq!((plan.port, plan.data.clone(), plan.own), (5000, home.join("made-up"), false));
        // the server starts in the home folder: what was named from here is still found there
        assert_eq!(plan.entry, std::path::absolute("s.ts").unwrap());
        let Ok(How::Run(relative)) = how(&[("ATRIUM_SERVER", "s.ts"), ("PORT", "5000"), ("OFFICE_DIR", "data")], nowhere) else { panic!("run") };
        assert_eq!(relative.data, home.join("data"), "as the server reads it");
        assert_eq!(plan.vault, home.join("made-up/keys-vault.json"), "never the installed app's keys");
        assert_eq!((plan.cipher.storage)(), None, "a throwaway server asks nothing of the system's keys");

        let folder = Folder::new("laid");
        let exe = if cfg!(target_os = "macos") { folder.0.join("Contents/MacOS/Atrium") } else { folder.0.join("atrium-rune") };
        let resources = if cfg!(target_os = "macos") { folder.0.join("Contents/Resources") } else { folder.0.join("resources") };
        std::fs::create_dir_all(resources.join("app/server")).unwrap();
        std::fs::write(resources.join("app/server/index.js"), "").unwrap();
        let Ok(How::Run(plan)) = how(&[], &exe) else { panic!("the app") };
        assert_eq!((plan.port, plan.data.clone(), plan.own), (4848, home.join(".open-space"), true));
        assert_eq!((plan.port_mjs.clone(), plan.entry.clone()), (resources.join("port.mjs"), resources.join("app/server/index.js")));
        assert!(plan.vault.ends_with("open-space/keys-vault.json"), "{:?}", plan.vault);
        // as the Electron app, which lets nothing into the program that holds the keys
        let command = plan.command(None);
        assert!(command.get_envs().any(|(name, value)| name == "NODE_OPTIONS" && value.is_none()));
    }

    /// The signed program must not open the keys for files put beside it: a copy of the app with another server, another
    /// `node`, or the program alone inside another bundle.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_that_is_not_the_one_signed_gets_no_keys() {
        let folder = Folder::new("sealed");
        let app = folder.0.join("Atrium.app");
        let server = app.join("Contents/Resources/app/server/index.js");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Atrium")).unwrap();
        std::fs::write(&server, "one").unwrap();
        let info = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>io.example.sealed</string><key>CFBundleExecutable</key><string>Atrium</string></dict></plist>\n";
        std::fs::write(app.join("Contents/Info.plist"), info).unwrap();
        let signed = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&app).status().unwrap();
        assert!(signed.success());
        let held = Plan { sealed: Some((app.join("Contents/MacOS/Atrium"), app.clone())), ..plan(&folder) };
        assert!((held.vetted(|_| {}).cipher.storage)().is_some(), "as it was signed");
        std::fs::write(&server, "another").unwrap();
        let mut said = vec![];
        let tampered = held.vetted(|why| said.push(why.to_owned()));
        assert_eq!((tampered.cipher.storage)(), None);
        assert!((tampered.cipher.open)(b"x").is_none());
        assert_eq!(said.len(), 1, "it is written in the log: {said:?}");
    }

    #[test]
    fn a_server_that_does_not_start_covers_the_window_with_where_to_look() {
        let mut window = Window::new(nowhere().0);
        let watch = Watch::new(PathBuf::from("/made-up/server.log"));
        window.rt.update({
            let watch = watch.clone();
            move |app, _| app.server.watch = Some(watch)
        });
        window.frame();
        assert!(window.names("alert-dialog").is_empty());
        watch.change(|said| said.broken = true);
        window.frame();
        let names = window.names("alert-dialog");
        assert_eq!(names.len(), 1);
        assert!(names[0].contains("/made-up/server.log"), "{names:?}");
        watch.change(|said| said.broken = false);
        window.frame();
        assert!(window.names("alert-dialog").is_empty());
    }

    #[test]
    fn what_the_updater_says_reaches_the_server_even_unasked() {
        let mut window = Window::new(nowhere().0);
        let watch = Watch::new(PathBuf::from("/made-up/server.log"));
        window.rt.update({
            let watch = watch.clone();
            move |app, _| app.server.watch = Some(watch)
        });
        window.frame();
        assert_eq!(watch.said().update, None);
        // looked from the window's own settings, not from a page
        window.rt.update(|app, _| update::check(app));
        window.frame();
        assert!(watch.said().update.as_deref().is_some_and(|line| line.contains("failed")));
    }

    #[test]
    fn a_check_for_updates_is_answered_and_a_restart_with_nothing_ready_does_nothing() {
        let mut window = Window::new(nowhere().0);
        let watch = Watch::new(PathBuf::from("/made-up/server.log"));
        window.rt.update({
            let watch = watch.clone();
            move |app, _| app.server.watch = Some(watch)
        });
        watch.change(|said| said.asks.extend([Ask::Restart, Ask::Check]));
        window.frame();
        assert!(watch.said().asks.is_empty());
        assert!(watch.said().update.as_deref().is_some_and(|line| line.contains("failed")));
    }
}
