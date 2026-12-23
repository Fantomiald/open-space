//! Atrium's own eyes on the Mac, apart from the driver: a program that writes one JSON line per tick, what is in front,
//! where the pointer is and whether a password field has the focus. The rules (`gate`) judge each action on the last one.
//! It only looks, and needs no permission of macOS.

use std::cell::RefCell;
use std::process::Stdio;
use std::rc::Rc;

use serde::Deserialize;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdout, Command};

use crate::base::environment::Environment;
use crate::base::json;
use crate::base::lines::Lines;

use super::gate::Reading;

/// The watcher itself, in JavaScript for Automation. It never takes the windows' titles. The wait between two ticks runs
/// the run loop: after a plain sleep, the app in front would never change.
///
/// ponytail: what CoreGraphics hands over is not released by hand; the process only lives while a session has the mouse.
pub const WATCH_SCRIPT: &str = r#"
ObjC.import('CoreGraphics');
ObjC.import('AppKit');
ObjC.bindFunction('IsSecureEventInputEnabled', ['bool', []]);
const out = $.NSFileHandle.fileHandleWithStandardOutput;
const bundleOf = (app) => (app.isNil() ? '' : ObjC.unwrap(app.bundleIdentifier) || '');
let bundles = new Map();
let secureName = ObjC.unwrap($.NSAccessibilityRoleDescription($('AXTextField'), $('AXSecureTextField')));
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
  const screens = $.NSScreen.screens;
  const usable = [];
  for (let index = 0; index < screens.count; index += 1) {
    const { origin, size } = screens.objectAtIndex(index).visibleFrame;
    const height = screens.objectAtIndex(0).frame.size.height;
    usable.push({ x: origin.x, y: height - origin.y - size.height, width: size.width, height: size.height });
  }
  const point = $.CGEventGetLocation($.CGEventCreate($()));
  const line = JSON.stringify({ at: Date.now(), pointer: { x: point.x, y: point.y }, front, windows, usable, secure: $.IsSecureEventInputEnabled(), secureName });
  out.writeData($(line + '\n').dataUsingEncoding($.NSUTF8StringEncoding));
  secureName = undefined;
  $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.2));
}
"#;

/// OFFICE_COMPUTER_WATCH names another program, for the tests. One in JavaScript runs on the computer's own node.
pub fn watch_command(env: &Environment) -> (String, Vec<String>) {
    let Some(other) = env.get("OFFICE_COMPUTER_WATCH").filter(|other| !other.is_empty()) else {
        return ("/usr/bin/osascript".to_owned(), ["-l", "JavaScript", "-e", WATCH_SCRIPT].map(str::to_owned).to_vec());
    };
    if [".js", ".cjs", ".mjs"].iter().any(|end| other.ends_with(end)) { ("node".to_owned(), vec![other.clone()]) } else { (other.clone(), Vec::new()) }
}

/// The line as a reading, and the name of a password field when it gives one; none when anything of the reading is
/// missing: the rules then refuse.
fn parse(line: &str) -> Option<(Reading, Option<String>)> {
    let value = json::parse(line)?;
    let secure_name = value["secureName"].as_str().map(str::to_owned);
    Some((Reading::deserialize(value).ok()?, secure_name))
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
    password_field: String,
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

    /// What this Mac calls a password field, '' until the program said it (`has_secure_field` then withholds the picture).
    pub fn secure_name(&self) -> String {
        self.shared.state.borrow().password_field.clone()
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
        state.password_field.clear();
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
            let (reading, secure_name) = parse(&line).unzip();
            // macOS's name of a password field, given by the first line
            if let Some(secure_name) = secure_name.flatten() {
                shared.state.borrow_mut().password_field = secure_name;
            }
            shared.tell(reading);
        }
    }
    if shared.runs(start) {
        shared.forget();
        shared.tell(None);
    }
}
