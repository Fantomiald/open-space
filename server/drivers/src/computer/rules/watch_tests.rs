use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::LocalSet;
use tokio::time::sleep;

use crate::base::environment::{self, Environment};
use crate::base::json::stringify;

use super::gate::{Bounds, Front, Reading, ScreenWindow};
use super::watch::{ComputerWatch, WATCH_SCRIPT, shown_name, watch_command};
use shared::types::ComputerApp;

const TEXT_EDIT: &str = "com.apple.TextEdit";

fn reading() -> Reading {
    Reading {
        at: 1000.0,
        front: Some(Front { pid: 7, bundle_id: TEXT_EDIT.into(), name: "TextEdit".into() }),
        windows: vec![ScreenWindow {
            id: 41,
            pid: 7,
            bundle_id: TEXT_EDIT.into(),
            owner: "TextEdit".into(),
            layer: 0,
            bounds: Bounds { x: 0.0, y: 30.0, width: 400.0, height: 300.0 },
        }],
        secure: false,
        idle_ms: 40.0,
    }
}

/// `reading()` as the program writes it
fn line() -> Value {
    json!({
        "at": 1000, "front": { "pid": 7, "bundleId": TEXT_EDIT, "name": "TextEdit" },
        "windows": [{ "id": 41, "pid": 7, "bundleId": TEXT_EDIT, "owner": "TextEdit", "layer": 0, "bounds": { "x": 0, "y": 30, "width": 400, "height": 300 } }],
        "secure": false, "idleMs": 40,
    })
}

/// `line()` with one of its fields changed
fn with(key: &str, value: Value) -> String {
    let mut line = line();
    line[key] = value;
    line.to_string()
}

fn without(key: &str) -> String {
    let mut line = line();
    line.as_object_mut().unwrap().remove(key);
    line.to_string()
}

type Seen = Rc<RefCell<Vec<Option<Reading>>>>;

/// A folder holding a program of this node code: `out` writes to its standard output, and it stays until it is killed,
/// even with nobody left to read it.
fn program(code: &str) -> (TempDir, Environment) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("watch.mjs");
    let prelude = "const out = (text, then) => process.stdout.write(text, then);\nprocess.stdout.on('error', () => {});\nsetInterval(() => {}, 1000);";
    std::fs::write(&file, format!("{prelude}\n{code}\n")).unwrap();
    let mut env = environment::current();
    env.insert("OFFICE_COMPUTER_WATCH".into(), file.to_str().unwrap().into());
    (folder, env)
}

/// A started watch of this program, and every reading it has called back with.
fn watching(code: &str) -> (ComputerWatch, Seen, TempDir) {
    let (folder, env) = program(code);
    let seen = Seen::default();
    let kept = seen.clone();
    let watch = ComputerWatch::new(move |reading| kept.borrow_mut().push(reading.cloned()), env);
    watch.start();
    (watch, seen, folder)
}

fn writing(lines: &[String]) -> String {
    format!("out({});", stringify(&format!("{}\n", lines.join("\n"))))
}

async fn until(mut done: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "timed out");
        sleep(Duration::from_millis(10)).await;
    }
}

/// Asked of node, the same on both systems. A process that ended and was not waited for still counts.
fn alive(pid: f64) -> bool {
    Command::new("node").args(["-e", "process.kill(+process.argv[1], 0)", &stringify(&pid)]).stderr(Stdio::null()).status().unwrap().success()
}

/// What a program writes forever, with its own pid as the time of each reading.
fn ticking() -> String {
    format!("setInterval(() => out(JSON.stringify({{ ...{}, at: process.pid }}) + '\\n'), 5);", line())
}

/// turns each line into a reading
#[tokio::test]
async fn turns_each_line_into_a_reading() {
    LocalSet::new()
        .run_until(async {
            let second = json!({ "at": 1200, "front": null, "windows": line()["windows"], "secure": false, "idleMs": 40 });
            let (watch, seen, _folder) = watching(&writing(&[line().to_string(), second.to_string()]));
            until(|| seen.borrow().len() == 2).await;
            let second = Reading { at: 1200.0, front: None, ..reading() };
            assert_eq!(*seen.borrow(), [Some(reading()), Some(second.clone())]);
            assert_eq!(watch.last(), Some(second));
        })
        .await;
}

/// puts a line cut in two back together
#[tokio::test]
async fn puts_a_line_cut_in_two_back_together() {
    LocalSet::new()
        .run_until(async {
            let line = format!("{}\n", line());
            let (start, rest) = line.split_at(line.len() / 2);
            let (_watch, seen, _folder) = watching(&format!("out({}); setTimeout(() => out({}), 50);", stringify(&start), stringify(&rest)));
            until(|| !seen.borrow().is_empty()).await;
            sleep(Duration::from_millis(100)).await;
            assert_eq!(*seen.borrow(), [Some(reading())]);
        })
        .await;
}

/// gives null for a line it cannot read
#[tokio::test]
async fn gives_nothing_for_a_line_it_cannot_read() {
    LocalSet::new()
        .run_until(async {
            let mut window = line()["windows"][0].clone();
            window.as_object_mut().unwrap().remove("id");
            let broken = [
                "not json".to_owned(),
                "{}".to_owned(),
                with("secure", json!(0)),
                without("idleMs"),
                with("front", json!({ "pid": 7 })),
                // left out is not the same as null: no app in front is said
                without("front"),
                with("windows", json!([{ "pid": 7 }])),
                with("windows", json!([{ "id": 41 }])),
                with("windows", json!([window])),
            ];
            let mut lines = vec![line().to_string()];
            lines.extend(broken.iter().cloned());
            let (watch, seen, _folder) = watching(&writing(&lines));
            until(|| seen.borrow().len() == broken.len() + 1).await;
            assert_eq!(seen.borrow()[1..], vec![None; broken.len()]);
            assert_eq!(watch.last(), None);
        })
        .await;
}

/// gives null once the process is dead
#[tokio::test]
async fn gives_nothing_once_the_program_is_dead() {
    LocalSet::new()
        .run_until(async {
            let (watch, seen, _folder) = watching(&format!("out({}, () => process.exit(1));", stringify(&format!("{}\n", line()))));
            until(|| seen.borrow().len() == 2).await;
            assert_eq!(*seen.borrow(), [Some(reading()), None]);
            assert_eq!(watch.last(), None);
            // and it can be started again
            watch.start();
            until(|| seen.borrow().len() == 4).await;
            assert_eq!(seen.borrow()[2], Some(reading()));
        })
        .await;
}

/// gives null when the program cannot be started
#[tokio::test]
async fn gives_nothing_when_the_program_cannot_be_started() {
    LocalSet::new()
        .run_until(async {
            let folder = tempfile::tempdir().unwrap();
            let env = Environment::from([("OFFICE_COMPUTER_WATCH".into(), folder.path().join("absent").to_str().unwrap().into())]);
            let seen = Seen::default();
            let kept = seen.clone();
            let watch = ComputerWatch::new(move |reading| kept.borrow_mut().push(reading.cloned()), env);
            watch.start();
            // said later, as a program that ends is: never from within start
            assert!(seen.borrow().is_empty());
            until(|| seen.borrow().len() == 1).await;
            assert_eq!(*seen.borrow(), [None]);
            assert_eq!(watch.last(), None);
        })
        .await;
}

/// leaves no process once stopped, calls back no more, and starts again
#[tokio::test]
async fn leaves_no_process_once_stopped_and_starts_again() {
    LocalSet::new()
        .run_until(async {
            let (watch, seen, _folder) = watching(&ticking());
            watch.start(); // already running: no second process
            until(|| seen.borrow().len() > 2).await;
            let pids: Vec<f64> = seen.borrow().iter().map(|each| each.as_ref().unwrap().at).collect();
            let pid = pids[0];
            assert!(pids.iter().all(|&each| each == pid), "{pids:?}");
            assert!(alive(pid));
            watch.stop();
            let count = seen.borrow().len();
            assert_eq!(watch.last(), None);
            until(|| !alive(pid)).await;
            assert_eq!(seen.borrow().len(), count);
            watch.start();
            until(|| watch.last().is_some()).await;
            assert_ne!(watch.last().unwrap().at, pid);
        })
        .await;
}

#[tokio::test]
async fn ends_its_program_when_it_is_dropped() {
    LocalSet::new()
        .run_until(async {
            let (watch, seen, _folder) = watching(&ticking());
            until(|| !seen.borrow().is_empty()).await;
            let pid = watch.last().unwrap().at;
            drop(watch);
            until(|| !alive(pid)).await;
        })
        .await;
}

#[tokio::test]
async fn drops_what_is_left_to_say_once_stopped_by_who_hears_it() {
    LocalSet::new()
        .run_until(async {
            let (_folder, env) = program(&writing(&[line().to_string(), line().to_string(), line().to_string()]));
            let seen = Seen::default();
            let kept = seen.clone();
            let watch = Rc::new_cyclic(|watch: &std::rc::Weak<ComputerWatch>| {
                let watch = watch.clone();
                ComputerWatch::new(
                    move |reading| {
                        kept.borrow_mut().push(reading.cloned());
                        // whoever hears it may ask it anything, and stop it
                        let watch = watch.upgrade().unwrap();
                        assert_eq!(watch.last(), reading.cloned());
                        watch.stop();
                    },
                    env,
                )
            });
            watch.start();
            until(|| !seen.borrow().is_empty()).await;
            sleep(Duration::from_millis(100)).await;
            assert_eq!(seen.borrow().len(), 1);
        })
        .await;
}

/// runs its script with osascript unless another program is named
#[test]
fn runs_its_script_with_osascript_unless_another_program_is_named() {
    let command = |value: Option<&str>| watch_command(&value.map(|value| ("OFFICE_COMPUTER_WATCH".to_owned(), value.to_owned())).into_iter().collect());
    let osascript = ("/usr/bin/osascript".to_owned(), ["-l", "JavaScript", "-e", WATCH_SCRIPT].map(str::to_owned).to_vec());
    assert_eq!(command(None), osascript);
    assert_eq!(command(Some("")), osascript);
    assert_eq!(command(Some("/x/fake")), ("/x/fake".to_owned(), Vec::new()));
    for script in ["/x/fake.js", "/x/fake.mjs", "/x/fake.cjs"] {
        assert_eq!(command(Some(script)), ("node".to_owned(), vec![script.to_owned()]));
    }
}

// --- the script itself runs here against a made up macOS, under node: nothing on this computer is read

const TITLE: &str = "a window title";

/// What the script finds in place of macOS. It ends after TICKS waits, and notes each app it looked up in LOOKED.
const MADE_UP_MAC: &str = r#"
const { appendFileSync, writeSync } = process.getBuiltinModule('node:fs');
Date.now = () => 1000;
const appOf = (pid) => (pid === 7
  ? { isNil: () => false, processIdentifier: 7, bundleIdentifier: 'com.apple.TextEdit', localizedName: 'TextEdit' }
  : { isNil: () => true });
const windowInfo = (pid, owner) => ({
  kCGWindowNumber: pid * 10, kCGWindowOwnerPID: pid, kCGWindowOwnerName: owner, kCGWindowName: TITLE, kCGWindowLayer: 0,
  kCGWindowBounds: { X: 1, Y: 2, Width: 3, Height: 4 },
});
let left = TICKS;
// $('text') gives an object with NSString's methods
const $ = Object.assign((value = '') => ({ toString: () => value, dataUsingEncoding: () => value }), {
  NSFileHandle: { fileHandleWithStandardOutput: { writeData: (data) => writeSync(1, data) } },
  NSUTF8StringEncoding: 4,
  NSRunningApplication: {
    runningApplicationWithProcessIdentifier: (pid) => { appendFileSync(LOOKED, pid + ' '); return appOf(pid); },
  },
  NSWorkspace: { sharedWorkspace: { frontmostApplication: appOf(7) } },
  NSRunLoop: { currentRunLoop: { runUntilDate: () => { left -= 1; if (left === 0) process.exit(0); } } },
  NSDate: { dateWithTimeIntervalSinceNow: (seconds) => seconds },
  IsSecureEventInputEnabled: () => true,
  CGEventSourceSecondsSinceLastEventType: () => 1.5,
  CGWindowListCopyWindowInfo: () => [windowInfo(7, 'TextEdit'), windowInfo(9, 'Window Server')],
});
const same = (value) => value;
const ObjC = { import: same, bindFunction: same, unwrap: same, deepUnwrap: same, castRefToObject: same };
"#;

fn made_up_mac(ticks: i32, looked: &std::path::Path) -> String {
    MADE_UP_MAC.replace("TICKS", &ticks.to_string()).replace("LOOKED", &stringify(&looked.to_str().unwrap())).replace("TITLE", &stringify(&TITLE))
}

/// writes one reading a line, which the watch reads, and never a window title
#[tokio::test]
async fn the_script_writes_one_reading_a_line_and_never_a_title() {
    LocalSet::new()
        .run_until(async {
            let folder = tempfile::tempdir().unwrap();
            let looked = folder.path().join("looked");
            // in a block: the script has names of its own
            let (_watch, seen, _program) = watching(&format!("{}{{{WATCH_SCRIPT}}}", made_up_mac(3, &looked)));
            until(|| seen.borrow().len() == 4).await;
            let bounds = Bounds { x: 1.0, y: 2.0, width: 3.0, height: 4.0 };
            let window = |id, pid, bundle_id: &str, owner: &str| ScreenWindow { id, pid, bundle_id: bundle_id.into(), owner: owner.into(), layer: 0, bounds };
            let expected = Reading {
                at: 1000.0,
                front: Some(Front { pid: 7, bundle_id: TEXT_EDIT.into(), name: "TextEdit".into() }),
                windows: vec![window(70, 7, TEXT_EDIT, "TextEdit"), window(90, 9, "", "Window Server")],
                secure: true,
                idle_ms: 1500.0,
            };
            assert_eq!(seen.borrow()[..3], vec![Some(expected); 3]);
            assert!(!WATCH_SCRIPT.contains("kCGWindowName"));
            assert!(!format!("{:?}", seen.borrow()).contains(TITLE));
            // a bundle id is kept while the app is on screen; one macOS did not give is asked again
            assert_eq!(std::fs::read_to_string(looked).unwrap(), "7 9 9 9 ");
        })
        .await;
}

// --- the name of an app on its card

fn slack(name: &str) -> ComputerApp {
    ComputerApp { bundle_id: "com.tinyspeck.slackmacgap".into(), name: name.into() }
}
fn names(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(shown, file)| ((*shown).to_owned(), (*file).to_owned())).collect()
}

/// is the one macOS opens, in the words of this Mac
#[test]
fn is_the_name_of_the_one_macos_opens() {
    let calculator = ComputerApp { bundle_id: "com.apple.calculator".into(), name: "Calculator".into() };
    assert_eq!(shown_name(&calculator, &names(&[("Calculatrice", "Calculator")])), "Calculatrice");
}

/// says every app that bears the same identifier
#[test]
fn says_every_app_of_the_same_identifier() {
    assert_eq!(shown_name(&slack("Calculator"), &names(&[("Slack", "Slack")])), "Slack / Calculator");
    assert_eq!(shown_name(&slack("Calculator"), &names(&[("Calculator", "Calculator"), ("Slack", "Slack")])), "Calculator / Slack");
    assert_eq!(shown_name(&slack("Slack"), &names(&[("a", "a"), ("b", "b"), ("c", "c"), ("d", "d"), ("e", "e")])), "a / Slack / b / c…");
}

/// adds the identifier when macOS says nothing
#[test]
fn adds_the_identifier_when_macos_says_nothing() {
    assert_eq!(shown_name(&slack("Slack"), &[]), "Slack (com.tinyspeck.slackmacgap)");
}
