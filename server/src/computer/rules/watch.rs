//! Snowkite's own eyes on the Mac, apart from the driver: a program that writes one JSON line per tick, what is in front,
//! the windows on screen, whether a password field has the focus and how long the user has not touched anything. The rules
//! (`gate`) judge each action on the last one. It only looks, and needs no permission of macOS. What a card shows of an app,
//! its names and its icon, is asked of macOS here too.

use std::cell::RefCell;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use shared::types::ComputerApp;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::json;
use crate::base::lines::Lines;
use crate::base::text;

use super::gate::Reading;

/// The watcher itself, in JavaScript for Automation. It never takes the windows' titles. The wait between two ticks runs
/// the run loop: after a plain sleep, the app in front would never change.
///
/// ponytail: what CoreGraphics hands over is not released by hand; the process only lives while a session has the mouse.
pub const WATCH_SCRIPT: &str = r#"
ObjC.import('CoreGraphics');
ObjC.import('AppKit');
ObjC.bindFunction('IsSecureEventInputEnabled', ['bool', []]);
ObjC.bindFunction('CGEventSourceSecondsSinceLastEventType', ['double', ['int', 'unsigned int']]);
const HARDWARE = 1, ANY_INPUT = 0xffffffff;
const out = $.NSFileHandle.fileHandleWithStandardOutput;
const bundleOf = (app) => (app.isNil() ? '' : ObjC.unwrap(app.bundleIdentifier) || '');
let bundles = new Map();
for (;;) {
  const kept = new Map();
  const windows = (ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1 | 16, 0))) || []).map((each) => {
    const pid = each.kCGWindowOwnerPID;
    const bundleId = bundles.get(pid) || bundleOf($.NSRunningApplication.runningApplicationWithProcessIdentifier(pid));
    // kept while the app has a window: its number may go to another one later
    if (bundleId) kept.set(pid, bundleId);
    const at = each.kCGWindowBounds;
    return { id: each.kCGWindowNumber, pid, bundleId, owner: each.kCGWindowOwnerName || '', layer: each.kCGWindowLayer, bounds: { x: at.X, y: at.Y, width: at.Width, height: at.Height } };
  });
  bundles = kept;
  const app = $.NSWorkspace.sharedWorkspace.frontmostApplication;
  const front = app.isNil() ? null : { pid: app.processIdentifier, bundleId: bundleOf(app), name: ObjC.unwrap(app.localizedName) || '' };
  const idleMs = Math.round($.CGEventSourceSecondsSinceLastEventType(HARDWARE, ANY_INPUT) * 1000);
  const line = JSON.stringify({ at: Date.now(), front, windows, secure: $.IsSecureEventInputEnabled(), idleMs });
  out.writeData($(line + '\n').dataUsingEncoding($.NSUTF8StringEncoding));
  $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.2));
}
"#;

/// Every app macOS knows under a bundle id, the one it opens first: the name it shows, then the file's.
const NAMES_SCRIPT: &str = r#"
ObjC.import('AppKit');
function run([bundleId]) {
  const apps = $.NSWorkspace.sharedWorkspace;
  const first = apps.URLForApplicationWithBundleIdentifier(bundleId);
  if (first.isNil()) return '[]';
  const paths = [first, ...ObjC.unwrap(apps.URLsForApplicationsWithBundleIdentifier(bundleId))].map((url) => ObjC.unwrap(url.path));
  const short = (name) => name.replace(/\.app$/i, '');
  return JSON.stringify([...new Set(paths)].map((path) => [short(ObjC.unwrap($.NSFileManager.defaultManager.displayNameAtPath(path))), short(path.split('/').pop())]));
}
"#;

/// The icon of the app macOS opens under a bundle id, as the Finder draws it: a PNG in base64.
const ICON_SCRIPT: &str = r#"
ObjC.import('AppKit');
function run([bundleId]) {
  const apps = $.NSWorkspace.sharedWorkspace;
  const app = apps.URLForApplicationWithBundleIdentifier(bundleId);
  if (app.isNil()) return '';
  const side = 128;
  const picture = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, side, side, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0);
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(picture));
  apps.iconForFile(app.path).drawInRect($.NSMakeRect(0, 0, side, side));
  return ObjC.unwrap(picture.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()).base64EncodedStringWithOptions(0));
}
"#;

const ASK: Duration = Duration::from_secs(3);
const MAX_NAMES: usize = 4;

/// What a card calls an app: the name of the one macOS opens under its bundle id, then of any other that bears the same id
/// (`names`, from NAMES_SCRIPT). An app can take the id of another one: a yes counts for the id, so the card says them all.
pub fn shown_name(app: &ComputerApp, names: &[(String, String)]) -> String {
    let Some((first, _)) = names.first() else { return format!("{} ({})", app.name, app.bundle_id) };
    let known = names.iter().any(|(shown, file)| *shown == app.name || *file == app.name);
    let mut all: Vec<&str> = Vec::new();
    for name in [first].into_iter().chain((!known).then_some(&app.name)).chain(names.iter().map(|(shown, _)| shown)) {
        if !all.contains(&name.as_str()) {
            all.push(name);
        }
    }
    if all.len() > MAX_NAMES { format!("{}…", all[..MAX_NAMES].join(" / ")) } else { all.join(" / ") }
}

/// What one of these scripts says of a bundle id; nothing in the tests, which ask nothing of the Mac.
async fn ask_mac(script: &str, bundle_id: &str, env: &Environment) -> Option<String> {
    let tried = env.get("OFFICE_COMPUTER_WATCH").is_some_and(|other| !other.is_empty());
    let plain = !bundle_id.is_empty() && bundle_id.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'));
    if tried || !plain {
        return None;
    }
    let mut command = Command::new("/usr/bin/osascript");
    command.args(["-l", "JavaScript", "-e", script, "--", bundle_id]).env_clear().envs(env).stdin(Stdio::null()).kill_on_drop(true);
    let output = timeout(ASK, command.output()).await.ok()?.ok()?;
    output.status.success().then(|| text::trim(&String::from_utf8_lossy(&output.stdout)).to_owned()).filter(|said| !said.is_empty())
}

/// The names NAMES_SCRIPT gives; none when macOS does not say, nor in the tests.
pub async fn app_names(bundle_id: String, env: Environment) -> Vec<(String, String)> {
    ask_mac(NAMES_SCRIPT, &bundle_id, &env).await.and_then(|said| serde_json::from_str(&said).ok()).unwrap_or_default()
}

/// The app's icon, None when macOS has none.
pub async fn app_icon(bundle_id: String, env: Environment) -> Option<Vec<u8>> {
    STANDARD.decode(ask_mac(ICON_SCRIPT, &bundle_id, &env).await?).ok()
}

/// OFFICE_COMPUTER_WATCH names another program, for the tests. One in JavaScript runs on the computer's own node.
pub fn watch_command(env: &Environment) -> (String, Vec<String>) {
    let Some(other) = env.get("OFFICE_COMPUTER_WATCH").filter(|other| !other.is_empty()) else {
        return ("/usr/bin/osascript".to_owned(), ["-l", "JavaScript", "-e", WATCH_SCRIPT].map(str::to_owned).to_vec());
    };
    if [".js", ".cjs", ".mjs"].iter().any(|end| other.ends_with(end)) { ("node".to_owned(), vec![other.clone()]) } else { (other.clone(), Vec::new()) }
}

/// The line as a reading; none when anything of it is missing: the rules then refuse.
fn parse(line: &str) -> Option<Reading> {
    Reading::deserialize(json::parse(line)?).ok()
}

pub struct ComputerWatch {
    shared: Rc<Shared>,
    env: Environment,
}

type OnReading = Box<dyn Fn(Option<&Reading>)>;

/// What the watch and the task that reads its program both hold.
struct Shared {
    on_reading: OnReading,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// the program running: which start it is, and its child, none when it could not be started. Dropping the child kills it
    running: Option<(u64, Option<Child>)>,
    starts: u64,
    reading: Option<Reading>,
}

impl ComputerWatch {
    /// `on_reading` gets each line as it comes, and none when one cannot be read or the program ends by itself.
    pub fn new(on_reading: impl Fn(Option<&Reading>) + 'static, env: Environment) -> Self {
        Self { shared: Rc::new(Shared { on_reading: Box::new(on_reading), state: RefCell::default() }), env }
    }

    /// On the server's LocalSet: the lines are read by a task of its own.
    pub fn start(&self) {
        let mut state = self.shared.state.borrow_mut();
        if state.running.is_some() {
            return;
        }
        state.starts += 1;
        let start = state.starts;
        let (program, args) = watch_command(&self.env);
        let mut command = Command::new(program);
        command.args(args).env_clear().envs(&self.env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        let mut child = command.spawn().ok();
        let stdout = child.as_mut().and_then(|child| child.stdout.take());
        state.running = Some((start, child));
        tokio::task::spawn_local(follow(self.shared.clone(), start, stdout));
    }

    pub fn stop(&self) {
        self.shared.forget();
    }

    /// The last line's reading; none when it could not be read or nothing runs. Its age is the rules' to check.
    pub fn last(&self) -> Option<Reading> {
        self.shared.state.borrow().reading.clone()
    }
}

impl Drop for ComputerWatch {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Shared {
    /// Whether the program of this start is still the one listened to.
    fn runs(&self, start: u64) -> bool {
        self.state.borrow().running.as_ref().is_some_and(|(running, _)| *running == start)
    }

    fn forget(&self) {
        let mut state = self.state.borrow_mut();
        state.running = None;
        state.reading = None;
    }

    fn tell(&self, reading: Option<Reading>) {
        self.state.borrow_mut().reading.clone_from(&reading);
        // nothing borrowed: whoever hears it may ask the watch anything, and stop it
        (self.on_reading)(reading.as_ref());
    }
}

/// Reads the program of this start until it ends. One that closes its output has ended for us, and is killed. None as
/// `stdout` is one that could not be started: it is said the same way, after `start` has returned.
async fn follow(shared: Rc<Shared>, start: u64, stdout: Option<ChildStdout>) {
    if let Some(stdout) = stdout {
        let mut lines = Lines::new(BufReader::new(stdout));
        while let Ok(Some(line)) = lines.next().await {
            // what a stopped one had still to say is dropped
            if !shared.runs(start) {
                return;
            }
            shared.tell(parse(&line));
        }
    }
    if shared.runs(start) {
        shared.forget();
        shared.tell(None);
    }
}
