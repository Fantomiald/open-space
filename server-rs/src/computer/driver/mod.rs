//! The driver of computer use, and the only module that knows it: Peekaboo (MIT, https://github.com/openclaw/Peekaboo),
//! downloaded from the npm registry to the user's Mac, its archive and its program checked against the expected ones, then
//! run as an MCP server over its stdio. Each call is written from its docs/MCP.md and its tools' source at tag v4.11.0.
//! Whether an action may be done is not decided here: `rules::gate`.
//!
//! Peekaboo keeps a copy of each capture and of what it read in it, under .peekaboo/snapshots of its home, and never
//! removes them: it is given a home of its own in the driver's folder, the picture is removed as soon as it is taken, the
//! rest once its click is done, at the next look, when it stops and at the next start. One driver per folder.
//! OFFICE_COMPUTER_DRIVER names another program to run in its place, as CLAUDE_BIN does: nothing is installed or checked,
//! and what would go to /usr/bin/open goes to that program too, so that a try never touches the Mac.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use tokio::process::Command;

use crate::base::environment::Environment;

use super::rules::gate::{Bounds, ScreenElement};

mod install;
#[cfg(test)]
mod install_tests;
mod peekaboo;
#[cfg(test)]
mod tests;

pub use install::{Https, Registry, driver_installed, install_driver};
pub use peekaboo::start_driver;

const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// Why the driver failed: the download could not reach the network, the install failed or nothing is installed, what was
/// downloaded or installed is not the expected one, the driver refused the call, did not answer it in time, or is not
/// running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverReason {
    Network,
    Install,
    Checksum,
    Refused,
    Timeout,
    Stopped,
}

impl DriverReason {
    /// The word for it, and the key of its text in the user's language.
    pub fn key(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Install => "install",
            Self::Checksum => "checksum",
            Self::Refused => "refused",
            Self::Timeout => "timeout",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverError {
    pub reason: DriverReason,
    pub message: String,
}

impl DriverError {
    pub fn new(reason: DriverReason, message: impl Into<String>) -> Self {
        Self { reason, message: message.into() }
    }
}

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DriverError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Screen,
    Accessibility,
}

impl Permission {
    /// macOS's settings at this permission
    fn pane(self) -> &'static str {
        match self {
            Self::Screen => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            Self::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        }
    }

    /// what `peekaboo permissions request` calls it; the second one is listed with Accessibility by macOS
    fn request(self) -> &'static str {
        match self {
            Self::Screen => "screen-recording",
            Self::Accessibility => "event-synthesizing",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions {
    pub screen: bool,
    pub accessibility: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DriverElement {
    /// what the rules read of it
    pub screen: ScreenElement,
    pub id: String,
    pub role: String,
    pub label: Option<String>,
    pub title: Option<String>,
    pub value: Option<String>,
    /// in the screen's points
    pub bounds: Option<Bounds>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone)]
pub struct Look {
    pub picture: Vec<u8>,
    pub kind: String,
    /// of the picture, in pixels
    pub size: Size,
    /// what the picture shows, in the screen's points
    pub bounds: Bounds,
    /// what a click on this picture names, until the next look
    pub snapshot: String,
    /// None when the driver gave no list, or not all of it: `has_secure_field` then withholds the picture
    pub elements: Option<Vec<DriverElement>>,
}

/// `confirmed` false: the input was sent, and only a new picture tells what it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    pub confirmed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// `x` and `y` in the pixels of the picture of `snapshot`, which the click uses up: look again before the next one.
#[derive(Debug, Clone, PartialEq)]
pub struct Click {
    pub snapshot: String,
    pub x: f64,
    pub y: f64,
    pub button: Button,
    pub double: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// `x` and `y` in the screen's points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scroll {
    pub x: f64,
    pub y: f64,
    pub direction: Direction,
    pub amount: f64,
}

type Answer<'a, T> = LocalBoxFuture<'a, Result<T, DriverError>>;

/// A running driver. Dropping it ends it, as `kill` does.
pub trait Driver {
    /// false once it stopped: start another one
    fn alive(&self) -> bool;
    fn permissions(&self) -> Answer<'_, Permissions>;
    fn look(&self, window_id: i64) -> Answer<'_, Look>;
    fn click(&self, click: Click) -> Answer<'_, Done>;
    fn type_text(&self, window_id: i64, text: String) -> Answer<'_, Done>;
    fn press(&self, window_id: i64, keys: Vec<String>) -> Answer<'_, Done>;
    fn scroll(&self, scroll: Scroll) -> Answer<'_, Done>;
    fn open<'a>(&'a self, bundle_id: &'a str) -> Answer<'a, ()>;
    /// ends it and all it started at once, and fails every call under way
    fn kill(&self);
}

pub struct DriverOptions {
    pub env: Environment,
    /// of the `peekaboo` program of the pinned version; the tests give what their stand-in hashes to
    pub sha256: String,
    /// of the archive of that version, as the registry writes it (base64 of SHA-512)
    pub integrity: String,
    /// how long a call may take
    pub timeout: Duration,
    /// the account's home, where the program would keep its captures if it did not heed its own
    pub home: PathBuf,
    /// where the archive is downloaded from
    pub registry: Rc<dyn Registry>,
}

impl DriverOptions {
    pub fn new(env: Environment) -> Self {
        Self { registry: Rc::new(Https::new(&env)), env, sha256: install::SHA256.to_owned(), integrity: install::INTEGRITY.to_owned(), timeout: CALL_TIMEOUT, home: account_home() }
    }
}

/// As Node's `userInfo().homedir`: the system's accounts say it, whatever HOME holds.
#[cfg(unix)]
fn account_home() -> PathBuf {
    use std::os::unix::ffi::OsStrExt;

    let mut buffer = vec![0; 16 * 1024];
    let mut found = std::ptr::null_mut();
    // SAFETY: a passwd of zeros is an empty one, and getpwuid_r fills it
    let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
    // SAFETY: the pointers are those of `entry`, `buffer` and `found`, with the buffer's length
    let status = unsafe { libc::getpwuid_r(libc::getuid(), &raw mut entry, buffer.as_mut_ptr(), buffer.len(), &raw mut found) };
    if status == 0 && !found.is_null() && !entry.pw_dir.is_null() {
        // SAFETY: a text ended by a zero, in `buffer`, which is still here
        let home = unsafe { std::ffi::CStr::from_ptr(entry.pw_dir) };
        return std::ffi::OsStr::from_bytes(home.to_bytes()).into();
    }
    std::env::home_dir().unwrap_or_default()
}

#[cfg(windows)]
fn account_home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// The computer's own node, by its whole path: the driver is given a PATH that does not lead to it.
fn node(env: &Environment) -> String {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let path = env.iter().find(|(key, _)| key.eq_ignore_ascii_case("PATH")).map(|(_, value)| value.as_str()).unwrap_or_default();
    std::env::split_paths(path).map(|folder| folder.join(name)).find(|file| file.is_file()).and_then(|file| file.to_str().map(str::to_owned)).unwrap_or_else(|| "node".to_owned())
}

/// The command of the program that stands in for Peekaboo, or None.
fn replacement(env: &Environment, args: &[&str]) -> Option<(String, Vec<String>)> {
    let other = env.get("OFFICE_COMPUTER_DRIVER").filter(|other| !other.is_empty())?;
    let args = args.iter().map(|arg| (*arg).to_owned());
    Some(if [".js", ".cjs", ".mjs"].iter().any(|end| other.ends_with(end)) {
        (node(env), std::iter::once(other.clone()).chain(args).collect())
    } else {
        (other.clone(), args.collect())
    })
}

pub fn open_command(env: &Environment, args: &[&str]) -> (String, Vec<String>) {
    let mut open = vec!["open"];
    open.extend(args);
    replacement(env, &open).unwrap_or_else(|| ("/usr/bin/open".to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect()))
}

/// Built from nothing: no variable of the user's, no key. macOS's `open` hands its own to the app it starts, too.
fn bare_environment(env: &Environment) -> Environment {
    let mut bare = Environment::from([("PATH".to_owned(), "/usr/bin:/bin:/usr/sbin:/sbin".to_owned())]);
    let mut kept = vec!["HOME", "TMPDIR"];
    // the stand-in's own folder
    if env.get("OFFICE_COMPUTER_DRIVER").is_some_and(|other| !other.is_empty()) {
        kept.push("FAKE_COMPUTER");
        // what Node adds by itself on Windows, without which the stand-in does not start there
        if cfg!(windows) {
            kept.extend(["SystemRoot", "SystemDrive", "TEMP", "USERPROFILE", "WINDIR"]);
        }
    }
    for name in kept {
        if let Some(value) = env.get(name) {
            bare.insert(name.to_owned(), value.clone());
        }
    }
    bare
}

/// None of the user's Peekaboo settings either.
fn driver_environment(folder: &Path, env: &Environment) -> Environment {
    let home = peekaboo::home_in(folder).to_string_lossy().into_owned();
    let mut driver = bare_environment(env);
    for (name, value) in [
        // where Foundation puts the home folder, and so the captures
        ("HOME", home.clone()),
        ("CFFIXED_USER_HOME", home),
        ("PEEKABOO_ALLOW_TOOLS", "see,click,type,press,scroll,move,permissions".to_owned()),
        ("PEEKABOO_NO_REMOTE", "1".to_owned()),
        ("PEEKABOO_AI_PROVIDERS", String::new()),
        ("PEEKABOO_CONFIG_DIR", folder.join("config").to_string_lossy().into_owned()),
        ("PEEKABOO_CONFIG_DISABLE_MIGRATION", "1".to_owned()),
    ] {
        driver.insert(name.to_owned(), value);
    }
    driver
}

/// The command that runs the program with `args`, once it was checked.
async fn program_command(folder: &Path, args: &[&str], options: &DriverOptions) -> Result<(String, Vec<String>), DriverError> {
    if let Some(other) = replacement(&options.env, args) {
        return Ok(other);
    }
    install::fit(folder, &options.sha256).await?;
    Ok((install::program_in(folder).to_string_lossy().into_owned(), args.iter().map(|arg| (*arg).to_owned()).collect()))
}

/// Runs a command to its end; `failure` says what did not happen.
async fn perform((program, args): (String, Vec<String>), env: Environment, failure: &str) -> Result<(), DriverError> {
    let mut command = Command::new(&program);
    command.args(&args).env_clear().envs(env).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let why = match tokio::time::timeout(CALL_TIMEOUT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => return Ok(()),
        Ok(Ok(output)) => format!("Command failed: {program} {}\n{}", args.join(" "), String::from_utf8_lossy(&output.stderr)),
        Ok(Err(error)) => format!("spawn {program}: {error}"),
        Err(_) => format!("Command failed: {program} {}: no answer in {} s.", args.join(" "), CALL_TIMEOUT.as_secs()),
    };
    Err(DriverError::new(DriverReason::Refused, format!("{failure} {}", why.trim())))
}

/// Makes macOS ask for a permission. Only from a click of the user.
pub async fn ask_permission(folder: &Path, permission: Permission, options: &DriverOptions) -> Result<(), DriverError> {
    let command = program_command(folder, &["permissions", "request", permission.request()], options).await?;
    perform(command, driver_environment(folder, &options.env), "The permission could not be asked.").await
}

/// Opens macOS's settings at a permission. Only from a click of the user.
pub async fn open_pane(permission: Permission, options: &DriverOptions) -> Result<(), DriverError> {
    perform(open_command(&options.env, &[permission.pane()]), bare_environment(&options.env), "The settings could not be opened.").await
}
