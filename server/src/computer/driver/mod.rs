//! The driver of computer use, and the only module that knows it: Cua Driver (MIT, https://github.com/trycua/cua),
//! downloaded from its release on GitHub to the user's Mac, its archive and its program checked against the expected ones,
//! then run as an MCP server over its stdio. Each call is written from its tools' schemas at the pinned version. Whether an
//! action may be done is not decided here: `rules::gate`.
//!
//! OFFICE_COMPUTER_DRIVER names another program to run in its place, as CLAUDE_BIN does: nothing is installed or checked,
//! and what would go to macOS's own programs goes to that program too, so that a try never touches the Mac.

use std::fmt;
use std::path::Path;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use tokio::process::Command;

use crate::base::environment::Environment;
use crate::base::text;

use super::rules::gate::{Bounds, ScreenElement, driver_keys};

mod cua;
mod install;
#[cfg(test)]
mod install_tests;
#[cfg(test)]
mod tests;

pub use cua::start_driver;
pub(crate) use install::Pipe;
pub use install::{Download, Https, Release, driver_installed, install_driver};

const CALL_TIMEOUT: Duration = Duration::from_secs(20);
/// of macOS's own programs
const ASK_TIMEOUT: Duration = Duration::from_secs(20);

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
    /// what the program that stands in for the driver is told
    fn word(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Accessibility => "accessibility",
        }
    }

    /// macOS's settings at this permission
    fn pane(self) -> &'static str {
        match self {
            Self::Screen => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            Self::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        }
    }

    /// makes macOS ask for it
    fn request(self) -> &'static str {
        match self {
            Self::Screen => {
                "
ObjC.import('CoreGraphics');
ObjC.bindFunction('CGRequestScreenCaptureAccess', ['bool', []]);
$.CGRequestScreenCaptureAccess();
"
            }
            Self::Accessibility => {
                "
ObjC.import('ApplicationServices');
ObjC.bindFunction('AXIsProcessTrustedWithOptions', ['bool', ['id']]);
$.AXIsProcessTrustedWithOptions($({ AXTrustedCheckOptionPrompt: true }));
"
            }
        }
    }
}

/// What the driver cannot do, asked of macOS itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacScript {
    /// starts an app hidden and keeps it so while it settles: some put themselves in front as they start
    Start,
    /// shows an app that was hidden, without bringing it to the front
    Show,
    /// leaves the agent's screen touching the others by a corner only: the user's pointer does not wander there
    Corner,
}

impl MacScript {
    fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Show => "show",
            Self::Corner => "corner",
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::Start => {
                r#"
ObjC.import('AppKit');
function run([bundleId]) {
  const TICK_S = 0.01, SETTLED_MS = 1200, LIMIT_MS = 10000;
  const find = () => ObjC.unwrap($.NSRunningApplication.runningApplicationsWithBundleIdentifier(bundleId))[0];
  if (find()) return String(find().processIdentifier);
  $.NSTask.launchedTaskWithLaunchPathArguments('/usr/bin/open', $(['-g', '-j', '-b', bundleId]));
  const limit = Date.now() + LIMIT_MS;
  let quietSince = null;
  while (Date.now() < limit && (quietSince === null || Date.now() - quietSince < SETTLED_MS)) {
    $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(TICK_S));
    const app = find();
    if (!app) continue;
    if (app.active || !app.hidden) {
      app.hide;
      quietSince = null;
    }
    if (app.finishedLaunching && quietSince === null) quietSince = Date.now();
  }
  return find() ? String(find().processIdentifier) : '';
}
"#
            }
            Self::Show => {
                r"
ObjC.import('AppKit');
function run([pid]) {
  const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(pid));
  if (!app.isNil() && app.hidden) app.unhide;
}
"
            }
            Self::Corner => {
                r"
ObjC.import('CoreGraphics');
ObjC.import('AppKit');
ObjC.bindFunction('CGBeginDisplayConfiguration', ['int', ['void**']]);
ObjC.bindFunction('CGConfigureDisplayOrigin', ['int', ['void*', 'unsigned int', 'int', 'int']]);
ObjC.bindFunction('CGCompleteDisplayConfiguration', ['int', ['void*', 'unsigned int']]);
function run([id]) {
  const FOR_SESSION = 1;
  const others = ObjC.unwrap($.NSScreen.screens).map((screen) => screen.deviceDescription.objectForKey('NSScreenNumber').intValue)
    .filter((each) => each !== Number(id)).map((each) => $.CGDisplayBounds(each));
  const right = Math.max(...others.map(({ origin, size }) => origin.x + size.width));
  const bottom = Math.max(...others.map(({ origin, size }) => origin.y + size.height));
  const config = Ref();
  $.CGBeginDisplayConfiguration(config);
  $.CGConfigureDisplayOrigin(config[0], Number(id), right, bottom);
  $.CGCompleteDisplayConfiguration(config[0], FOR_SESSION);
}
"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions {
    pub screen: bool,
    pub accessibility: bool,
}

/// The middle of an element, or the point of a click, in the pixels of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DriverElement {
    /// what the rules read of it
    pub screen: ScreenElement,
    pub id: String,
    pub label: String,
    pub value: String,
    pub url: String,
    pub actionable: bool,
    /// the middle of it
    pub at: Option<Point>,
}

/// A window of an app, which the driver acts in wherever it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub pid: i64,
    pub window_id: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppWindow {
    pub id: i64,
    pub title: String,
    pub layer: i64,
    pub bounds: Bounds,
}

/// Each keeps its own pictures and elements: a look for the viewers leaves the agent's usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Looker {
    Agent,
    Viewers,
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
    /// what a click on a point of this picture names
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

impl Button {
    pub fn word(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }
}

/// An element of the last look, or a point of its picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Spot {
    Element(String),
    Point { snapshot: String, x: f64, y: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Click {
    pub spot: Spot,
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

impl Direction {
    pub fn word(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// `x` and `y` in the pixels of the picture.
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
    fn look(&self, target: Target, looker: Looker) -> Answer<'_, Look>;
    fn elements(&self, target: Target) -> Answer<'_, Option<Vec<DriverElement>>>;
    fn click(&self, target: Target, click: Click) -> Answer<'_, Done>;
    fn set_value(&self, target: Target, element: String, value: String) -> Answer<'_, Done>;
    fn type_text(&self, target: Target, text: String) -> Answer<'_, Done>;
    fn press(&self, target: Target, chord: String) -> Answer<'_, Done>;
    fn scroll(&self, target: Target, scroll: Scroll) -> Answer<'_, Done>;
    /// starts the app, still hidden, or finds it running, without bringing it to the front: its process
    fn open<'a>(&'a self, bundle_id: &'a str) -> Answer<'a, i64>;
    /// the main window of an app, on screen or not: minimized, hidden or on another desktop
    fn main_window(&self, pid: i64) -> Answer<'_, Option<Target>>;
    fn windows(&self, pid: i64) -> Answer<'_, Vec<AppWindow>>;
    fn set_frame(&self, target: Target, bounds: Bounds) -> Answer<'_, ()>;
    /// shows an app that was hidden, without bringing it to the front
    fn show(&self, pid: i64) -> Answer<'_, ()>;
    /// the screen nobody sees, for the windows the agent uses: none when there is none
    fn agent_screen(&self) -> Answer<'_, Option<Bounds>>;
    fn add_agent_screen(&self, size: Size) -> Answer<'_, Bounds>;
    fn remove_agent_screen(&self) -> Answer<'_, ()>;
    /// ends it and all it started at once, and fails every call under way
    fn kill(&self);
}

pub struct DriverOptions {
    pub env: Environment,
    /// the pinned release for this Mac, none for a processor it has no program for; the tests give their own
    pub release: Option<Release>,
    /// where the archive is downloaded from
    pub download: Rc<dyn Download>,
    /// how long a call may take
    pub timeout: Duration,
}

impl DriverOptions {
    pub fn new(env: Environment) -> Self {
        Self { download: Rc::new(Https::new(&env)), env, release: install::release_for(std::env::consts::ARCH), timeout: CALL_TIMEOUT }
    }
}

/// The computer's own node, by its whole path: the driver is given a PATH that does not lead to it.
fn node(env: &Environment) -> String {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let path = env.iter().find(|(key, _)| key.eq_ignore_ascii_case("PATH")).map(|(_, value)| value.as_str()).unwrap_or_default();
    std::env::split_paths(path).map(|folder| folder.join(name)).find(|file| file.is_file()).and_then(|file| file.to_str().map(str::to_owned)).unwrap_or_else(|| "node".to_owned())
}

/// The command of the program that stands in for the driver, or None.
fn replacement(env: &Environment, args: &[&str]) -> Option<(String, Vec<String>)> {
    let other = env.get("OFFICE_COMPUTER_DRIVER").filter(|other| !other.is_empty())?;
    let args = args.iter().map(|arg| (*arg).to_owned());
    Some(if [".js", ".cjs", ".mjs"].iter().any(|end| other.ends_with(end)) {
        (node(env), std::iter::once(other.clone()).chain(args).collect())
    } else {
        (other.clone(), args.collect())
    })
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

pub fn open_command(env: &Environment, args: &[&str]) -> (String, Vec<String>) {
    let mut open = vec!["open"];
    open.extend(args);
    replacement(env, &open).unwrap_or_else(|| ("/usr/bin/open".to_owned(), owned(args)))
}

pub fn ask_command(env: &Environment, permission: Permission) -> (String, Vec<String>) {
    replacement(env, &["permissions", permission.word()]).unwrap_or_else(|| ("/usr/bin/osascript".to_owned(), owned(&["-l", "JavaScript", "-e", permission.request()])))
}

pub fn mac_command(env: &Environment, script: MacScript, argument: &str) -> (String, Vec<String>) {
    replacement(env, &[script.word(), argument]).unwrap_or_else(|| ("/usr/bin/osascript".to_owned(), owned(&["-l", "JavaScript", "-e", script.source(), "--", argument])))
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

/// Runs a command to its end, for what it printed; `failure` says what did not happen.
async fn perform((program, args): (String, Vec<String>), env: Environment, failure: &str) -> Result<String, DriverError> {
    let mut command = Command::new(&program);
    command.args(&args).env_clear().envs(env).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let why = match tokio::time::timeout(ASK_TIMEOUT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => return Ok(text::trim(&String::from_utf8_lossy(&output.stdout)).to_owned()),
        Ok(Ok(output)) => format!("Command failed: {program} {}\n{}", args.join(" "), String::from_utf8_lossy(&output.stderr)),
        Ok(Err(error)) => format!("spawn {program}: {error}"),
        Err(_) => format!("Command failed: {program} {}: no answer in {} s.", args.join(" "), ASK_TIMEOUT.as_secs()),
    };
    Err(DriverError::new(DriverReason::Refused, format!("{failure} {}", why.trim())))
}

/// Makes macOS ask for a permission. Only from a click of the user.
pub async fn ask_permission(permission: Permission, options: &DriverOptions) -> Result<(), DriverError> {
    perform(ask_command(&options.env, permission), bare_environment(&options.env), "The permission could not be asked.").await.map(drop)
}

/// Opens macOS's settings at a permission. Only from a click of the user.
pub async fn open_pane(permission: Permission, options: &DriverOptions) -> Result<(), DriverError> {
    perform(open_command(&options.env, &[permission.pane()]), bare_environment(&options.env), "The settings could not be opened.").await.map(drop)
}

/// Where the installed program runs from.
fn app_in(folder: &Path) -> std::path::PathBuf {
    folder.join("cua-driver")
}
