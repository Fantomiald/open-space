//! Carried over from main's `computer-driver.test.ts`. Nothing here runs Cua Driver or macOS's own programs:
//! fake-computer.mjs stands for them, on the computer's own node.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::task::LocalSet;
use tokio::time::sleep;

use crate::base::environment::{self, Environment};

use super::*;

pub(super) const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures/fake-computer.mjs");

pub(super) struct Sandbox {
    _root: TempDir,
    pub fake: PathBuf,
    pub bin: PathBuf,
    pub folder: PathBuf,
}

pub(super) fn sandbox() -> Sandbox {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().to_owned();
    let [fake, bin, folder] = ["fake", "bin", "computer"].map(|name| dir.join(name));
    for each in [&fake, &bin] {
        fs::create_dir_all(each).unwrap();
    }
    Sandbox { _root: root, fake, bin, folder }
}

pub(super) fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// The environment of a test: the fake program in place of the driver.
pub(super) fn replaced(at: &Sandbox) -> Environment {
    let mut env = environment::current();
    env.insert("OFFICE_COMPUTER_DRIVER".into(), FAKE.into());
    env.insert("FAKE_COMPUTER".into(), text(&at.fake));
    env
}

impl Sandbox {
    fn screen(&self, value: Value) {
        fs::write(self.fake.join("screen.json"), value.to_string()).unwrap();
    }

    fn actions(&self) -> Vec<Value> {
        let written = fs::read_to_string(self.fake.join("actions.jsonl")).unwrap_or_default();
        written.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// `{ tool, args }` of each action, but the looks
    fn sent(&self) -> Vec<Value> {
        self.actions().iter().filter(|action| action["tool"] != "get_window_state").map(|action| json!({ "tool": action["tool"], "args": action["args"] })).collect()
    }

    pub(super) fn started(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.fake.join("driver.json")).unwrap_or_default()).unwrap_or_default()
    }

    pub(super) fn options(&self, env: Environment) -> DriverOptions {
        DriverOptions::new(env)
    }

    async fn start(&self) -> Rc<dyn Driver> {
        start_driver(&self.folder, &self.options(replaced(self))).await.unwrap()
    }
}

/// Asked of node, the same on both systems.
fn alive(pid: &Value) -> bool {
    Command::new("node").args(["-e", "process.kill(+process.argv[1], 0)", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success()
}

async fn until(mut done: impl FnMut() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < limit, "timed out");
        sleep(Duration::from_millis(10)).await;
    }
}

#[track_caller]
pub(super) fn fails<T>(result: Result<T, DriverError>, reason: DriverReason, words: &str) {
    let Err(error) = result else { panic!("expected {reason:?}, got none") };
    assert_eq!(error.reason, reason, "{error}");
    assert!(error.message.contains(words), "{error}");
}

pub(super) fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, test);
}

const WINDOW: Target = Target { pid: 501, window_id: 41 };

fn left(spot: Spot) -> Click {
    Click { spot, button: Button::Left, double: false }
}

/// reads the two permissions
#[test]
fn reads_the_two_permissions() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        assert_eq!(driver.permissions().await.unwrap(), Permissions { screen: true, accessibility: true });
        at.screen(json!({ "permissions": { "screen": false, "accessibility": false } }));
        assert_eq!(driver.permissions().await.unwrap(), Permissions { screen: false, accessibility: false });
    });
}

/// looks at one window, with its elements
#[test]
fn looks_at_one_window_with_its_elements() {
    run(async {
        let at = sandbox();
        let seen = at.start().await.look(WINDOW, Looker::Agent).await.unwrap();
        assert_eq!(seen.kind, "image/png");
        assert_eq!(&seen.picture[1..4], b"PNG");
        assert_eq!(seen.size, Size { width: 400.0, height: 300.0 });
        assert!(seen.snapshot.starts_with("capture_"), "{}", seen.snapshot);
        let elements = seen.elements.unwrap();
        assert_eq!(
            elements[1],
            DriverElement {
                screen: ScreenElement { role: "AXButton".into(), subrole: String::new() },
                id: "s00000001:1".into(),
                label: "Save".into(),
                value: String::new(),
                url: String::new(),
                actionable: true,
                at: Some(Point { x: 30.0, y: 20.0 }),
            }
        );
        assert!(!elements[2].actionable);
    });
}

/// tells a password field, and gives no list when the driver cut it short
#[test]
fn tells_a_password_field_and_gives_no_list_cut_short() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        at.screen(json!({ "password": true }));
        assert!(driver.elements(WINDOW).await.unwrap().unwrap().iter().any(|each| each.screen.subrole == "AXSecureTextField"));
        at.screen(json!({ "cut": true }));
        assert_eq!(driver.elements(WINDOW).await.unwrap(), None);
        assert!(driver.look(WINDOW, Looker::Agent).await.unwrap().elements.is_none());
    });
}

/// reads an answer whose text holds a line separator
#[test]
fn reads_an_answer_whose_text_holds_a_line_separator() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "elements": [{ "role": "AXStaticText", "label": "one\u{2028}two", "actions": [] }] }));
        assert!(at.start().await.elements(WINDOW).await.unwrap().unwrap().iter().any(|each| each.label == "one\u{2028}two"));
    });
}

/// acts in one window, always in the background
#[test]
fn acts_in_one_window_always_in_the_background() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let seen = driver.look(WINDOW, Looker::Agent).await.unwrap();
        let (snapshot, element) = (seen.snapshot, seen.elements.unwrap()[1].id.clone());
        let point = || Spot::Point { snapshot: snapshot.clone(), x: 3.0, y: 4.0 };
        driver.click(WINDOW, left(Spot::Element(element.clone()))).await.unwrap();
        driver.click(WINDOW, left(point())).await.unwrap();
        driver.click(WINDOW, Click { spot: point(), button: Button::Right, double: false }).await.unwrap();
        driver.click(WINDOW, Click { spot: Spot::Element(element.clone()), button: Button::Left, double: true }).await.unwrap();
        driver.set_value(WINDOW, element.clone(), "green".into()).await.unwrap();
        driver.type_text(WINDOW, "héllo 👋\u{2028}".into()).await.unwrap();
        driver.press(WINDOW, "Command+comma".into()).await.unwrap();
        driver.press(WINDOW, "Enter".into()).await.unwrap();
        let scrolled = driver.scroll(WINDOW, Scroll { x: 5.0, y: 6.0, direction: Direction::Down, amount: 3.0 }).await.unwrap();
        assert_eq!(scrolled, Done { confirmed: false });
        let call = |tool: &str, behind: bool, more: Value| {
            let mut args = json!({ "session": "agent", "pid": 501, "window_id": 41 });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            if behind {
                args["delivery_mode"] = json!("background");
            }
            json!({ "tool": tool, "args": args })
        };
        assert_eq!(
            at.sent(),
            [
                call("click", true, json!({ "element_token": element, "button": "left" })),
                call("click", true, json!({ "x": 3, "y": 4, "button": "left", "capture_id": snapshot })),
                call("right_click", true, json!({ "x": 3, "y": 4 })),
                call("double_click", true, json!({ "element_token": element })),
                call("set_value", false, json!({ "element_token": element, "value": "green" })),
                call("type_text", true, json!({ "text": "héllo 👋\u{2028}" })),
                call("hotkey", true, json!({ "keys": ["cmd", ","] })),
                call("press_key", true, json!({ "key": "return" })),
                call("scroll", true, json!({ "x": 5, "y": 6, "direction": "down", "amount": 3 })),
            ]
        );
    });
}

/// leaves it to the next picture to tell whether an Electron window scrolled
#[test]
fn leaves_an_electron_scroll_to_the_next_picture() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "electron": true }));
        let scrolled = at.start().await.scroll(WINDOW, Scroll { x: 5.0, y: 6.0, direction: Direction::Down, amount: 3.0 }).await.unwrap();
        assert_eq!(scrolled, Done { confirmed: false });
    });
}

/// keeps the agent's elements when the viewers look, and fails with the driver's words once they are old
#[test]
fn keeps_the_agents_elements_when_the_viewers_look() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let element = driver.look(WINDOW, Looker::Agent).await.unwrap().elements.unwrap()[1].id.clone();
        driver.look(WINDOW, Looker::Viewers).await.unwrap();
        driver.elements(WINDOW).await.unwrap();
        driver.click(WINDOW, left(Spot::Element(element.clone()))).await.unwrap();
        driver.look(WINDOW, Looker::Agent).await.unwrap();
        fails(driver.click(WINDOW, left(Spot::Element(element))).await, DriverReason::Refused, "stale");
        assert!(driver.alive());
    });
}

/// starts an app quietly, and asks it for a window only when it has none
#[test]
fn starts_an_app_quietly() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        assert_eq!(driver.open("com.apple.TextEdit").await.unwrap(), 501);
        assert_eq!(driver.open("com.apple.Notes").await.unwrap(), 777);
        assert_eq!(
            at.sent(),
            [
                json!({ "tool": "start", "args": ["com.apple.TextEdit"] }),
                json!({ "tool": "start", "args": ["com.apple.Notes"] }),
                json!({ "tool": "launch_app", "args": { "session": "agent", "bundle_id": "com.apple.Notes" } }),
            ]
        );
    });
}

/// finds the largest titled window of an app, on screen or not
#[test]
fn finds_the_largest_titled_window() {
    run(async {
        let at = sandbox();
        let window = |id: i64, title: &str, width: i64, layer: i64| json!({ "id": id, "pid": 501, "title": title, "layer": layer, "bounds": { "x": 0, "y": 0, "width": width, "height": 100 } });
        at.screen(json!({ "windows": [], "offScreen": [window(1, "", 900, 0), window(2, "Small", 100, 0), window(3, "Main", 800, 0), window(4, "Menu", 950, 101)] }));
        let driver = at.start().await;
        assert_eq!(driver.main_window(501).await.unwrap(), Some(Target { pid: 501, window_id: 3 }));
        assert_eq!(driver.main_window(502).await.unwrap(), None);
    });
}

/// moves a window to a screen of its own, and gives both back
#[test]
fn gives_the_agent_a_screen_of_its_own() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        assert_eq!(driver.agent_screen().await.unwrap(), None);
        let size = Size { width: 1920.0, height: 1200.0 };
        assert_eq!(driver.add_agent_screen(size).await.unwrap(), Bounds { x: 5000.0, y: 5000.0, width: 1920.0, height: 1200.0 });
        driver.set_frame(WINDOW, Bounds { x: 5000.0, y: 5040.0, width: 800.0, height: 600.0 }).await.unwrap();
        assert_eq!(driver.windows(501).await.unwrap()[0].bounds.y, 5040.0);
        driver.show(501).await.unwrap();
        // the fake keeps its screen in the process: asked of the same one
        driver.remove_agent_screen().await.unwrap();
        assert_eq!(driver.agent_screen().await.unwrap(), None);
        let tools: Vec<String> = at.sent().iter().map(|action| action["tool"].as_str().unwrap().to_owned()).collect();
        assert_eq!(tools, ["agent_display", "corner", "set_window_frame", "show", "agent_display"]);
    });
}

// --- what goes to macOS itself

/// goes to the other program when there is one, with none of the user's variables
#[test]
fn goes_to_the_other_program_with_none_of_the_users_variables() {
    run(async {
        let at = sandbox();
        let mut env = replaced(&at);
        env.insert("SECRET_TOKEN".into(), "test-value".into());
        let options = at.options(env);
        ask_permission(Permission::Screen, &options).await.unwrap();
        ask_permission(Permission::Accessibility, &options).await.unwrap();
        open_pane(Permission::Screen, &options).await.unwrap();
        open_pane(Permission::Accessibility, &options).await.unwrap();
        assert_eq!(
            at.sent(),
            [
                json!({ "tool": "permissions", "args": ["screen"] }),
                json!({ "tool": "permissions", "args": ["accessibility"] }),
                json!({ "tool": "open", "args": ["x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"] }),
                json!({ "tool": "open", "args": ["x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"] }),
            ]
        );
        for action in at.actions() {
            assert!(action["env"]["SECRET_TOKEN"].is_null(), "{action}");
        }
    });
}

/// says a permission request or a pane failed as any other failure
#[test]
fn says_a_request_or_a_pane_failed() {
    run(async {
        let at = sandbox();
        let env = Environment::from([("OFFICE_COMPUTER_DRIVER".into(), text(&at.bin.join("absent")))]);
        let options = at.options(env);
        fails(ask_permission(Permission::Screen, &options).await, DriverReason::Refused, "permission");
        fails(open_pane(Permission::Screen, &options).await, DriverReason::Refused, "settings");
    });
}

/// uses macOS's own programs otherwise
#[test]
fn uses_macoss_own_programs_otherwise() {
    let none = Environment::new();
    assert_eq!(open_command(&none, &["x"]), ("/usr/bin/open".to_owned(), vec!["x".to_owned()]));
    assert_eq!(ask_command(&none, Permission::Screen).0, "/usr/bin/osascript");
    let (program, args) = mac_command(&none, MacScript::Start, "com.apple.TextEdit");
    assert_eq!(program, "/usr/bin/osascript");
    assert_eq!(args[args.len() - 2..], ["--".to_owned(), "com.apple.TextEdit".to_owned()]);
}

// --- ending the driver

/// kills it and all it started within a second while a call hangs
#[test]
fn kills_it_and_all_it_started_within_a_second_while_a_call_hangs() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        at.screen(json!({ "hang": true }));
        let mut before = Instant::now();
        let (looked, typed, ()) = tokio::join!(driver.look(WINDOW, Looker::Agent), driver.type_text(WINDOW, "a".into()), async {
            until(|| at.started()["helper"].is_number()).await;
            before = Instant::now();
            driver.kill();
        });
        fails(looked, DriverReason::Stopped, "was stopped");
        fails(typed, DriverReason::Stopped, "was stopped");
        let started = at.started();
        until(|| !alive(&started["pid"]) && !alive(&started["helper"])).await;
        assert!(before.elapsed() < Duration::from_secs(1));
        assert!(!driver.alive());
        fails(driver.permissions().await, DriverReason::Stopped, "not running");
    });
}

/// kills a driver that does not answer in time, so that nothing happens late
#[test]
fn kills_a_driver_that_does_not_answer_in_time() {
    run(async {
        let at = sandbox();
        let options = DriverOptions { timeout: Duration::from_millis(500), ..at.options(replaced(&at)) };
        let driver = start_driver(&at.folder, &options).await.unwrap();
        at.screen(json!({ "hang": true }));
        fails(driver.permissions().await, DriverReason::Timeout, "did not answer in 0.5 s");
        assert!(!driver.alive());
        let pid = at.started()["pid"].clone();
        until(|| !alive(&pid)).await;
    });
}

/// fails the call under way when the program ends by itself
#[test]
fn fails_the_call_under_way_when_the_program_ends_by_itself() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        at.screen(json!({ "die": true }));
        fails(driver.permissions().await, DriverReason::Stopped, "The driver stopped.");
        assert!(!driver.alive());
    });
}

/// fails the start when the program cannot run
#[test]
fn fails_the_start_when_the_program_cannot_run() {
    run(async {
        let at = sandbox();
        let env = Environment::from([("OFFICE_COMPUTER_DRIVER".into(), text(&at.bin.join("absent")))]);
        fails(start_driver(&at.folder, &at.options(env)).await, DriverReason::Stopped, "could not start");
    });
}

// What TypeScript did not need saying: an owner that forgets the driver, or stops waiting.

/// A driver nobody holds any more does not run on.
#[test]
fn a_dropped_driver_ends() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let pid = at.started()["pid"].clone();
        drop(driver);
        until(|| !alive(&pid)).await;
    });
}

/// A call nobody waits for still ends the driver when it is not answered: what it was asked must not happen later.
#[test]
fn a_call_given_up_still_ends_a_driver_that_does_not_answer() {
    run(async {
        let at = sandbox();
        let options = DriverOptions { timeout: Duration::from_millis(500), ..at.options(replaced(&at)) };
        let driver = start_driver(&at.folder, &options).await.unwrap();
        at.screen(json!({ "hang": true }));
        assert!(tokio::time::timeout(Duration::from_millis(50), driver.look(WINDOW, Looker::Agent)).await.is_err());
        until(|| !driver.alive()).await;
    });
}
