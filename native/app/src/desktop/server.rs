//! The server the window speaks to: joined when one already listens on the port, else started and watched.
//!
//! The app starts `snowkite-server`, laid beside the program (in `Contents/Resources` on macOS, in `resources` elsewhere)
//! with what it looks for beside itself (scripts/server.ts, `layBeside`). They speak one JSON message a line
//! (server/common/src/keys/app_port.rs): the server on its stdout, the app on its stdin. The app asks it to stop with a message,
//! as Windows has no SIGTERM, and a stdin that closes stops it too, so that none stays behind an app that was killed.
//! What the server prints goes to `server.log` in the data folder. A message may hold a key: none is ever printed.

#[cfg(windows)]
#[allow(dead_code)]
#[path = "../../../../server/common/src/base/peer.rs"]
mod peer;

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

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::channel::mpsc::UnboundedReceiver;
use rune::{Cx, El, Tx, Waker, col, text};
use serde_json::{Value, json};
use snowkite_core::net::link::{self, Link, News, Outbox, Trouble};
use snowkite_core::rules::app_preferences::AppPreferences;
use snowkite_core::rules::paths::expand_home_path;
use snowkite_core::words;

use crate::desktop::{awake, keys, notify, signature, update, wsl};
use crate::kit::{Button, Dialog, Tone};
use crate::screens::notices;
use crate::theme::{Theme, sizes as type_};
use crate::{Place, Snowkite};

/// A server that stops sooner than this after it started is broken: it is not started again.
const STEADY: Duration = Duration::from_secs(10);
/// A server that has not said it is ready after this long is said on screen; it is still waited for.
const PATIENCE: Duration = Duration::from_secs(60);
/// What the server has to stop when asked, past the 10 s it gives itself: it is ended then.
const GRACE: Duration = Duration::from_secs(15);
/// How long a joined server is watched. One that was closing is gone by then: its own shutdown gives up after 10 s.
const CLOSING: Duration = Duration::from_secs(15);
/// How long Windows has to reach a server that listens in WSL.
const REACHED: Duration = Duration::from_secs(10);
/// How long the login shell has to say its PATH.
const SHELL_PATIENCE: Duration = Duration::from_secs(5);
/// The port of the server, when `PORT` names none (server/common/src/base/config.rs).
const PORT: u16 = 4848;

/// The one this program runs, for those that have no `Snowkite` at hand.
static RUNNING: OnceLock<Arc<Watch>> = OnceLock::new();

#[derive(Default)]
pub struct Server {
    /// none when the window was given the link of a server (`SNOWKITE_PAIR`)
    watch: Option<Arc<Watch>>,
    /// the cover is shown
    broken: bool,
    installing: bool,
    /// the word that a server was given no key is shown
    refused: bool,
    /// the last word of the updater passed on
    told: Option<Value>,
    /// the settings of a server in WSL kept on this side
    kept: Option<Value>,
}

/// What `connect` gives the window.
pub struct Connected {
    pub server: Server,
    pub outbox: Outbox,
    pub news: UnboundedReceiver<News>,
    /// none yet when the server is still starting: `Server::link` has it once it listens
    pub link: Option<Link>,
    pub wsl: wsl::Wsl,
}

/// Connects to the server of `SNOWKITE_PAIR`; in the app, joins the one already on the port or starts one. It does not
/// wait for it: the window opens at once.
pub fn connect() -> Result<Connected, String> {
    let exe = std::env::current_exe().map_err(|why| why.to_string())?;
    let home = std::env::home_dir().ok_or("no home folder")?;
    match how(|name| std::env::var_os(name), &exe, &home)? {
        How::Pair => {
            let link = Link::pair()?;
            let (outbox, news) = link::start(link.clone());
            Ok(Connected { server: Server::default(), outbox, news, link: Some(link), wsl: wsl::Wsl::default() })
        }
        How::Run(plan) => {
            let plan = match if wsl::follows_choice() { placed(*plan, wsl::chosen(), wsl::distributions) } else { Ok(*plan) } {
                Ok(plan) => plan,
                Err(distributions) => {
                    let (give, link) = channel();
                    let (outbox, news) = link::start_when(link);
                    return Ok(Connected { server: Server::default(), outbox, news, link: None, wsl: wsl::Wsl::first(distributions, give) });
                }
            };
            if plan.wsl.is_some() {
                words::server_is_in_wsl();
            }
            let (watch, give) = Watch::start(plan);
            let (outbox, news) = link::start_when(give);
            let watch = RUNNING.get_or_init(|| watch).clone();
            Ok(Connected { server: Server { watch: Some(watch), ..Server::default() }, outbox, news, link: None, wsl: wsl::Wsl::default() })
        }
    }
}

/// The plan for the place chosen. Err: the distributions to choose from, for somebody who never had Snowkite on Windows.
fn placed(plan: Plan, chosen: Option<Option<String>>, distributions: impl FnOnce() -> Vec<String>) -> Result<Plan, Vec<String>> {
    match chosen {
        Some(Some(distribution)) => Ok(in_wsl(plan, distribution.into())),
        None if !plan.data.join("settings.json").exists() => Some(distributions()).filter(|found| !found.is_empty()).map_or(Ok(plan), Err),
        _ => Ok(plan),
    }
}

/// Whether this app joined or started a server, rather than being given one.
pub fn runs_its_own() -> bool {
    RUNNING.get().is_some()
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

    #[cfg(test)]
    pub(crate) fn break_down(&self) {
        self.watch.as_ref().unwrap().change(|said| said.broken = true);
    }

    /// How many sessions work, as the server this app started says: none of one that was joined, which goes on.
    pub fn working(&self) -> u64 {
        self.watch.as_ref().map_or(0, |watch| watch.working())
    }

    /// The user's settings, as the server writes them.
    pub fn settings_file(&self) -> Option<PathBuf> {
        self.watch.as_ref().map(|watch| watch.log.with_file_name("settings.json"))
    }

    pub fn wsl(&self) -> Option<String> {
        self.watch.as_ref()?.said().wsl.clone()
    }

    /// A folder picked on this computer, as the server names it.
    pub fn folder(&self, picked: PathBuf) -> PathBuf {
        self.watch.as_ref().and_then(|watch| watch.folder(picked.to_str()?)).map_or(picked, PathBuf::from)
    }

    /// Whether a folder typed is there. Windows cannot look at those of WSL: the server in it says so itself.
    pub fn may_have(&self, folder: &str) -> bool {
        let home = std::env::home_dir().unwrap_or_default();
        self.watch.as_ref().is_some_and(|watch| watch.said().wsl.is_some()) || Path::new(&expand_home_path(folder, &home.to_string_lossy())).is_dir()
    }

    /// The link of the server started or joined, once it listens.
    pub fn link(&self) -> Option<Link> {
        self.watch.as_ref().and_then(|watch| watch.said().link.clone())
    }
}

pub fn folder_there(typed: &str) -> String {
    RUNNING.get().and_then(|watch| watch.folder(typed)).unwrap_or_else(|| typed.to_owned())
}

pub(crate) fn cover(key: &'static str, title: &str, details: &str, theme: &Theme) -> El {
    let colors = &theme.colors;
    crate::keys::modal_drawn();
    col()
        .key(key)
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
        .child(text(details).font(type_::BODY).color(colors.text).wrap())
}

impl Place for Server {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let watch = app.server.watch.as_ref()?;
        let french = words::language() == "fr";
        let theme = &app.look.theme;
        if app.server.broken {
            // drawn after them, the cover would hide the question that holds the restart back
            if app.background.is_asking() || notices::asks_restart(app) {
                return None;
            }
            let (title, details) = if french { ("Snowkite n’a pas pu démarrer", "Le détail est dans") } else { ("Snowkite could not start", "The details are in") };
            let details = match watch.said().stranger {
                Some(port) if french => format!(
                    "Un autre programme occupe le port {port} et n’a pas prouvé qu’il est ton Snowkite : rien de secret ne lui a été envoyé. Si un ancien Snowkite tourne encore, quitte-le, puis rouvre l’app. Sinon, redémarre l’ordinateur. Le détail est dans {}",
                    watch.log.display()
                ),
                Some(port) => format!(
                    "Another program is using port {port} and did not prove it is your Snowkite, so nothing secret was sent to it. If an older Snowkite is still running, quit it, then open the app again. Otherwise, restart the computer. The details are in {}",
                    watch.log.display()
                ),
                None => format!("{details} {}", watch.log.display()),
            };
            let leave = app.server.wsl().filter(|_| wsl::can_choose()).map(|_| {
                Button::new("server-windows", wsl::in_windows()).tone(Tone::Primary).on_press(|app: &mut Snowkite, tx: &mut Tx| wsl::choose(app, None, tx)).build(theme).autofocus()
            });
            return Some(cover("server-broken", title, &details, theme).children(leave));
        }
        if app.server.installing {
            let (title, details) = if french {
                ("Installation du serveur dans WSL", "Snowkite télécharge le serveur de sa version. Cela n’arrive qu’au premier lancement et après une mise à jour.")
            } else {
                ("Installing the server in WSL", "Snowkite is downloading the server of its version. This only happens at the first launch and after an update.")
            };
            return Some(cover("server-installing", title, details, theme));
        }
        if !app.server.refused {
            return None;
        }
        let (title, detail, ok) = if french {
            (
                "Snowkite n’a pas donné tes clés enregistrées à son serveur",
                "Le serveur de l’app n’est pas celui avec lequel Snowkite a été signé. Tes clés sont gardées. Quitte Snowkite et rouvre-le ; si le message revient, télécharge de nouveau Snowkite.",
                "Compris",
            )
        } else {
            (
                "Snowkite did not hand your saved keys to its server",
                "The server inside the app is not the one Snowkite was signed with. Your keys are kept. Quit Snowkite and open it again; if this comes back, download Snowkite again.",
                "OK",
            )
        };
        let dismiss = |app: &mut Snowkite, _: &mut Tx| app.server.refused = false;
        let ok = Button::new("keys-refused-ok", ok).tone(Tone::Primary).on_press(dismiss).build(theme).autofocus();
        let detail = text(detail).font(type_::BODY).color(theme.colors.text).wrap();
        Some(Dialog::new("keys-refused", title).child(detail).actions([ok]).on_close(dismiss).build(theme, cx.window_size()))
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let Some(watch) = app.server.watch.clone() else { return false };
        if let Some(waker) = &app.waker {
            let _ = watch.waker.set(waker.clone());
        }
        let (asks, broken, installing) = {
            let mut said = watch.said();
            (std::mem::take(&mut said.asks), said.broken, said.installing)
        };
        let refused = app.server.refused;
        for ask in asks {
            match ask {
                Ask::Notify { title, body, session_id } => notify::show(app, &title, &body, &session_id, tx),
                // only when asked from the page, and with a version to restart on
                Ask::Restart if matches!(update::status(app), Some(update::Status::Ready(_))) => update::install(app, tx),
                Ask::Restart => {}
                Ask::Check => update::check(app),
                Ask::Refused => app.server.refused = true,
            }
        }
        if watch.said().wsl.is_some()
            && let Some(preferences) = app.state.store.preferences()
        {
            let AppPreferences { auto_update, confirm_quit, .. } = AppPreferences::of(preferences);
            let kept = Some(json!({ "autoUpdate": auto_update, "confirmQuit": confirm_quit }));
            // read at the next launch, before that server answers
            if app.server.kept != kept && std::fs::write(watch.log.with_file_name("settings.json"), kept.as_ref().map(Value::to_string).unwrap_or_default()).is_ok() {
                app.server.kept = kept;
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
        let turned = std::mem::replace(&mut app.server.installing, installing) != installing;
        std::mem::replace(&mut app.server.broken, broken) != broken || turned || app.server.refused != refused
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

/// Asks the server to stop: Windows has no SIGTERM.
const SHUTDOWN: &str = r#"{"t":"shutdown"}"#;

/// Where docs/guide/server.md installs it: for a build that has no version.
const SERVER_IN_WSL: &str = "~/snowkite/current/snowkite-server";

const PLACES: &str = r#"echo
data=${OFFICE_DIR:-~/.open-space}; case $data in "~"*) data=$HOME${data#"~"};; esac
own=~/.local/share/snowkite
case $(uname -m) in aarch64) chip=arm64;; *) chip=x64;; esac
name=snowkite-server-$version-linux-$chip
"#;

/// Only what the app put there is ever removed. In parentheses: `exit` in a login shell runs `.bash_logout`, whose failure counts.
const INSTALL: &str = r#"(set -eo pipefail
[ ! -x "$own/$name/snowkite-server" ] || exit 0
mkdir -p "$own"; rm -rf "$own"/part.*; part=$(mktemp -d "$own/part.XXXXXX"); trap 'rm -rf "$part"' EXIT
curl -q -fsSL --proto =https --proto-redir =https --connect-timeout 30 --speed-limit 1 --speed-time 60 "$releases/download/v$version/$name.tar.gz" | tar -xzf - -C "$part" || {
    ls "$own"/snowkite-server-*/snowkite-server > /dev/null; echo kept; exit 0
}
rm -rf "$own"/snowkite-server-*; mv "$part/$name" "$own/$name")"#;

/// The PATH is the user's own shell's, for nvm; `setsid`, as an interactive shell stops when not in front of its terminal.
const RUN: &str = r#"said=$(mktemp)
setsid -w timeout -k 1 5 "${SHELL:-/bin/bash}" -ilc 'printf "\n__OPEN_SPACE_PATH__%s\n" "$PATH"' < /dev/null > "$said" 2> /dev/null
path=$(sed -n '/^__OPEN_SPACE_PATH__/{s///p;q}' "$said"); rm -f "$said"
export PATH="${path:-$PATH}" OPEN_SPACE_APP=stdio OPEN_SPACE_VAULT="$data/keys-vault.json"
exec "$server""#;

/// The server's program, beside the app's.
const SERVER: &str = if cfg!(windows) { "snowkite-server.exe" } else { "snowkite-server" };

/// How the server is run.
#[derive(Clone)]
struct Plan {
    program: PathBuf,
    /// none for the server: the tests run made up ones with Node
    args: Vec<OsString>,
    port: u16,
    /// the server's data folder: its secret, its log
    data: PathBuf,
    /// where it starts
    home: PathBuf,
    vault: PathBuf,
    /// variables on top of the app's own
    env: Vec<(&'static str, OsString)>,
    /// false: the app's own variables are not passed on (the tests)
    inherit: bool,
    steady: Duration,
    patience: Duration,
    /// what a server asked to stop has, before it is ended
    grace: Duration,
    /// how long a joined server is watched: one that goes meanwhile was closing
    closing: Duration,
    cipher: Cipher,
    /// the macOS bundle the program is sealed in: the Keychain gives the key to the signed app whatever runs beside it, so
    /// the server that runs is checked before a value of the vault is opened for it. None for a server of the repository,
    /// a debug build and the other systems
    sealed: Option<PathBuf>,
    /// what holds the computer awake: the system's own, a stand-in in the tests
    take: awake::Take,
    /// an app opened from the Dock gets a bare PATH: the login shell is asked for its own
    login_path: bool,
    link: fn(&str) -> Result<Link, String>,
    /// the server runs inside WSL: `program` and `args` then run a script there
    wsl: Option<Wsl>,
}

#[derive(Clone)]
struct Wsl {
    distribution: String,
    /// none in a build of the sources, which installs nothing
    version: Option<&'static str>,
}

enum How {
    Pair,
    Run(Box<Plan>),
}

fn how(var: impl Fn(&str) -> Option<OsString>, exe: &Path, home: &Path) -> Result<How, String> {
    let var = |name| var(name).filter(|value| !value.is_empty());
    if var("SNOWKITE_PAIR").is_some() {
        return Ok(How::Pair);
    }
    let port = var("PORT").and_then(|port| port.to_str()?.parse().ok()).filter(|port| *port != 0).unwrap_or(PORT);
    let office = var("OFFICE_DIR").map(PathBuf::from);
    // as the server reads it (server/common/src/base/config.rs), which starts in the home folder
    let data = office.as_deref().map_or_else(|| home.join(".open-space"), |folder| home.join(folder.strip_prefix("~").unwrap_or(folder)));
    // `own`: the laid out app, not a server named by the variables
    let plan = |program: PathBuf, vault: PathBuf, own: bool| Plan {
        program,
        args: vec![],
        port,
        data: data.clone(),
        home: home.to_owned(),
        vault,
        env: vec![],
        inherit: true,
        steady: STEADY,
        patience: PATIENCE,
        grace: GRACE,
        closing: CLOSING,
        cipher: if own { Cipher { seal: keys::seal, open: keys::open, storage: keys::storage } } else { NO_KEYS },
        take: awake::system,
        login_path: own && cfg!(target_os = "macos"),
        // a debug build is run from the sources and signs no bundle
        sealed: exe.ancestors().nth(3).filter(|_| cfg!(target_os = "macos") && own && !cfg!(debug_assertions)).map(Path::to_owned),
        link: Link::own,
        wsl: None,
    };
    // a server of the repository, to try the app's way of running it: never on the everyday data
    if let Some(entry) = var("SNOWKITE_SERVER") {
        if office.is_none() || port == PORT {
            return Err(format!("SNOWKITE_SERVER runs a throwaway server: set OFFICE_DIR, and a PORT other than {PORT}"));
        }
        let program = std::path::absolute(entry).map_err(|why| why.to_string())?;
        return Ok(How::Run(Box::new(plan(program, data.join("keys-vault.json"), false))));
    }
    if let Some(distribution) = var(wsl::VARIABLE).filter(|_| cfg!(windows)) {
        return Ok(How::Run(Box::new(in_wsl(plan(PathBuf::new(), PathBuf::new(), false), distribution))));
    }
    let beside = if cfg!(target_os = "macos") { exe.ancestors().nth(2).map(|contents| contents.join("Resources")) } else { exe.parent().map(|folder| folder.join("resources")) };
    let Some(program) = beside.map(|resources| resources.join(SERVER)).filter(|program| program.is_file()) else { return Ok(How::Pair) };
    // the Electron app's own folder, so that the keys saved there are still found
    let app_data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA").map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
    } else {
        var("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from)
    };
    Ok(How::Run(Box::new(plan(program, app_data.join("open-space/keys-vault.json"), true))))
}

/// The vault is a file of WSL; what seals it is the Windows account, as for a server of Windows.
fn in_wsl(plan: Plan, distribution: OsString) -> Plan {
    let args = ["--cd", "~", "--exec", "/bin/bash", "-lc"].map(OsString::from);
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    Plan {
        program: system.join(r"System32\wsl.exe"),
        wsl: Some(Wsl { distribution: distribution.to_string_lossy().into_owned(), version: option_env!("SNOWKITE_VERSION") }),
        cipher: Cipher { seal: keys::seal, open: keys::open, storage: keys::storage },
        args: ["-d".into(), distribution].into_iter().chain(args).collect(),
        data: plan.home.join(".open-space").join("wsl"),
        // wsl.exe writes its own errors in UTF-16 otherwise
        env: vec![("WSL_UTF8", "1".into())],
        link: |link| Link::relayed(link, holder),
        ..plan
    }
}

/// `\\wsl.localhost\Ubuntu\home\ada` is `/home/ada` there, and `C:\code` is `/mnt/c/code`, `mounts` being `/mnt`.
fn folder_in_wsl(picked: &str, distribution: &str, mounts: &str) -> Option<String> {
    let picked = picked.replace('\\', "/");
    if let Some(share) = ["//wsl.localhost/", "//wsl$/"].iter().find_map(|start| picked.strip_prefix(start)) {
        let (name, folder) = share.split_once('/').unwrap_or((share, ""));
        return name.eq_ignore_ascii_case(distribution).then(|| format!("/{folder}"));
    }
    let (drive, folder) = picked.split_once(":/").filter(|(drive, _)| drive.len() == 1)?;
    Some(format!("{mounts}/{}/{folder}", drive.to_ascii_lowercase()))
}

#[cfg(windows)]
fn holder(theirs: SocketAddr, own: SocketAddr) -> Option<bool> {
    peer::holder(theirs, own)
}

#[cfg(not(windows))]
fn holder(_: SocketAddr, _: SocketAddr) -> Option<bool> {
    Some(false)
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
    fn command(&self, path: Option<&str>) -> Command {
        let storage = (self.cipher.storage)();
        let mut command = self.wsl.as_ref().map_or_else(|| self.program(), |wsl| self.script(wsl, &self.server_in(wsl, storage)));
        command.env("OPEN_SPACE_APP", "stdio");
        command.env("OPEN_SPACE_VAULT", storage.map_or_else(Default::default, |_| self.vault.as_os_str()));
        command.env("OPEN_SPACE_VAULT_STORAGE", storage.unwrap_or_default());
        if let Some(path) = path {
            command.env("PATH", path);
        }
        command.stdin(Stdio::piped());
        command
    }

    fn program(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        if !self.inherit {
            command.env_clear();
        }
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        if self.home.is_dir() {
            command.current_dir(&self.home);
        }
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
        let log = open_log(&self.data).map_or_else(|_| Stdio::null(), Stdio::from);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(log);
        command
    }

    fn script(&self, wsl: &Wsl, script: &str) -> Command {
        let mut command = self.program();
        let script = format!("version={}\n{PLACES}{script}", wsl.version.unwrap_or_default());
        // in base64: wsl.exe reads the quotes and the backslashes of its line in its own way
        command.arg(format!(". <(echo {} | base64 -d)", BASE64.encode(script)));
        command
    }

    fn server_in(&self, wsl: &Wsl, storage: Option<&str>) -> String {
        let server = if wsl.version.is_some() { r#"$(ls "$own"/snowkite-server-*/snowkite-server | tail -n 1)"# } else { SERVER_IN_WSL };
        format!("server={server}\nexport PORT={} OPEN_SPACE_VAULT_STORAGE={}\n{RUN}", self.port, storage.unwrap_or_default())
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
    Notify {
        title: String,
        body: String,
        session_id: String,
    },
    Restart,
    Check,
    /// a server was given no value of the vault: said once
    Refused,
}

#[derive(Default)]
struct Said {
    link: Option<Link>,
    /// it cannot start, or takes so long that it is said
    broken: bool,
    installing: bool,
    stranger: Option<u16>,
    asks: Vec<Ask>,
    /// the refusal of the keys was said to the user
    refused_told: bool,
    /// how many sessions work, as the server that runs says
    working: u64,
    /// whether that keeps the computer awake
    awake: bool,
    /// the last word of the updater, for a server that starts
    update: Option<String>,
    /// the server this app started, while it runs
    pid: Option<u32>,
    wsl: Option<String>,
    /// where that one has the disks of Windows, when not in /mnt
    mounts: Option<String>,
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
        watch.said().wsl = plan.wsl.as_ref().map(|wsl| wsl.distribution.clone());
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
        if let Some(wsl) = &plan.wsl {
            let drive = self.answer(plan, wsl, r"wslpath -u 'C:\'");
            self.said().mounts = drive.and_then(|drive| drive.trim_end_matches('/').strip_suffix("/c").map(str::to_owned));
        }
        if answers(plan.port) {
            let joined = self.join(plan, give).inspect_err(|_| self.change(|said| said.stranger = Some(plan.port)))?;
            // not ours to stop; but one that was closing leaves the port, and the window then has nobody
            if joined && !self.left(plan.port, plan.closing) {
                return Ok(());
            }
            self.note("the server that was on the port has gone: one is started");
        }
        if let Some((wsl, version)) = plan.wsl.as_ref().and_then(|wsl| Some((wsl, wsl.version?))) {
            let install = format!("releases={}\n{INSTALL}", update::RELEASES);
            self.change(|said| said.installing = true);
            let installed = self.answer(plan, wsl, &install);
            self.change(|said| said.installing = false);
            if installed.as_deref() == Some("kept") {
                self.note(&format!("the server {version} could not be downloaded in WSL: the one before runs until the next launch"));
            }
            if installed.is_none() && !self.stopping.load(Ordering::SeqCst) {
                return Err(format!("the server {version} could not be installed in WSL: {} must be a distribution of `wsl -l`, with curl and access to GitHub", wsl.distribution));
            }
        }
        let path = if plan.login_path { login_path() } else { None };
        // held on this thread, which lasts as long as the servers it watches
        let mut awake = awake::Awake::new(plan.take);
        while !self.stopping.load(Ordering::SeqCst) {
            let started = Instant::now();
            let mut child = plan.command(path.as_deref()).spawn().map_err(|why| format!("the server could not be started: {why}"))?;
            let pid = child.id();
            *lock(&self.stdin) = child.stdin.take().map(|stdin| (pid, stdin));
            // asked to stop while it was being started
            if self.stopping.load(Ordering::SeqCst) {
                self.write(pid, SHUTDOWN);
            }
            self.change(|said| said.pid = Some(pid));
            let ready = Arc::new(AtomicBool::new(false));
            if let Some(stdout) = child.stdout.take() {
                let (watch, give, ready, run) = (self.clone(), give.clone(), ready.clone(), plan.clone());
                let sealed = plan.sealed.clone().map(|bundle| (bundle, plan.program.clone()));
                std::thread::spawn(move || {
                    // looked at once for each server, the first time it asks for a value
                    let mut vouched = None;
                    let mut may = || *vouched.get_or_insert_with(|| watch.vouches(sealed.as_ref(), pid));
                    for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                        watch.hear(pid, &line, &run, &mut may, &give, &ready);
                    }
                });
            }
            let status = self.wait(&mut child, started + plan.patience, plan.grace, &ready, &mut awake);
            lock(&self.stdin).take();
            // gone with all its sessions
            self.change(|said| (said.pid, said.working, said.awake) = (None, 0, false));
            awake.hold(false);
            if self.stopping.load(Ordering::SeqCst) {
                break;
            }
            let status = status.map_or_else(|why| why.to_string(), |status| status.to_string());
            if started.elapsed() < plan.steady {
                if plan.wsl.as_ref().is_some_and(|wsl| wsl.version.is_none()) {
                    self.note(&format!("in WSL, the distribution must be one of `wsl -l`, with the server at {SERVER_IN_WSL}"));
                }
                return Err(format!("the server stopped as soon as it started ({status}): it is not started again"));
            }
            // the window connects again by itself
            self.note(&format!("the server stopped ({status})"));
        }
        Ok(())
    }

    /// What a script says in WSL on its last line; none when it fails, or once the app stops.
    fn answer(&self, plan: &Plan, wsl: &Wsl, script: &str) -> Option<String> {
        let mut child = plan.script(wsl, script).spawn().ok()?;
        let mut out = child.stdout.take()?;
        let reading = std::thread::spawn(move || {
            let mut all = String::new();
            out.read_to_string(&mut all).map(|_| all)
        });
        let status = loop {
            if self.stopping.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            match child.try_wait().ok()? {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let all = reading.join().ok()?.ok().filter(|_| status.success())?;
        Some(all.trim_end().lines().last().unwrap_or_default().trim().to_owned())
    }

    /// A folder of this computer as the server in WSL names it; none for one it names as it is.
    fn folder(&self, folder: &str) -> Option<String> {
        let said = self.said();
        folder_in_wsl(folder, said.wsl.as_deref()?, said.mounts.as_deref().unwrap_or("/mnt"))
    }

    fn join(&self, plan: &Plan, give: &Sender<Link>) -> Result<bool, String> {
        let read = |name: &str| match &plan.wsl {
            Some(wsl) => self.answer(plan, wsl, &format!(r#"cat "$data/{name}""#)).ok_or_else(|| std::io::ErrorKind::NotFound.into()),
            None => std::fs::read_to_string(plan.data.join(name)).map(|text| text.trim().to_owned()),
        };
        let own = |secret: &str| (plan.link)(&format!("http://127.0.0.1:{}/pair?secret={secret}", plan.port));
        let unreadable = |why: std::io::Error| format!("port {} is taken, and the secret of a Snowkite there cannot be read: {why}", plan.port);
        let sealed = || read("secret.sealed").ok().and_then(|text| BASE64.decode(text).ok()).and_then(|bytes| (plan.cipher.open)(&bytes));
        let in_file = read("secret").map_err(unreadable).and_then(|secret| own(&secret));
        let links = match (in_file, sealed().and_then(|secret| own(&secret).ok())) {
            // it may be the one of the other place, WSL or Windows, that is closing
            (Err(why), None) => return if self.left(plan.port, plan.closing) { Ok(false) } else { Err(why) },
            (in_file, sealed) => in_file.ok().into_iter().chain(sealed).collect::<Vec<_>>(),
        };
        let until = Instant::now() + plan.closing;
        loop {
            let mut stranger = true;
            for link in &links {
                match link.cookie() {
                    Ok(_) => {
                        self.change(|said| said.link = Some(link.clone()));
                        let _ = give.send(link.clone());
                        return Ok(true);
                    }
                    Err(Trouble::Refused(why)) => return Err(why),
                    Err(Trouble::Stranger) => {}
                    Err(Trouble::Unreachable) => stranger = false,
                }
            }
            if self.stopping.load(Ordering::SeqCst) || !answers(plan.port) {
                return Ok(false);
            }
            if Instant::now() > until {
                if plan.wsl.is_some() {
                    self.note("in WSL, a server older than this app cannot prove itself: update the one that runs there, or stop it and the app starts its own");
                }
                let what = if stranger { "did not prove it is this user's Snowkite" } else { "does not answer" };
                return Err(format!("the program on port {} {what}: the secret was not sent to it", plan.port));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The relay of WSL opens the port of Windows a moment after the server listens.
    fn reached(&self, port: u16) -> bool {
        let until = Instant::now() + REACHED;
        while Instant::now() < until && !self.stopping.load(Ordering::SeqCst) {
            if answers(port) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.stopping.load(Ordering::SeqCst)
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
    fn wait(&self, child: &mut Child, patience: Instant, grace: Duration, ready: &AtomicBool, awake: &mut awake::Awake) -> std::io::Result<ExitStatus> {
        let (mut stopped_at, mut told) = (None, false);
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            let asked = self.said().awake;
            awake.hold(asked);
            if self.stopping.load(Ordering::SeqCst) {
                if stopped_at.get_or_insert_with(Instant::now).elapsed() > grace {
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
    fn hear(&self, pid: u32, line: &[u8], plan: &Plan, may: &mut impl FnMut() -> bool, give: &Sender<Link>, ready: &AtomicBool) {
        let Ok(message) = serde_json::from_slice::<Value>(line) else { return };
        let words = |name: &str| message[name].as_str().unwrap_or_default().to_owned();
        match message["t"].as_str() {
            Some("ready") => {
                let Ok(link) = (plan.link)(&words("link")) else { return };
                ready.store(true, Ordering::SeqCst);
                self.change(|said| (said.link, said.broken) = (Some(link.clone()), false));
                let _ = give.send(link);
                if plan.wsl.is_some() && !self.reached(plan.port) {
                    self.note("Windows does not reach the server in WSL on localhost: in .wslconfig, localhostForwarding must not be false");
                    self.change(|said| said.broken = true);
                }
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
                let sealed = message["text"].as_str().and_then(|clear| (plan.cipher.seal)(clear)).map(|bytes| BASE64.encode(bytes));
                self.write(pid, &json!({ "t": "sealed", "id": message["id"], "sealed": sealed }).to_string());
            }
            Some("open") => {
                let may = may();
                let open = |sealed: &Value| BASE64.decode(sealed.as_str()?).ok().filter(|_| may).and_then(|bytes| (plan.cipher.open)(&bytes));
                let texts: Vec<Option<String>> = message["sealed"].as_array().into_iter().flatten().map(open).collect();
                self.write(pid, &json!({ "t": "opened", "id": message["id"], "texts": texts }).to_string());
            }
            _ => {}
        }
    }

    /// Whether the server `pid` may be handed the values of the vault; the refusal is logged, and said to the user once.
    fn vouches(&self, sealed: Option<&(PathBuf, PathBuf)>, pid: u32) -> bool {
        let may = sealed.is_none_or(|(bundle, program)| signature::sealed_program(bundle, program, pid));
        if !may {
            self.note("the server is not the program this app was signed with: no key of the vault is given to it");
            self.change(|said| {
                if !std::mem::replace(&mut said.refused_told, true) {
                    said.asks.push(Ask::Refused);
                }
            });
        }
        may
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

    /// Asks the server to stop in order and waits for it. Its stdin stays open meanwhile: it may still ask for a seal.
    fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        let pid = lock(&self.stdin).as_ref().map(|(pid, _)| *pid);
        if let Some(pid) = pid {
            self.write(pid, SHUTDOWN);
        }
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

/// Against the server of this repository (built here by cargo; Node and `npm ci` done for its made up agent), on a
/// throwaway folder and free ports.
#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Read;
    use std::net::TcpListener;
    use std::process::Command;
    use std::sync::LazyLock;
    #[cfg(unix)]
    use std::sync::atomic::AtomicUsize;

    use futures::channel::mpsc::UnboundedReceiver;
    use serde_json::json;
    use snowkite_core::net::link::{News, Outbox};
    use snowkite_core::protocol::Message;

    use super::*;
    use crate::testing::{Window, nowhere};

    static REPOSITORY: LazyLock<PathBuf> = LazyLock::new(|| real(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")));
    static NODE: LazyLock<PathBuf> = LazyLock::new(|| {
        let said = Command::new("node").args(["-p", "process.execPath"]).output().expect("Node, to run the made up servers");
        PathBuf::from(String::from_utf8(said.stdout).unwrap().trim())
    });
    static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
        let target = REPOSITORY.join("server/target");
        let built =
            Command::new(env!("CARGO")).args(["build", "--locked", "--manifest-path"]).arg(REPOSITORY.join("server/Cargo.toml")).arg("--target-dir").arg(&target).status().unwrap();
        assert!(built.success(), "the server is not built");
        target.join("debug").join(SERVER)
    });

    /// The path as Node takes it: on Windows `canonicalize` writes `\\?\`, which Node cannot open.
    fn real(path: &Path) -> PathBuf {
        if cfg!(windows) { std::path::absolute(path).unwrap() } else { path.canonicalize().unwrap() }
    }

    /// A folder of its own, removed with the server it was for.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("snowkite-server-{}-{name}", std::process::id()));
            for folder in ["home", "tmp", "office", "root"] {
                std::fs::create_dir_all(path.join(folder)).unwrap();
            }
            Self(real(&path))
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.0.join("office/server.log")).unwrap_or_default()
        }

        fn sealed(&self) -> Option<String> {
            Some(std::fs::read_to_string(self.0.join("office/secret.sealed")).ok()?.trim().to_owned())
        }

        fn secret(&self) -> String {
            (CIPHER.open)(&BASE64.decode(self.sealed().unwrap()).unwrap()).unwrap()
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

    /// The made up agent. Windows runs no script by the node its first line names: there, a folder laid out as npm lays
    /// out Claude Code, whose `claude.cmd` the server runs with node (`contract/stand-in.ts`).
    fn fake_claude(folder: &Folder) -> PathBuf {
        let script = REPOSITORY.join("scripts/bench/fake-claude.ts");
        if !cfg!(windows) {
            return script;
        }
        let npm = folder.0.join("npm");
        let package = npm.join("node_modules/@anthropic-ai/claude-code");
        std::fs::create_dir_all(&package).unwrap();
        let address = format!("file:///{}", script.to_string_lossy().replace('\\', "/"));
        std::fs::write(package.join("cli.js"), format!("import({});\n", serde_json::Value::from(address))).unwrap();
        std::fs::write(npm.join("claude.cmd"), "@node \"%~dp0\\node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*\r\n").unwrap();
        npm.join("claude.cmd")
    }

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
            ("CLAUDE_BIN", fake_claude(folder).into()),
            // no page is built for a test
            ("OFFICE_DIST", REPOSITORY.join("public").into()),
        ])
    }

    fn plan(folder: &Folder) -> Plan {
        let port = free_port();
        Plan {
            program: PROGRAM.clone(),
            args: vec![],
            port,
            data: folder.0.join("office"),
            home: folder.0.join("home"),
            vault: folder.0.join("office/keys-vault.json"),
            env: variables(folder, port).into_iter().collect(),
            inherit: false,
            steady: STEADY,
            patience: PATIENCE,
            grace: GRACE,
            closing: CLOSING,
            cipher: CIPHER,
            take: || None,
            login_path: false,
            sealed: None,
            link: Link::own,
            wsl: None,
        }
    }

    /// A made up server: `script` speaks through the channel as the server does, `port` being its end of it.
    fn made_up(folder: &Folder, script: &str) -> Plan {
        let entry = folder.0.join("made-up.mjs");
        let port = "import { createInterface } from 'node:readline';
            const lines = createInterface({ input: process.stdin });
            const port = {
                postMessage: (message) => process.stdout.write(`${JSON.stringify(message)}\\n`),
                on: (_, listener) => lines.on('line', (line) => listener({ data: JSON.parse(line) })),
            };
            lines.on('close', () => process.exit(0));";
        std::fs::write(&entry, format!("{port}\n{script}\n")).unwrap();
        Plan { program: NODE.clone(), args: vec![entry.into()], ..plan(folder) }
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
            let (outbox, news) = snowkite_core::net::link::start_when(give);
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
        assert!(!log.contains(&folder.secret()) && !log.contains(&folder.sealed().unwrap()), "{log}");
        assert!(!folder.0.join("office/secret").exists(), "sealed: no file holds it in clear");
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
        let plan = made_up(&folder, "console.error(`vault[${process.env.OPEN_SPACE_VAULT}][${process.env.OPEN_SPACE_VAULT_STORAGE}]`);");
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

    #[cfg(windows)]
    fn kill(pid: u32) {
        assert!(Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status().unwrap().success());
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
        for plan in [Plan { program: folder.0.join("no-server"), ..plan(&folder) }, made_up(&folder, "process.exit(3);")] {
            let (watch, give) = Watch::start(plan);
            until("the failure", || watch.broken().then_some(()));
            assert!(give.recv().is_err(), "no link for a server that is not there");
        }
        let log = folder.log();
        assert!(log.contains("could not be started") && log.contains("stopped as soon as it started"), "{log}");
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
    fn what_the_server_prints_is_logged_and_a_line_that_cannot_be_read_is_said_nowhere() {
        let folder = Folder::new("printed");
        let script = "
            process.stdout.write('not a message, made-up-secret\\n7\\nnull\\n');
            console.error('a line of the log');
            port.postMessage({ t: 'notify', title: 'yes', body: 'two\\nlines', sessionId: 's1' });
        ";
        let (watch, _give) = Watch::start(made_up(&folder, script));
        let notified = asked(&watch, "the message", |_| true);
        assert!(matches!(notified, Ask::Notify { title, body, .. } if title == "yes" && body == "two\nlines"));
        until("the line", || folder.log().contains("a line of the log").then_some(()));
        assert!(watch.said().asks.is_empty());
        let log = folder.log();
        assert!(!log.contains("made-up-secret"), "{log}");
        watch.stop();
    }

    /// Windows has no SIGTERM: the server is asked, and can still have a value sealed as it saves.
    #[test]
    fn the_stop_is_asked_with_a_message_and_the_app_still_answers_while_the_server_saves() {
        let folder = Folder::new("inorder");
        let saves = "port.on('message', ({ data }) => {
                if (data.t === 'shutdown') port.postMessage({ t: 'seal', id: 2, text: 'x' });
                else if (data.t === 'sealed') { console.error('saved'); process.exit(0); }
            });
            port.postMessage({ t: 'ready', link: 'http://127.0.0.1:9/pair?secret=made-up' });";
        let (watch, give) = Watch::start(made_up(&folder, saves));
        give.recv_timeout(Duration::from_secs(30)).expect("ready");
        watch.stop();
        assert!(folder.log().contains("saved"), "{}", folder.log());
    }

    #[test]
    fn a_server_that_does_not_stop_when_asked_is_ended() {
        assert_eq!(GRACE, Duration::from_secs(15));
        let folder = Folder::new("stuck");
        // hears nothing, not even the end of its stdin
        let stuck = "lines.removeAllListeners('close'); setInterval(() => {}, 1000); port.postMessage({ t: 'ready', link: 'http://127.0.0.1:9/pair?secret=made-up' });";
        let (watch, give) = Watch::start(Plan { grace: Duration::from_millis(500), ..made_up(&folder, stuck) });
        give.recv_timeout(Duration::from_secs(30)).expect("ready");
        let asked = Instant::now();
        watch.stop();
        assert!(asked.elapsed() >= Duration::from_millis(500) && asked.elapsed() < Duration::from_secs(10), "{:?}", asked.elapsed());
        assert_eq!(watch.pid(), None);
    }

    /// Says back as a notification what the app opened for it.
    const ASKS_A_KEY: &str = "port.on('message', ({ data }) => {
            if (data.t === 'opened') port.postMessage({ t: 'notify', title: JSON.stringify(data.texts), body: '', sessionId: 's' });
        });";

    fn what_is_opened_for(folder: &Folder, sealed: Option<PathBuf>) -> (Arc<Watch>, String) {
        // as CIPHER seals: the value reversed, in base64
        let script = format!("{ASKS_A_KEY}\nport.postMessage({{ t: 'open', id: 1, sealed: ['{}'] }});", BASE64.encode(reverse(b"made-up-value")));
        let (watch, _give) = Watch::start(Plan { sealed, ..made_up(folder, &script) });
        let Ask::Notify { title, .. } = asked(&watch, "the answer", |ask| matches!(ask, Ask::Notify { .. })) else { unreachable!() };
        (watch, title)
    }

    /// A program put in the place of the server: the app's bundle is not what was signed, or the program that runs is
    /// not the file of the app.
    #[test]
    fn a_server_that_is_not_the_one_signed_with_the_app_gets_no_key_and_it_is_said() {
        let folder = Folder::new("refused");
        let (watch, opened) = what_is_opened_for(&folder, Some(folder.0.join("Snowkite.app")));
        assert_eq!(opened, "[null]");
        asked(&watch, "the refusal", |ask| matches!(ask, Ask::Refused));
        watch.stop();
        let log = folder.log();
        assert!(log.contains("no key of the vault is given to it"), "{log}");
        assert!(!log.contains("made-up-value"), "{log}");

        let (watch, opened) = what_is_opened_for(&folder, None);
        assert_eq!(opened, r#"["made-up-value"]"#);
        assert!(!watch.said().asks.iter().any(|ask| matches!(ask, Ask::Refused)));
        watch.stop();
    }

    #[test]
    fn a_refused_server_is_said_on_screen_until_it_is_dismissed() {
        let mut window = Window::new(nowhere().0);
        let watch = Watch::new(PathBuf::from("/made-up/server.log"));
        window.rt.update({
            let watch = watch.clone();
            move |app, _| app.server.watch = Some(watch)
        });
        window.frame();
        watch.change(|said| said.asks.push(Ask::Refused));
        window.frame();
        window.frame();
        let names = window.names("dialog");
        assert!(names.iter().any(|name| name.contains("saved keys") || name.contains("clés enregistrées")), "{names:?}");
        // shown, it changes nothing more: a window that said so at each frame would never rest
        let changed = Arc::new(AtomicBool::new(true));
        let said = changed.clone();
        window.rt.update(move |app, tx| said.store(Server::poll(app, 0.0, tx), Ordering::SeqCst));
        assert!(!changed.load(Ordering::SeqCst));
        window.key(rune::Key::Enter, false);
        assert!(window.names("dialog").is_empty());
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
        let mut by_hand = Owned(Command::new(&plan.program).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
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
        let mut old = Owned(Command::new(&plan.program).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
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
        let mut theirs = Owned(Command::new(&plan.program).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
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
    fn the_secret_of_before_is_kept_sealed_and_a_server_left_by_the_app_is_joined_with_it() {
        let folder = Folder::new("sealed");
        let before = "made-up-secret-of-before-that-is-long-enough-00";
        std::fs::write(folder.0.join("office/secret"), format!("{before}\n")).unwrap();
        let own = plan(&folder);
        let port = own.port;
        let (first, give) = Watch::start(own);
        drop(Connection::to(give));
        assert_eq!(folder.secret(), before);
        assert!(!folder.0.join("office/secret").exists());
        let (second, give) = Watch::start(Plan { port, closing: Duration::from_millis(300), ..plan(&folder) });
        drop(Connection::to(give));
        assert_eq!(second.pid(), None, "the one that runs is joined");
        second.stop();
        first.stop();
    }

    #[test]
    fn a_keychain_that_refuses_at_a_start_loses_nothing_and_the_window_is_let_in() {
        let folder = Folder::new("locked-keychain");
        let (watch, give) = Watch::start(plan(&folder));
        drop(Connection::to(give));
        watch.stop();
        let (secret, sealed) = (folder.secret(), folder.sealed());
        let refusing = Cipher { seal: |_| None, open: |_| None, ..CIPHER };
        let (watch, give) = Watch::start(Plan { cipher: refusing, steady: Duration::from_millis(100), ..plan(&folder) });
        let mut window = Connection::to(give);
        let pid = watch.pid().unwrap();
        kill(pid);
        window.hears("the loss", |news| matches!(news, News::Gone));
        window.hears("hello again", |news| matches!(news, News::Message(message) if matches!(**message, Message::Hello { .. })));
        drop(window);
        watch.stop();
        assert!(folder.sealed() == sealed && !folder.0.join("office/secret").exists());
        let log = folder.log();
        assert!(log.contains("secret.sealed") && !log.contains(&secret), "{log}");
        let (watch, give) = Watch::start(plan(&folder));
        drop(Connection::to(give));
        watch.stop();
        assert_eq!(folder.secret(), secret, "opened again: the same as before");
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

    fn stranger(listener: TcpListener, answer: &'static [u8]) -> Arc<Mutex<String>> {
        let heard = Arc::new(Mutex::new(String::new()));
        let kept = heard.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut bytes = [0; 2048];
                let read = stream.read(&mut bytes).unwrap_or(0);
                kept.lock().unwrap().push_str(&String::from_utf8_lossy(&bytes[..read]));
                let _ = stream.write_all(answer);
            }
        });
        heard
    }

    const MADE_UP_SECRET: &str = "made-up-secret-that-is-long-enough-000000000";
    const PAIRS_ANYONE: &[u8] = b"HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=x\r\nContent-Length: 0\r\n\r\n";

    #[test]
    fn a_stranger_on_the_port_is_never_given_the_secret() {
        let folder = Folder::new("stranger");
        std::fs::write(folder.0.join("office/secret"), MADE_UP_SECRET).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = stranger(listener, PAIRS_ANYONE);
        let (watch, _give) = Watch::start(Plan { port, closing: Duration::from_millis(300), ..plan(&folder) });
        until("a word of the window", || (!heard.lock().unwrap().is_empty()).then_some(()));
        std::thread::sleep(Duration::from_secs(1));
        let heard = heard.lock().unwrap().clone();
        assert!(!heard.contains(MADE_UP_SECRET), "the stranger was given the secret: {heard}");
        until("the word", || watch.broken().then_some(()));
        assert_eq!(watch.said().stranger, Some(port));
        assert!(folder.log().contains("did not prove") && !folder.log().contains(MADE_UP_SECRET), "{}", folder.log());
        watch.stop();
    }

    #[test]
    fn a_program_that_leaves_the_port_while_it_is_asked_is_replaced_by_the_server() {
        let folder = Folder::new("left-the-port");
        std::fs::write(folder.0.join("office/secret"), MADE_UP_SECRET).unwrap();
        let plan = plan(&folder);
        let listener = TcpListener::bind(("127.0.0.1", plan.port)).unwrap();
        let older = std::thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            drop(stream.set_read_timeout(Some(Duration::from_millis(200))));
            let _ = stream.read(&mut [0; 2048]);
            let mut asked = listener.accept().unwrap().0;
            let _ = asked.read(&mut [0; 2048]);
            let _ = asked.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        });
        let (watch, give) = Watch::start(plan);
        drop(Connection::to(give));
        older.join().unwrap();
        assert!(watch.pid().is_some() && !watch.broken());
        watch.stop();
    }

    #[test]
    fn a_stranger_that_takes_the_port_of_a_server_that_went_is_never_given_the_secret() {
        let folder = Folder::new("taken-over");
        let plan = Plan { closing: Duration::from_millis(300), ..plan(&folder) };
        let port = plan.port;
        let mut theirs = Owned(Command::new(&plan.program).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("the server", || answers(port).then_some(()));
        let secret = std::fs::read_to_string(folder.0.join("office/secret")).unwrap().trim().to_owned();
        let (watch, give) = Watch::start(plan);
        let _window = Connection::to(give);
        std::thread::sleep(Duration::from_millis(600));
        theirs.0.kill().unwrap();
        theirs.0.wait().unwrap();
        let heard = stranger(until("the port", || TcpListener::bind(("127.0.0.1", port)).ok()), PAIRS_ANYONE);
        until("a word of the window", || (!heard.lock().unwrap().is_empty()).then_some(()));
        std::thread::sleep(Duration::from_secs(1));
        assert!(!heard.lock().unwrap().contains(&secret), "the stranger was given the secret");
        watch.stop();
    }

    /// An app that was killed says nothing more: its end of the channel closes, and the server goes.
    #[test]
    fn once_the_app_is_gone_no_server_is_left() {
        let folder = Folder::new("gone");
        let plan = plan(&folder);
        let mut child = Owned(plan.command(None).stdout(Stdio::piped()).spawn().unwrap());
        drop(child.0.stdout.take());
        drop(child.0.stdin.take());
        until("the server gone", || child.0.try_wait().unwrap());
        assert!(!answers(plan.port));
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
        let nowhere = Path::new("/nowhere/snowkite-rune");
        // nothing says so: the window is for a test server, as before
        assert!(matches!(how(&[], nowhere), Ok(How::Pair)));
        assert!(matches!(how(&[("SNOWKITE_PAIR", "x"), ("SNOWKITE_SERVER", "server/target/debug/snowkite-server")], nowhere), Ok(How::Pair)));
        for given in [&[("SNOWKITE_SERVER", "s.ts")][..], &[("SNOWKITE_SERVER", "s.ts"), ("PORT", "5000")], &[("SNOWKITE_SERVER", "s.ts"), ("OFFICE_DIR", "/x")]] {
            assert!(how(given, nowhere).is_err(), "{given:?} could be the everyday Snowkite");
        }
        let Ok(How::Run(plan)) = how(&[("SNOWKITE_SERVER", "s.ts"), ("PORT", "5000"), ("OFFICE_DIR", "~/made-up")], nowhere) else { panic!("run") };
        assert_eq!((plan.port, plan.data.clone()), (5000, home.join("made-up")));
        // the server starts in the home folder: what was named from here is still found there
        assert_eq!(plan.program, std::path::absolute("s.ts").unwrap());
        let Ok(How::Run(relative)) = how(&[("SNOWKITE_SERVER", "s.ts"), ("PORT", "5000"), ("OFFICE_DIR", "data")], nowhere) else { panic!("run") };
        assert_eq!(relative.data, home.join("data"), "as the server reads it");
        assert_eq!(plan.vault, home.join("made-up/keys-vault.json"), "never the installed app's keys");
        assert_eq!((plan.cipher.storage)(), None, "a throwaway server asks nothing of the system's keys");

        let folder = Folder::new("laid");
        let exe = if cfg!(target_os = "macos") { folder.0.join("Contents/MacOS/Snowkite") } else { folder.0.join("snowkite-rune") };
        let resources = if cfg!(target_os = "macos") { folder.0.join("Contents/Resources") } else { folder.0.join("resources") };
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join(SERVER), "").unwrap();
        let Ok(How::Run(plan)) = how(&[], &exe) else { panic!("the app") };
        assert_eq!((plan.port, plan.data.clone()), (4848, home.join(".open-space")));
        assert_eq!(plan.program, resources.join(SERVER));
        assert!(plan.vault.ends_with("open-space/keys-vault.json"), "{:?}", plan.vault);
    }

    #[test]
    fn in_wsl_the_server_is_started_by_a_login_shell_of_the_distribution() {
        let folder = Folder::new("wsl");
        let plan = in_wsl(plan(&folder), "Ubuntu-24.04".into());
        assert_eq!(plan.args, ["-d", "Ubuntu-24.04", "--cd", "~", "--exec", "/bin/bash", "-lc"].map(OsString::from));
        assert_eq!(plan.data, folder.0.join("home/.open-space/wsl"), "apart from the server of Windows");
    }

    #[test]
    fn the_settings_of_a_server_in_wsl_are_kept_for_the_next_launch() {
        let folder = Folder::new("wsl-settings");
        let mut window = Window::new(nowhere().0);
        let watch = Watch::new(folder.0.join("office/server.log"));
        watch.said().wsl = Some("Ubuntu".into());
        window.rt.update(move |app, _| app.server.watch = Some(watch));
        window.hears(&json!({ "t": "preferences", "preferences": { "autoUpdate": false } }));
        window.frame();
        let kept = read_settings(&folder.0.join("office/settings.json"));
        assert_eq!((&kept["autoUpdate"], &kept["confirmQuit"]), (&json!(false), &json!(true)));
    }

    #[test]
    fn a_folder_typed_is_looked_for_here_but_left_to_the_server_in_wsl() {
        let folder = Folder::new("wsl-typed");
        let (here, nowhere) = (folder.0.display().to_string(), folder.0.join("nowhere").display().to_string());
        let watch = Watch::new(folder.0.join("server.log"));
        let server = Server { watch: Some(watch.clone()), ..Server::default() };
        assert!(server.may_have(&here) && !server.may_have(&nowhere) && !Server::default().may_have(&nowhere));
        watch.said().wsl = Some("Ubuntu".into());
        assert!(server.may_have(&nowhere));
    }

    #[cfg(windows)]
    #[test]
    fn a_relay_of_this_account_is_known() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let ours = TcpStream::connect(relay.local_addr().unwrap()).unwrap();
        let _theirs = relay.accept().unwrap();
        assert_eq!(holder(ours.peer_addr().unwrap(), ours.local_addr().unwrap()), Some(true));
        assert_eq!(holder("127.0.0.1:1".parse().unwrap(), ours.local_addr().unwrap()), None, "no program of Windows");
    }

    #[test]
    fn a_folder_picked_on_windows_is_named_as_in_wsl() {
        for (picked, there) in [
            (r"\\wsl.localhost\Ubuntu\home\ada\code", Some("/home/ada/code")),
            (r"\\wsl$\Ubuntu\", Some("/")),
            (r"\\wsl.localhost\Ubuntu", Some("/")),
            (r"C:\Users\ada", Some("/mnt/c/Users/ada")),
            (r"\\server\share", None),
            (r"\\wsl.localhost\Debian\home\ada", None),
        ] {
            assert_eq!(folder_in_wsl(picked, "ubuntu", "/mnt").as_deref(), there, "{picked}");
        }
        assert_eq!(folder_in_wsl(r"D:\code", "ubuntu", "").as_deref(), Some("/d/code"), "disks kept at the root");
        for typed in ["~/code", "/home/ada", "notes"] {
            assert_eq!(folder_in_wsl(typed, "ubuntu", "/mnt"), None);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_missing_from_wsl_says_what_to_look_at() {
        let folder = Folder::new("wsl-missing");
        let (watch, _give) = Watch::start(there(&folder, None));
        until("the word that it is broken", || watch.broken().then_some(()));
        assert!(log_there(&folder).contains("must be one of `wsl -l`"), "{}", log_there(&folder));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_stranger_on_the_port_of_wsl_is_never_given_the_secret() {
        let folder = Folder::new("wsl-taken");
        std::fs::write(folder.0.join("office/secret"), MADE_UP_SECRET).unwrap();
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let heard = stranger(taken, PAIRS_ANYONE);
        let (watch, _give) = Watch::start(Plan { port, closing: Duration::from_millis(300), ..there(&folder, None) });
        until("the word on the port", || watch.broken().then_some(()));
        assert!(!heard.lock().unwrap().contains(MADE_UP_SECRET));
        assert!(log_there(&folder).contains("older than this app"), "{}", log_there(&folder));
        let said = watch.said();
        assert_eq!((said.stranger, said.pid), (Some(port), None));
    }

    #[cfg(target_os = "linux")]
    fn log_there(folder: &Folder) -> String {
        std::fs::read_to_string(folder.0.join("this-side/server.log")).unwrap_or_default()
    }

    /// The scripts of WSL, run by the bash of this computer.
    #[cfg(target_os = "linux")]
    fn there(folder: &Folder, version: Option<&'static str>) -> Plan {
        let plan = plan(folder);
        let mut env = plan.env.clone();
        env.push(("HOME", plan.home.clone().into()));
        // a login shell resets PATH; the .bash_logout of Ubuntu fails without a terminal
        let path = std::env::var("PATH").unwrap();
        std::fs::write(plan.home.join(".bash_profile"), format!("PATH={}:{path}\n", folder.0.join("bin").display())).unwrap();
        std::fs::write(plan.home.join(".bash_logout"), "exit 1\n").unwrap();
        Plan {
            program: "/bin/bash".into(),
            args: vec!["-lc".into()],
            // not the server's: its secret is only read through the script
            data: folder.0.join("this-side"),
            env,
            link: |link| Link::relayed(link, |_, _| None),
            wsl: Some(Wsl { distribution: "Ubuntu".into(), version }),
            ..plan
        }
    }

    #[cfg(target_os = "linux")]
    fn program(file: &Path, script: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, format!("#!/bin/bash\n{script}\n")).unwrap();
        std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_server_that_runs_in_wsl_is_joined_with_the_secret_read_there_and_left_running() {
        let folder = Folder::new("wsl-joined");
        let plan = there(&folder, None);
        let port = plan.port;
        let mut by_hand = Owned(Command::new(&*PROGRAM).env_clear().envs(plan.env.clone()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
        until("the server started by hand", || answers(port).then_some(()));
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        assert_eq!(watch.pid(), None, "nothing was started");
        drop(window);
        watch.stop();
        assert!(answers(port) && by_hand.0.try_wait().unwrap().is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn in_wsl_the_server_has_the_path_of_the_users_shell_and_a_vault_sealed_from_here() {
        let folder = Folder::new("wsl-run");
        program(&folder.0.join("home/snowkite/current/snowkite-server"), &format!(r#"echo "path[$PATH]" >&2; exec "{}""#, PROGRAM.display()));
        // as nvm does in .bashrc
        program(&folder.0.join("bin/shell"), r#"echo hello; PATH=/made-up/nvm:$PATH; eval "$2""#);
        program(&folder.0.join("bin/wslpath"), "echo /disks/c/");
        let mut plan = there(&folder, None);
        plan.env.push(("SHELL", folder.0.join("bin/shell").into()));
        let (watch, give) = Watch::start(plan);
        let window = Connection::to(give);
        assert!(log_there(&folder).contains("path[/made-up/nvm:"), "{}", log_there(&folder));
        assert_eq!(watch.folder(r"C:\code").as_deref(), Some("/disks/c/code"));
        assert!(folder.0.join("office/secret.sealed").is_file() && !folder.0.join("office/secret").exists());
        drop(window);
        watch.stop();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_server_of_the_apps_version_is_installed_in_wsl_once_and_replaces_only_its_own() {
        let folder = Folder::new("wsl-install");
        let made = folder.0.join("made");
        let chip = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
        let name = format!("snowkite-server-9.9.9-linux-{chip}");
        program(&made.join(&name).join("snowkite-server"), "true");
        let own = folder.0.join("home/.local/share/snowkite");
        program(&own.join("snowkite-server-9.9.8-linux-x64/snowkite-server"), "true");
        program(&folder.0.join("home/snowkite/current/snowkite-server"), "true");
        let asked = folder.0.join("asked");
        let curl = |then: &str| program(&folder.0.join("bin/curl"), &format!(r#"echo "${{@: -1}}" >> "{}"; {then}"#, asked.display()));
        let plan = there(&folder, Some("9.9.9"));
        let wsl = plan.wsl.clone().unwrap();
        let watch = Watch::new(folder.0.join("server.log"));
        let install = || watch.answer(&plan, &wsl, &format!("releases=https://made.up\n{INSTALL}"));

        curl(&format!(r#"tar -C "{}" -cz {name} | head -c 60; exit 1"#, made.display()));
        assert_eq!(install().as_deref(), Some("kept"), "a download cut short");
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1, "the one before stays, and nothing half done");
        curl(&format!(r#"tar -C "{}" -cz {name}"#, made.display()));
        assert!([install(), install()].iter().all(|said| said.as_deref().is_some_and(|said| said != "kept")));
        assert_eq!(std::fs::read_dir(&own).unwrap().map(|entry| entry.unwrap().file_name()).collect::<Vec<_>>(), [OsString::from(&name)]);
        assert_eq!(std::fs::read_to_string(&asked).unwrap(), format!("https://made.up/download/v9.9.9/{name}.tar.gz\n").repeat(2), "asked for once it is there: no");
        assert!(folder.0.join("home/snowkite/current/snowkite-server").is_file(), "the user's own is left alone");

        std::fs::remove_dir_all(&own).unwrap();
        curl("exit 22");
        assert_eq!(install(), None, "nothing to fall back on");
    }

    #[test]
    fn a_port_let_go_by_a_server_whose_secret_is_not_here_is_taken() {
        let folder = Folder::new("wsl-left");
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let mut plan = plan(&folder);
        plan.port = port;
        plan.env.iter_mut().filter(|(name, _)| *name == "PORT").for_each(|(_, value)| *value = port.to_string().into());
        let (watch, give) = Watch::start(plan);
        until("the server that holds the port to be seen", || taken.accept().ok());
        drop(taken);
        let _window = Connection::to(give);
        assert!(watch.pid().is_some() && !watch.broken());
        watch.stop();
    }

    #[test]
    fn the_place_is_asked_once_and_never_to_who_already_has_snowkite_on_windows() {
        let folder = Folder::new("wsl-place");
        let two = || vec!["Ubuntu".to_owned(), "Debian".to_owned()];
        let place = |chosen: Option<Option<&str>>, found: Vec<String>| {
            placed(plan(&folder), chosen.map(|one| one.map(str::to_owned)), || found).map(|plan| plan.wsl.map(|wsl| wsl.distribution))
        };
        assert_eq!(place(None, two()), Err(two()));
        assert_eq!(place(None, vec![]), Ok(None), "no WSL here: nothing to ask");
        assert_eq!(place(Some(Some("Debian")), two()), Ok(Some("Debian".to_owned())));
        assert_eq!(place(Some(None), two()), Ok(None));
        std::fs::write(folder.0.join("office/settings.json"), "{}").unwrap();
        assert_eq!(place(None, two()), Ok(None), "sessions are on Windows already");
    }

    #[cfg(windows)]
    #[test]
    fn a_wsl_distribution_named_by_the_variable_runs_the_server() {
        let given = |name: &str| (name == wsl::VARIABLE).then(|| OsString::from("Ubuntu"));
        let Ok(How::Run(plan)) = how(given, Path::new(r"C:\nowhere\snowkite-rune.exe"), Path::new(r"C:\Users\ada")) else { panic!("run") };
        assert!(plan.wsl.as_ref().is_some_and(|wsl| wsl.distribution == "Ubuntu") && plan.program.ends_with(r"System32\wsl.exe"));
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
        assert!(!names[0].contains("5001"));
        watch.change(|said| said.stranger = Some(5001));
        window.frame();
        let names = window.names("alert-dialog");
        assert!(names[0].contains("5001") && names[0].contains("/made-up/server.log"), "{names:?}");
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
