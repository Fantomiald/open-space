//! The Chrome Snowkite launches: which one, with what arguments, and its process.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use shared::accounts::browser::screen_of;
use shared::types::BrowserFormat;
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::Instant;

use super::cdp::Cdp;
use crate::base::environment::Environment;

const START_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a Chrome asked to stop has before it is killed.
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// The folder of the shared browser's profile under OFFICE_DIR/browsers: no session id starts with "_".
pub const SHARED_PROFILE: &str = "_shared";

const CHROMES: [&str; 4] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];

/// The Chrome Snowkite launches: OFFICE_CHROME, else the first one installed.
pub fn find_chrome(env: &Environment) -> Option<PathBuf> {
    // Windows reads a variable's name whatever its case
    let value = |name: &str| {
        let any_case = || env.iter().find(|(own, _)| cfg!(windows) && own.eq_ignore_ascii_case(name)).map(|(_, value)| value);
        env.get(name).or_else(any_case).filter(|value| !value.is_empty())
    };
    if let Some(chosen) = value("OFFICE_CHROME") {
        return Some(PathBuf::from(chosen)).filter(|chosen| chosen.exists());
    }
    let windows = ["PROGRAMFILES", "ProgramFiles(x86)", "LOCALAPPDATA"].into_iter().filter_map(value).flat_map(|folder| {
        ["Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe", "BraveSoftware/Brave-Browser/Application/brave.exe", "Chromium/Application/chrome.exe"]
            .map(|program| program.split('/').fold(PathBuf::from(folder), |path, part| path.join(part)))
    });
    let others = CHROMES.iter().chain(&["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"]).map(PathBuf::from);
    windows.chain(others).find(|file| file.exists())
}

/// What keeps Cloudflare and the captchas from taking the headless Chrome for a robot: no automation flag, and a real
/// screen around the window instead of headless's 800×600 (checked with Chrome 158: 7 protected sites out of 8 let it in).
const HUMAN_LOOK: [&str; 2] = ["--disable-blink-features=AutomationControlled", "--screen-info={0,0 2560x1440 workAreaTop=25}"];

/// The arguments of a Chrome Snowkite launches on `profile`. The shared one keeps every window drawn: each owner works in a
/// window of its own, and Chrome stops drawing a window under another one after a few seconds otherwise (checked with
/// Chrome 156), so its owner's Playwright could not click in it any more. None plays sound: what an agent tests (a video, a
/// song) would play out loud on the user's speakers, and the page only shows its picture.
pub fn chrome_args(profile: &Path, shared: bool, user_agent: Option<&str>) -> Vec<String> {
    let screen = screen_of(&BrowserFormat::Desktop);
    let mut args: Vec<String> = Vec::new();
    if cfg!(windows) {
        args.push("--enable-automation".to_owned());
    }
    args.extend([
        "--headless=new".to_owned(),
        "--remote-debugging-port=0".to_owned(),
        format!("--user-data-dir={}", profile.display()),
        format!("--window-size={},{}", screen.width, screen.height),
        format!("--force-device-scale-factor={}", screen.scale),
    ]);
    args.extend(HUMAN_LOOK.map(str::to_owned));
    args.extend(user_agent.map(|agent| format!("--user-agent={agent}")));
    args.extend(["--mute-audio", "--no-first-run", "--no-default-browser-check", "--disable-search-engine-choice-screen", "--hide-crash-restore-bubble"].map(str::to_owned));
    args.extend(shared.then(|| "--disable-backgrounding-occluded-windows".to_owned()));
    args.push("about:blank".to_owned());
    args
}

/// The user agent of the desktop Chrome whose `--version` is `version`, in place of headless's, which says HeadlessChrome.
/// `system`: as `std::env::consts::OS` names it.
pub fn user_agent_of(version: &str, system: &str) -> Option<String> {
    let system = match system {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "linux" => "X11; Linux x86_64",
        _ => return None,
    };
    let number = |part: &str| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit());
    let major = version.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|word| {
        let parts: Vec<&str> = word.split('.').collect();
        parts.windows(4).find(|parts| parts.iter().all(|part| number(part))).map(|parts| parts[0])
    })?;
    Some(format!("Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36"))
}

/// What the Chrome says its version is (none on Windows, whose Chrome prints none).
pub(super) async fn version_of(chrome: &Path) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let asked = Command::new(chrome).arg("--version").stdin(Stdio::null()).kill_on_drop(true).output();
    let done = tokio::time::timeout(Duration::from_secs(5), asked).await.ok()?.ok()?;
    done.status.success().then(|| user_agent_of(&String::from_utf8_lossy(&done.stdout), std::env::consts::OS))?
}

/// A Chrome left by a Snowkite that did not stop cleanly still holds the profile (a second one exits with code 21): it is
/// stopped, its lock is its "host-pid". Only if that process is still a Chrome on this profile: a pid is reused.
#[cfg(unix)]
pub(super) async fn free_profile(profile: &Path, _chrome: &Path) -> Result<(), String> {
    let lock = profile.join("SingletonLock");
    let held = std::fs::read_link(&lock).map(|held| held.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(pid) = held.rsplit('-').next().and_then(|pid| pid.parse::<libc::pid_t>().ok()).filter(|pid| *pid > 0) else {
        return Ok(());
    };
    let command = Command::new("ps").args(["-p", &pid.to_string(), "-o", "command="]).output().await;
    let command = command.map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).unwrap_or_default();
    if command.contains(&format!("--user-data-dir={}", profile.display())) {
        signal(pid, libc::SIGTERM);
    }
    for _ in 0..30 {
        if !signal(pid, 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    for name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
        let _ = std::fs::remove_file(profile.join(name));
    }
    Ok(())
}

/// A failed recovery (PowerShell blocked, WMI down) does not stop the launch: Chrome says itself if the profile is taken.
#[cfg(windows)]
pub(super) async fn free_profile(profile: &Path, chrome: &Path) -> Result<(), String> {
    super::recovery::recover_windows_browser(profile, &chrome.to_string_lossy()).await
}

/// False when there is no such process (or it is not ours to signal).
#[cfg(unix)]
fn signal(pid: libc::pid_t, signal: i32) -> bool {
    // SAFETY: kill takes two numbers and touches no memory
    unsafe { libc::kill(pid, signal) == 0 }
}

/// A Chrome Snowkite launched: a session's, a tester's, or the shared one (shown by a view per session).
pub struct Chrome {
    pub port: u16,
    /// its own WebSocket, the one a session's Playwright connects to
    pub socket: String,
    pub cdp: Cdp,
    /// set in the same breath as the process is waited for: until then its pid is no other's
    exited: watch::Receiver<bool>,
    process: Process,
    gone: RefCell<Option<Box<dyn Fn()>>>,
}

#[cfg(unix)]
struct Process(libc::pid_t);

#[cfg(windows)]
struct Process(crate::base::process_tree::Tree);

impl Process {
    #[cfg(unix)]
    fn spawn(mut command: Command) -> std::io::Result<(Child, Self)> {
        let child = command.spawn()?;
        let pid = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok()).expect("a child not yet waited for has its id");
        Ok((child, Self(pid)))
    }

    #[cfg(windows)]
    fn spawn(command: Command) -> std::io::Result<(Child, Self)> {
        crate::base::process_tree::spawn(command).map(|(child, tree)| (child, Self(tree)))
    }

    #[cfg(unix)]
    fn kill(&self) {
        signal(self.0, libc::SIGKILL);
    }

    #[cfg(windows)]
    fn kill(&self) {
        self.0.signal(crate::base::process_tree::Signal::Kill);
    }
}

impl Chrome {
    /// Launches `program` on the profile `folder/name` and connects to it; `cancelled` gives it up while it starts.
    pub(super) async fn start(program: &Path, profile: &Path, shared: bool, user_agent: Option<&str>, cancelled: &Cell<bool>) -> Result<Rc<Self>, String> {
        let stopped = || "browser stopped".to_owned();
        let port_file = profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);
        if cancelled.get() {
            return Err(stopped());
        }
        let mut command = Command::new(program);
        command.args(chrome_args(profile, shared, user_agent)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        let (mut child, process) = Process::spawn(command).map_err(|error| format!("Chrome did not start: {error}"))?;
        let deadline = Instant::now() + START_TIMEOUT;
        let (port, socket) = loop {
            let written = std::fs::read_to_string(&port_file).unwrap_or_default();
            let mut lines = written.split('\n').filter(|line| !line.is_empty());
            if let (Some(port), Some(path)) = (lines.next(), lines.next())
                && let Ok(port) = port.parse::<u16>()
            {
                break (port, format!("ws://127.0.0.1:{port}{path}"));
            }
            let failed = if cancelled.get() {
                stopped()
            } else if Instant::now() > deadline {
                "Chrome did not start".to_owned()
            } else {
                match tokio::time::timeout(Duration::from_millis(100), child.wait()).await {
                    Err(_) => continue,
                    Ok(status) => format!("Chrome stopped ({})", status.ok().and_then(|status| status.code()).map_or_else(|| "null".to_owned(), |code| code.to_string())),
                }
            };
            process.kill();
            let _ = child.wait().await;
            return Err(failed);
        };
        let connected = Cdp::connect(&socket, START_TIMEOUT).await;
        let cdp = match connected {
            Ok(cdp) if !cancelled.get() => cdp,
            other => {
                process.kill();
                let _ = child.wait().await;
                return Err(other.map_or_else(|error| error, |_| stopped()));
            }
        };
        let (ended, exited) = watch::channel(false);
        let chrome = Rc::new(Self { port, socket, cdp, exited, process, gone: RefCell::new(None) });
        let waiting = Rc::downgrade(&chrome);
        spawn_local(async move {
            let _ = child.wait().await;
            let _ = ended.send(true);
            if let Some(chrome) = waiting.upgrade() {
                chrome.gone();
            }
        });
        let closed = Rc::downgrade(&chrome);
        chrome.cdp.on_close(move || {
            if let Some(chrome) = closed.upgrade() {
                chrome.gone();
            }
        });
        Ok(chrome)
    }

    /// `told` when the process or its connection ends, maybe twice.
    pub fn on_gone(&self, told: impl Fn() + 'static) {
        self.gone.replace(Some(Box::new(told)));
    }

    fn gone(&self) {
        if let Some(told) = self.gone.borrow().as_ref() {
            told();
        }
    }

    /// Asked to stop at once, killed if it has not after [`STOP_TIMEOUT`]. Resolves once it has exited: it still writes to
    /// its profile while it shuts down.
    pub fn stop(self: Rc<Self>) -> impl Future<Output = ()> + use<> {
        let mut exited = self.exited.clone();
        if !*exited.borrow() {
            self.ask_to_stop();
            let chrome = self.clone();
            let mut ended = exited.clone();
            spawn_local(async move {
                if tokio::time::timeout(STOP_TIMEOUT, ended.wait_for(|ended| *ended)).await.is_err() && !*chrome.exited.borrow() {
                    chrome.process.kill();
                }
            });
        }
        async move {
            let _keep = self;
            let _ = exited.wait_for(|ended| *ended).await;
        }
    }

    #[cfg(unix)]
    fn ask_to_stop(&self) {
        self.cdp.close();
        signal(self.process.0, libc::SIGTERM);
    }

    /// Lets Chromium release its profile and stop its sandboxed subprocesses itself first.
    #[cfg(windows)]
    fn ask_to_stop(self: &Rc<Self>) {
        let asked = self.cdp.send("Browser.close", serde_json::json!({}), None);
        let chrome = self.clone();
        spawn_local(async move {
            let _ = tokio::time::timeout(STOP_TIMEOUT, asked).await;
            chrome.cdp.close();
        });
    }
}
