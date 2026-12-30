//! Updates: looked for, downloaded, installed when the user restarts or quits.
//!
//! The same release and the same `latest-mac.yml` and `latest.yml` as the Electron app. The system's own tools do the
//! work: `curl` downloads, `ditto` unpacks and `codesign` says whether the new app is signed as this one is.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rune::{Tx, Waker};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};

use crate::desktop::server;
use crate::{Place, Snowkite};

#[cfg(test)]
mod tests;

pub const RELEASES: &str = "https://github.com/Fantomiald/snowkite/releases";
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// how often the clock is read: a computer that slept is not an hour late
const TICK: Duration = Duration::from_secs(60);
/// a server silent this long, in seconds, has stopped answering
const STALL: u64 = 60;
const MAX_RELEASE_FILE: u64 = 256 * 1024;

/// What is installed once the app has quit: set only when it has been downloaded and checked.
static READY: Mutex<Option<Staged>> = Mutex::new(None);
/// The user asked to restart, not only to quit.
static RESTART: AtomicBool = AtomicBool::new(false);

/// When the last look found nothing newer, in milliseconds since 1970.
pub fn looked(app: &Snowkite) -> Option<f64> {
    Some(app.updater.looked.load(Ordering::Relaxed)).filter(|at| *at > 0).map(|at| at as f64)
}

#[derive(Default)]
pub struct Updater {
    news: Shared,
    /// 0 before a look
    looked: Arc<AtomicU64>,
    drawn: Option<News>,
    started: bool,
    /// asks the thread that looks for a look now; none in a build that is not installed
    ask: Option<Sender<()>>,
}

impl Updater {
    fn news(&self) -> Option<News> {
        self.news.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn status(&self) -> Option<Status> {
        match self.news()? {
            News::Downloading { percent, .. } => Some(Status::Downloading(percent as f32 / 100.0)),
            News::Ready { version } => Some(Status::Ready(version)),
            _ => None,
        }
    }

    fn told(&self) -> Option<Value> {
        Some(match self.news()? {
            News::Checking => json!({ "state": "checking" }),
            News::UpToDate => json!({ "state": "upToDate" }),
            News::Failed(text) => json!({ "state": "failed", "text": text }),
            News::Downloading { version, percent } => json!({ "state": "downloading", "version": version, "percent": percent }),
            News::Ready { version } => json!({ "state": "ready", "version": version }),
        })
    }
}

impl Place for Updater {
    fn poll(app: &mut Snowkite, _: f64, _: &mut Tx) -> bool {
        if !app.updater.started
            && let Some(waker) = app.waker.clone()
        {
            app.updater.started = true;
            if let Some(mut config) = Config::installed() {
                config.settings = app.server.settings_file();
                config.looked = app.updater.looked.clone();
                let (ask, asked) = channel();
                let news = app.updater.news.clone();
                std::thread::spawn(move || watch(&config, &asked, &news, &waker));
                app.updater.ask = Some(ask);
            }
        }
        let news = app.updater.news();
        let changed = news != app.updater.drawn;
        app.updater.drawn = news;
        changed
    }
}

/// What the notices and the settings show of a new version.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// the share downloaded, from 0 to 1
    Downloading(f32),
    /// the version that will be installed
    Ready(String),
}

pub fn status(app: &Snowkite) -> Option<Status> {
    app.updater.status()
}

/// The same, with what [`check`] came to, as the server's `appUpdate` message says it to the pages.
pub fn told(app: &Snowkite) -> Option<Value> {
    app.updater.told()
}

/// Looks now, as the settings ask; [`told`] says what came of it.
pub fn check(app: &mut Snowkite) {
    ask(&app.updater.news, || app.updater.ask.as_ref().is_some_and(|ask| ask.send(()).is_ok()));
    if let Some(waker) = &app.waker {
        waker();
    }
}

/// `send` asks the thread that looks: false in a build that has none.
fn ask(news: &Shared, send: impl FnOnce() -> bool) {
    {
        // read and written under one lock: what the thread says meanwhile is not lost
        let mut news = news.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*news, Some(News::Checking | News::Downloading { .. } | News::Ready { .. })) {
            return;
        }
        // before the request leaves: its answer can come before `send` returns
        *news = Some(News::Checking);
    }
    if !send() {
        *news.lock().unwrap_or_else(PoisonError::into_inner) = Some(News::Failed(no_updates(packaged()).into()));
    }
}

pub fn by_hand(app: &Snowkite) -> bool {
    app.updater.ask.is_none() && packaged()
}

fn packaged() -> bool {
    cfg!(target_os = "linux") && std::env::current_exe().is_ok_and(|exe| with_its_server(&exe))
}

fn no_updates(packaged: bool) -> &'static str {
    if packaged { "this package does not update itself: install the new one from github.com/Fantomiald/snowkite/releases" } else { "dev build" }
}

fn with_its_server(exe: &Path) -> bool {
    exe.with_file_name("resources").join("snowkite-server").is_file()
}

/// Restarts into the new version.
pub fn install(app: &mut Snowkite, tx: &mut Tx) {
    if !matches!(app.updater.news(), Some(News::Ready { .. })) {
        return;
    }
    RESTART.store(true, Ordering::SeqCst);
    // the Windows installer starts the app again by itself
    if cfg!(windows) { tx.quit() } else { tx.relaunch() }
}

/// Puts the new version in place. To be called once the app has quit and its server has closed the sessions.
pub fn after_quit() {
    // a computer shutting down would cut an installer in two
    if rune::quit_reason() == Some(rune::QuitReason::SessionEnd) {
        return;
    }
    let Some(staged) = READY.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let restart = RESTART.load(Ordering::SeqCst);
    if let Err(why) = apply(&staged, restart) {
        eprintln!("update: {why}");
        // the user asked for a restart: they get this version back rather than nothing
        if restart && cfg!(windows) {
            let _ = std::env::current_exe().and_then(|exe| Command::new(exe).spawn());
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum News {
    Checking,
    UpToDate,
    Failed(String),
    Downloading { version: String, percent: u64 },
    Ready { version: String },
}

type Shared = Arc<Mutex<Option<News>>>;

/// The installed app, and where its releases are.
struct Config {
    version: String,
    feed: String,
    cache: PathBuf,
    app: Option<PathBuf>,
    on: System,
    stall: u64,
    /// the user's settings, where an app that has a server writes them
    settings: Option<PathBuf>,
    /// this system's version, as it prints it; "" when it cannot be had
    system: String,
    /// tells when it last found nothing newer
    looked: Arc<AtomicU64>,
}

impl Config {
    /// Whether it looks without being asked: `autoUpdate`, read at each look.
    fn automatic(&self) -> bool {
        self.settings.as_ref().is_none_or(|file| server::read_settings(file)["autoUpdate"] != false)
    }

    /// None in a build run from its sources, which never looks: only an installed app can be replaced.
    fn installed() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let home = |variable: &str| std::env::var_os(variable).map(PathBuf::from);
        let built = option_env!("SNOWKITE_VERSION");
        let (version, cache, app, on) = if cfg!(target_os = "macos") {
            let app = exe.ancestors().nth(3).filter(|app| app.extension().is_some_and(|end| end == "app"))?;
            (bundle_version(app)?, home("HOME")?.join("Library/Caches"), Some(app.to_path_buf()), System::Mac)
        } else if cfg!(windows) && exe.with_file_name("Uninstall Snowkite.exe").exists() {
            (built?.to_owned(), home("LOCALAPPDATA")?, None, System::Windows)
        } else if cfg!(target_os = "linux") {
            let app = appimage(&exe, &home)?;
            let cache = home("XDG_CACHE_HOME").filter(|cache| cache.is_absolute()).or_else(|| Some(home("HOME")?.join(".cache")))?;
            (built?.to_owned(), cache, Some(app), System::Linux)
        } else {
            return None;
        };
        let feed = feed(std::env::var("SNOWKITE_UPDATE_FEED").ok().as_deref());
        Some(Self { version, feed, cache: cache.join("snowkite-updater"), app, on, stall: STALL, settings: None, system: system_version(), looked: Arc::default() })
    }
}

fn appimage(exe: &Path, var: &dyn Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let mounted = var("APPDIR").filter(|folder| folder.is_absolute())?;
    let inside = exe.starts_with(&mounted) || exe.starts_with(mounted.canonicalize().ok()?);
    let file = var("APPIMAGE").filter(|file| file.is_absolute())?.canonicalize().ok()?;
    (inside && with_its_server(exe) && file.is_file()).then_some(file)
}

/// GitHub, unless a server of this computer stands in for it to try an update.
fn feed(given: Option<&str>) -> String {
    let local = |url: &str| {
        let authority = url.strip_prefix("http://")?.split('/').next()?;
        let (host, port) = authority.split_once(':').unwrap_or((authority, "80"));
        (matches!(host, "127.0.0.1" | "localhost") && port.parse::<u16>().is_ok()).then(|| url.trim_end_matches('/').to_owned())
    };
    given.and_then(local).unwrap_or_else(|| RELEASES.to_owned())
}

/// Looks at launch and every hour unless the settings say not to, and when asked, until a new version is ready.
fn watch(config: &Config, asked: &Receiver<()>, news: &Shared, wake: &Waker) {
    // what an earlier run left: the app it replaced, an unpacking cut short
    if let Some(app) = &config.app {
        let left = staging(app);
        let _ = if left.is_dir() { std::fs::remove_dir_all(left) } else { std::fs::remove_file(left) };
    }
    let mut looked: Option<SystemTime> = None;
    let mut manual = false;
    loop {
        if manual || looked.is_none_or(|at| at.elapsed().map_or(true, |since| since >= CHECK_EVERY)) {
            looked = Some(SystemTime::now());
            // turned off, only a look asked for by hand goes out
            if (manual || config.automatic())
                && let Some(staged) = look(config, manual, news, &|| wake())
            {
                *READY.lock().unwrap_or_else(PoisonError::into_inner) = Some(staged);
                return;
            }
        }
        manual = match asked.recv_timeout(TICK) {
            Ok(()) => true,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
    }
}

/// One look: the newer version downloaded and checked, if there is one. What the user did not ask for is said only
/// once a download has begun.
fn look(config: &Config, asked: bool, news: &Shared, wake: &dyn Fn()) -> Option<Staged> {
    let say = |state: News| {
        *news.lock().unwrap_or_else(PoisonError::into_inner) = Some(state);
        wake();
    };
    let release = match latest(config) {
        Ok(release) if newer(&release.version, &config.version) && runs_on(&release, &config.system) => release,
        Ok(_) => {
            clear(&config.cache, "");
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
            config.looked.store(now.as_millis() as u64, Ordering::Relaxed);
            if asked {
                say(News::UpToDate);
            }
            return None;
        }
        Err(why) => {
            if asked {
                say(News::Failed(why));
            } else {
                eprintln!("update: {why}");
            }
            return None;
        }
    };
    let version = release.version.clone();
    let mut told = 0;
    say(News::Downloading { version: version.clone(), percent: 0 });
    let prepared = download(config, &release, |percent| {
        if percent > told {
            told = percent;
            say(News::Downloading { version: version.clone(), percent });
        }
    })
    .and_then(|file| match &config.app {
        Some(app) if config.on == System::Linux => beside(app, &file, &release.sha512),
        Some(app) => unpack(app, &file, &release.version),
        None => Ok(Staged::Windows { installer: file, sha512: release.sha512.clone() }),
    });
    match prepared {
        Ok(staged) => {
            say(News::Ready { version });
            Some(staged)
        }
        Err(why) => {
            eprintln!("update: {why}");
            say(News::Failed(why));
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum System {
    Mac,
    Windows,
    Linux,
}

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    name: String,
    sha512: String,
    size: u64,
    /// `minimumSystemVersion`; "" when the release asks for none
    minimum: String,
}

/// The first three numbers of what a system or a release says its version is.
fn system_numbers(said: &str) -> [u64; 3] {
    let start = said.find(|c: char| c.is_ascii_digit()).unwrap_or(said.len());
    let mut parts = said[start..].split('.').map(|part| part.split(|c: char| !c.is_ascii_digit()).next().and_then(|part| part.parse().ok()).unwrap_or(0));
    [(); 3].map(|()| parts.next().unwrap_or(0))
}

/// Whether this system is new enough for it. A version that cannot be read holds nothing back: an app that never updates
/// again is worse.
fn runs_on(release: &Release, system: &str) -> bool {
    let ours = system_numbers(system);
    ours == [0; 3] || ours >= system_numbers(&release.minimum)
}

/// This system's version, as `os.release()` gave it to the Electron app: Darwin's on a Mac.
fn system_version() -> String {
    let said = if cfg!(target_os = "macos") {
        said("/usr/sbin/sysctl", &["-n", "kern.osrelease"])
    } else if cfg!(target_os = "linux") {
        return String::new();
    } else {
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let mut command = Command::new(root.join("System32/cmd.exe"));
        no_console(&mut command);
        command.args(["/d", "/c", "ver"]).output().map(|done| String::from_utf8_lossy(&done.stdout).into_owned()).map_err(|why| why.to_string())
    };
    said.unwrap_or_default()
}

fn latest(config: &Config) -> Result<Release, String> {
    let name = match config.on {
        System::Mac => "latest-mac.yml",
        System::Windows => "latest.yml",
        System::Linux if arm() => "latest-linux-arm64.yml",
        System::Linux => "latest-linux.yml",
    };
    let mut text = Vec::new();
    fetch(&format!("{}/latest/download/{name}", config.feed), config.stall, MAX_RELEASE_FILE, |part| {
        text.extend_from_slice(part);
        Ok(())
    })?;
    release(&String::from_utf8_lossy(&text), config.on, arm())
}

/// An Apple chip, a build for Intel running on one included.
fn arm() -> bool {
    cfg!(target_arch = "aarch64") || (cfg!(target_os = "macos") && said("/usr/sbin/sysctl", &["-n", "sysctl.proc_translated"]).is_ok_and(|out| out.trim() == "1"))
}

/// What `latest-mac.yml` or `latest.yml` offers this computer. Its version and file name become paths: only plain ones.
fn release(yml: &str, system: System, arm: bool) -> Result<Release, String> {
    let (mut version, mut minimum) = ("", "");
    let mut files: Vec<(&str, &str, u64)> = Vec::new();
    let mut listing = false;
    for line in yml.lines() {
        let indented = line.starts_with([' ', '-']);
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches(['\'', '"']);
        if !indented {
            listing = key == "files";
            match key {
                "version" => version = value,
                "minimumSystemVersion" => minimum = value,
                _ => {}
            }
        } else if listing {
            match (key, files.last_mut()) {
                ("- url", _) => files.push((value, "", 0)),
                ("sha512", Some(file)) => file.1 = value,
                ("size", Some(file)) => file.2 = value.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    let end = match system {
        System::Mac => ".zip",
        System::Windows => ".exe",
        System::Linux => ".AppImage",
    };
    let runs_intel = !arm || system != System::Linux;
    let of = |chip: bool| files.iter().find(|file| file.0.ends_with(end) && file.0.contains("arm64") == chip);
    let &(name, sha512, size) = arm.then(|| of(true)).flatten().or_else(|| runs_intel.then(|| of(false)).flatten()).ok_or("the release has no file for this computer")?;
    let plain = name.starts_with(|first: char| first.is_ascii_alphanumeric()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if numbers(version).is_none() || !plain || sha512.is_empty() || size == 0 {
        return Err("the release file cannot be read".into());
    }
    Ok(Release { version: version.to_owned(), name: name.to_owned(), sha512: sha512.to_owned(), size, minimum: minimum.to_owned() })
}

/// `2.13.0` or `2.13.0-beta.1`: its three numbers, and whether it comes before them.
fn numbers(version: &str) -> Option<([u64; 3], bool)> {
    let (core, before) = version.split_once('-').map_or((version, None), |(core, before)| (core, Some(before)));
    if before.is_some_and(|before| !before.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')) {
        return None;
    }
    let mut parts = core.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((numbers, before.is_some()))
}

fn newer(found: &str, ours: &str) -> bool {
    let order = |version| numbers(version).map(|(numbers, before)| (numbers, !before));
    matches!((order(found), order(ours)), (Some(found), Some(ours)) if found > ours)
}

/// What `url` answers, given to `into` as it comes, up to `limit` bytes. The system's `curl`: its certificates, the
/// proxy variables, and it gives up on a server silent for `stall` seconds. It writes to a pipe, so it ends with the app.
fn fetch(url: &str, stall: u64, limit: u64, mut into: impl FnMut(&[u8]) -> std::io::Result<()>) -> Result<(), String> {
    // plain http is only ever a server of this computer (see `feed`)
    let protocol = if url.starts_with("https:") { "=https" } else { "=http" };
    let mut command = Command::new(curl());
    command.args(["-q", "--fail", "--location", "--silent", "--show-error", "--proto", protocol, "--proto-redir", protocol]);
    command.args(["--connect-timeout", "30", "--speed-limit", "1", "--speed-time", &stall.to_string(), "--url", url]);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    no_console(&mut command);
    if cfg!(target_os = "linux") {
        command.env_remove("LD_LIBRARY_PATH");
    }
    let mut child = command.spawn().map_err(|why| {
        if why.kind() == std::io::ErrorKind::NotFound { "curl is needed to update Snowkite: install it".to_owned() } else { format!("curl could not start: {why}") }
    })?;
    let mut answer = child.stdout.take().ok_or("curl gave no answer")?;
    let mut buffer = vec![0; 64 * 1024];
    let mut got = 0;
    let read = loop {
        let part = match answer.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(read) => &buffer[..read],
            Err(why) => break Err(why.to_string()),
        };
        got += part.len() as u64;
        if got > limit {
            break Err("it is larger than announced".into());
        }
        if let Err(why) = into(part) {
            break Err(why.to_string());
        }
    };
    if read.is_err() {
        let _ = child.kill();
    }
    let done = child.wait_with_output().map_err(|why| why.to_string())?;
    read?;
    if done.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()) }
}

/// The system's own, by its whole path.
fn curl() -> PathBuf {
    if cfg!(windows) { std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), PathBuf::from).join(r"System32\curl.exe") } else { "/usr/bin/curl".into() }
}

/// The file of the release, in the cache: kept from an earlier run when its sum is right, else downloaded.
fn download(config: &Config, release: &Release, mut progress: impl FnMut(u64)) -> Result<PathBuf, String> {
    let file = config.cache.join(&release.name);
    std::fs::create_dir_all(&config.cache).map_err(|why| format!("the download cannot be kept: {why}"))?;
    clear(&config.cache, &release.name);
    if sum(&file).is_ok_and(|sum| sum == release.sha512) {
        return Ok(file);
    }
    let part = config.cache.join(format!("{}.part", release.name));
    let fetched = (|| {
        let mut out = File::create(&part).map_err(|why| why.to_string())?;
        let mut hash = Sha512::new();
        let mut got = 0;
        let url = format!("{}/download/v{}/{}", config.feed, release.version, release.name);
        fetch(&url, config.stall, release.size, |bytes| {
            out.write_all(bytes)?;
            hash.update(bytes);
            got += bytes.len() as u64;
            progress(got * 100 / release.size);
            Ok(())
        })?;
        out.sync_all().map_err(|why| why.to_string())?;
        if got != release.size || STANDARD.encode(hash.finalize()) != release.sha512 {
            return Err("its checksum is not the release's".to_owned());
        }
        std::fs::rename(&part, &file).map_err(|why| why.to_string())
    })();
    fetched.map_err(|why| {
        let _ = std::fs::remove_file(&part);
        format!("the download failed: {why}")
    })?;
    Ok(file)
}

fn sum(file: &Path) -> std::io::Result<String> {
    let mut hash = Sha512::new();
    std::io::copy(&mut File::open(file)?, &mut hash)?;
    Ok(STANDARD.encode(hash.finalize()))
}

/// Removes the earlier downloads.
fn clear(cache: &Path, keep: &str) {
    for file in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        if file.file_name() != keep {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[derive(Debug, PartialEq)]
enum Staged {
    /// the new bundle, unpacked and checked beside the installed one
    Mac {
        app: PathBuf,
        new: PathBuf,
        version: String,
    },
    Windows {
        installer: PathBuf,
        sha512: String,
    },
    AppImage {
        app: PathBuf,
        new: PathBuf,
        sha512: String,
        old: Stamp,
    },
}

#[derive(Debug, PartialEq)]
struct Stamp {
    length: u64,
    changed: Option<SystemTime>,
}

fn stamp(file: &Path) -> std::io::Result<Stamp> {
    let found = std::fs::metadata(file)?;
    Ok(Stamp { length: found.len(), changed: found.modified().ok() })
}

/// Beside the app, so on its disk: the two can change places in one move.
fn staging(app: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(app.file_name().unwrap_or_default());
    name.push(".update");
    app.with_file_name(name)
}

fn unpack(app: &Path, zip: &Path, version: &str) -> Result<Staged, String> {
    // the swap at quit moves the app itself, which asks for the right to write in it: said now, not after "ready"
    if said("/bin/test", &["-w".as_ref(), app.as_os_str()]).is_err() {
        return Err("Snowkite cannot be replaced: it belongs to another account of this Mac, install it again from this one".into());
    }
    let folder = staging(app);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder)
        .map_err(|why| format!("Snowkite cannot be replaced where it is ({why}): this account must be able to write there, as in its own Applications folder"))?;
    let unpacked = (|| {
        said("/usr/bin/ditto", &["-x".as_ref(), "-k".as_ref(), zip.as_os_str(), folder.as_os_str()]).map_err(|why| format!("the update cannot be unpacked: {why}"))?;
        let entries = std::fs::read_dir(&folder).map_err(|why| why.to_string())?;
        let new = entries.flatten().map(|entry| entry.path()).find(|path| path.extension().is_some_and(|end| end == "app")).ok_or("the update holds no app")?;
        signed_alike(app, &new)?;
        if bundle_version(&new).as_deref() != Some(version) {
            return Err("the update is not the version the release announces".to_owned());
        }
        Ok(new)
    })();
    match unpacked {
        Ok(new) => Ok(Staged::Mac { app: app.to_path_buf(), new, version: version.to_owned() }),
        Err(why) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(why)
        }
    }
}

fn beside(app: &Path, file: &Path, sha512: &str) -> Result<Staged, String> {
    let new = staging(app);
    let copied = (|| {
        let old = stamp(app)?;
        let _ = std::fs::remove_file(&new);
        std::fs::copy(file, &new)?;
        std::fs::set_permissions(&new, std::fs::metadata(app)?.permissions())?;
        Ok(old)
    })();
    let old = copied.map_err(|why: std::io::Error| {
        let _ = std::fs::remove_file(&new);
        format!("Snowkite cannot be replaced where it is ({why}): this account must be able to write in its folder")
    })?;
    Ok(Staged::AppImage { app: app.to_path_buf(), new, sha512: sha512.to_owned(), old })
}

/// The new app is whole and meets what macOS holds this one to: its identifier and its signing team.
fn signed_alike(app: &Path, new: &Path) -> Result<(), String> {
    let requirements = said("/usr/bin/codesign", &["--display".as_ref(), "--requirements".as_ref(), "-".as_ref(), app.as_os_str()]);
    let requirement = requirements
        .ok()
        .and_then(|text| text.lines().find_map(|line| line.trim_start_matches("# ").strip_prefix("designated => ").map(str::to_owned)))
        .ok_or("this Snowkite has no signature to check against: install it again by hand")?;
    let test = format!("--test-requirement=={requirement}");
    said("/usr/bin/codesign", &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), test.as_ref(), new.as_os_str()])
        .map(drop)
        .map_err(|why| format!("the signature is not this app's: {why}"))
}

fn bundle_version(app: &Path) -> Option<String> {
    let plist = app.join("Contents/Info.plist");
    let version = said("/usr/bin/plutil", &["-extract".as_ref(), "CFBundleShortVersionString".as_ref(), "raw".as_ref(), plist.as_os_str()]).ok()?;
    Some(version.trim().to_owned())
}

/// What a tool of the system prints; what it complains of when it fails.
fn said<A: AsRef<std::ffi::OsStr>>(program: &str, args: &[A]) -> Result<String, String> {
    let done = Command::new(program).args(args).stdin(Stdio::null()).output().map_err(|why| why.to_string())?;
    if done.status.success() { Ok(String::from_utf8_lossy(&done.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&done.stderr).trim().to_owned()) }
}

/// What the Electron app starts its installer with: silent, over the installed app, and started again or not.
fn installer_args(restart: bool) -> &'static [&'static str] {
    if restart { &["--updated", "/S", "--force-run"] } else { &["--updated", "/S"] }
}

/// Checks once more, then replaces the app.
fn apply(staged: &Staged, restart: bool) -> Result<(), String> {
    match staged {
        Staged::Mac { app, new, version } => {
            // someone may have installed by hand since
            if !bundle_version(app).is_some_and(|installed| newer(version, &installed)) {
                return Err("the installed app is not older than the update any more".into());
            }
            signed_alike(app, new)?;
            // one move: there is a whole app at this place at every moment. The old one is removed at the next start.
            exchange(new, app).map_err(|why| format!("the app cannot be replaced: {why}"))
        }
        Staged::Windows { installer, sha512 } => {
            if !sum(installer).is_ok_and(|sum| &sum == sha512) {
                return Err("the installer's checksum is not the release's any more".into());
            }
            let mut command = Command::new(installer);
            command.args(installer_args(restart));
            detached(&mut command);
            command.spawn().map(drop).map_err(|why| format!("the installer could not start: {why}"))
        }
        Staged::AppImage { app, new, sha512, old } => {
            if !stamp(app).is_ok_and(|now| &now == old) {
                return Err("the installed app is not the one that was running any more".into());
            }
            if !sum(new).is_ok_and(|sum| &sum == sha512) {
                return Err("the update's checksum is not the release's any more".into());
            }
            std::fs::rename(new, app).map_err(|why| format!("the app cannot be replaced: {why}"))
        }
    }
}

#[cfg(target_os = "macos")]
fn exchange(one: &Path, other: &Path) -> std::io::Result<()> {
    use std::ffi::{CString, c_char, c_int, c_uint};
    use std::os::unix::ffi::OsStrExt;

    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    const RENAME_SWAP: c_uint = 2;
    let c = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (one, other) = (c(one)?, c(other)?);
    // SAFETY: two NUL-terminated paths that live through the call, which keeps neither
    let done = unsafe { renamex_np(one.as_ptr(), other.as_ptr(), RENAME_SWAP) };
    if done == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(not(target_os = "macos"))]
fn exchange(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
fn no_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashing over the app
    command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn no_console(_: &mut Command) {}

#[cfg(windows)]
fn detached(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: the installer outlives the app it replaces
    command.creation_flags(0x0000_0008 | 0x0000_0200);
}

#[cfg(not(windows))]
fn detached(_: &mut Command) {}
