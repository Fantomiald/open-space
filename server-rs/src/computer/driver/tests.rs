//! Carried over from server/computer-driver.test.ts. Nothing here runs Peekaboo or /usr/bin/open: fake-computer.mjs
//! stands for the program, on the computer's own node.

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

pub(super) const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../server/fixtures/fake-computer.mjs");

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

/// The environment of a test: the fake program in place of Peekaboo.
pub(super) fn replaced(at: &Sandbox) -> Environment {
    let mut env = environment::current();
    env.insert("OFFICE_COMPUTER_DRIVER".into(), FAKE.into());
    env.insert("FAKE_COMPUTER".into(), text(&at.fake));
    env
}

impl Sandbox {
    fn own_home(&self) -> PathBuf {
        self.folder.join("home")
    }

    fn account_home(&self) -> PathBuf {
        self.fake.join("account")
    }

    fn screen(&self, value: Value) {
        fs::write(self.fake.join("screen.json"), value.to_string()).unwrap();
    }

    fn actions(&self) -> Vec<Value> {
        let written = fs::read_to_string(self.fake.join("actions.jsonl")).unwrap_or_default();
        written.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    /// `{ tool, args }` of each action
    fn sent(&self) -> Vec<Value> {
        self.actions().iter().map(|action| json!({ "tool": action["tool"], "args": action["args"] })).collect()
    }

    pub(super) fn started(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.fake.join("driver.json")).unwrap_or_default()).unwrap_or_default()
    }

    pub(super) fn options(&self, env: Environment) -> DriverOptions {
        DriverOptions { home: self.account_home(), ..DriverOptions::new(env) }
    }

    async fn start(&self) -> Rc<dyn Driver> {
        start_driver(&self.folder, &self.options(replaced(self))).await.unwrap()
    }
}

/// What is left of the captures under a home, as paths inside its snapshots folder.
fn kept(home: &Path) -> Vec<String> {
    fn walk(folder: &Path, from: &Path, into: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(folder) else { return };
        for entry in entries {
            let path = entry.unwrap().path();
            into.push(path.strip_prefix(from).unwrap().to_string_lossy().replace('\\', "/"));
            walk(&path, from, into);
        }
    }
    let snapshots = home.join(".peekaboo").join("snapshots");
    let mut all = Vec::new();
    walk(&snapshots, &snapshots, &mut all);
    all.sort();
    all
}

fn files(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().count()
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

fn click_at(snapshot: &str) -> Click {
    Click { snapshot: snapshot.into(), x: 1.0, y: 1.0, button: Button::Left, double: false }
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

/// looks at one window and leaves no picture on the disk
#[test]
fn looks_at_one_window_and_leaves_no_picture() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let seen = driver.look(41).await.unwrap();
        assert_eq!(seen.kind, "image/png");
        assert_eq!(&seen.picture[1..4], b"PNG");
        assert_eq!(seen.size, Size { width: 400.0, height: 300.0 });
        assert_eq!(seen.bounds, Bounds { x: 100.0, y: 100.0, width: 800.0, height: 600.0 });
        let hex = seen.snapshot.strip_prefix("ps1_").unwrap();
        assert!(hex.len() == 32 && hex.chars().all(|c| c.is_ascii_hexdigit()), "{}", seen.snapshot);
        assert_eq!(
            seen.elements.unwrap(),
            [DriverElement {
                screen: ScreenElement { ax_role: Some("AXButton".into()), role_description: Some("button".into()) },
                id: "B1".into(),
                role: "button".into(),
                label: Some("Save".into()),
                title: None,
                value: None,
                bounds: Some(Bounds { x: 110.0, y: 110.0, width: 80.0, height: 24.0 }),
            }]
        );
        let mut args = at.actions()[0]["args"].clone();
        let picture = PathBuf::from(args["path"].as_str().unwrap());
        args["path"] = json!(text(picture.parent().unwrap()));
        // a tree from its cache may be of another screen, and its own limits cut most apps short
        assert_eq!(
            args,
            json!({ "window_id": 41, "include_elements": true, "fresh": true, "max_depth": 40, "max_elements": 3000, "max_children": 500, "path": text(&at.folder.join("pictures")) })
        );
        assert_eq!(files(&at.folder.join("pictures")), 0);
    });
}

/// gives the elements a password field is told by
#[test]
fn gives_the_elements_a_password_field_is_told_by() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "secure": true }));
        let seen = at.start().await.look(41).await.unwrap();
        // as a real Mac says it: the role of any text field, told apart by its description
        assert!(
            seen.elements.unwrap().iter().any(|each| each.screen.ax_role.as_deref() == Some("AXTextField") && each.screen.role_description.as_deref() == Some("secure text field"))
        );
    });
}

/// gives no element list when the driver says it was ${cut}: a password field may be missing from it
#[test]
fn gives_no_element_list_when_the_driver_says_it_was_cut() {
    run(async {
        for cut in ["truncated", "incomplete"] {
            let at = sandbox();
            at.screen(json!({ "cut": cut }));
            assert!(at.start().await.look(41).await.unwrap().elements.is_none(), "{cut}");
        }
    });
}

/// reads an answer whose text holds a line separator
#[test]
fn reads_an_answer_whose_text_holds_a_line_separator() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "front": { "pid": 501, "bundleId": "com.apple.TextEdit", "name": "Text\u{2028}Edit" } }));
        assert_eq!(at.start().await.look(41).await.unwrap().kind, "image/png");
    });
}

/// clicks at a pixel of the picture it was given
#[test]
fn clicks_at_a_pixel_of_the_picture_it_was_given() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let mut expected = Vec::new();
        for (x, y, coords, button, double, more) in [
            (10.0, 20.0, "10,20", Button::Left, false, json!({})),
            (10.0, 20.0, "10,20", Button::Right, false, json!({ "right": true })),
            (1.5, 2.0, "1.5,2", Button::Left, true, json!({ "double": true })),
            (3.0, 4.0, "3,4", Button::Middle, false, json!({ "middle": true })),
        ] {
            // a click uses its picture up
            let snapshot = driver.look(41).await.unwrap().snapshot;
            driver.click(Click { snapshot: snapshot.clone(), x, y, button, double }).await.unwrap();
            let mut args = json!({ "coords": coords, "coordinate_space": "image_pixels", "coordinate_reference": snapshot, "snapshot": snapshot, "foreground": true, "accept_dispatched": true });
            args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            expected.push(json!({ "tool": "click", "args": args }));
        }
        assert_eq!(at.sent().into_iter().filter(|action| action["tool"] == "click").collect::<Vec<_>>(), expected);
    });
}

/// types and presses in one window, in front
#[test]
fn types_and_presses_in_one_window_in_front() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let typed = "héllo 👋 \\n \"quoted\"\nsecond line\u{2028}third";
        driver.type_text(41, typed.into()).await.unwrap();
        driver.press(41, vec!["cmd+b".into()]).await.unwrap();
        assert_eq!(
            at.sent(),
            [
                json!({ "tool": "type", "args": { "text": typed, "window_id": 41, "foreground": true } }),
                json!({ "tool": "press", "args": { "keys": ["cmd+b"], "window_id": 41, "foreground": true, "accept_dispatched": true } }),
            ]
        );
    });
}

/// moves the pointer to the place, then scrolls there
#[test]
fn moves_the_pointer_to_the_place_then_scrolls_there() {
    run(async {
        let at = sandbox();
        at.start().await.scroll(Scroll { x: 500.4, y: 400.0, direction: Direction::Down, amount: 3.0 }).await.unwrap();
        assert_eq!(
            at.sent(),
            [
                json!({ "tool": "move", "args": { "to": "500,400", "foreground": true } }),
                json!({ "tool": "scroll", "args": { "direction": "down", "amount": 3, "foreground": true } })
            ]
        );
    });
}

/// says an action is confirmed only when the driver could tell
#[test]
fn says_an_action_is_confirmed_only_when_the_driver_could_tell() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let unconfirmed = Done { confirmed: false };
        // Peekaboo answers an error to typing and scrolling in front even when the keys and the wheel went
        assert_eq!(driver.type_text(41, "a".into()).await.unwrap(), unconfirmed);
        assert_eq!(driver.scroll(Scroll { x: 500.0, y: 400.0, direction: Direction::Up, amount: 1.0 }).await.unwrap(), unconfirmed);
        assert_eq!(driver.press(41, vec!["Return".into()]).await.unwrap(), unconfirmed);
    });
}

/// fails with the driver’s words when nothing was done
#[test]
fn fails_with_the_drivers_words_when_nothing_was_done() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        fails(driver.click(click_at("ps1_gone")).await, DriverReason::Refused, "snapshot is unavailable");
        assert!(driver.alive());
    });
}

/// opens an app and macOS’s permission windows through the other program when there is one, never through macOS
#[test]
fn opens_through_the_other_program_never_through_macos() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        driver.open("com.apple.TextEdit").await.unwrap();
        let options = at.options(replaced(&at));
        ask_permission(&at.folder, Permission::Screen, &options).await.unwrap();
        ask_permission(&at.folder, Permission::Accessibility, &options).await.unwrap();
        open_pane(Permission::Screen, &options).await.unwrap();
        open_pane(Permission::Accessibility, &options).await.unwrap();
        assert_eq!(
            at.sent(),
            [
                json!({ "tool": "open", "args": ["-b", "com.apple.TextEdit"] }),
                json!({ "tool": "permissions", "args": ["request", "screen-recording"] }),
                json!({ "tool": "permissions", "args": ["request", "event-synthesizing"] }),
                json!({ "tool": "open", "args": ["x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"] }),
                json!({ "tool": "open", "args": ["x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"] }),
            ]
        );
    });
}

/// gives what it opens none of the user’s variables: an app opened by macOS gets its caller’s
#[test]
fn gives_what_it_opens_none_of_the_users_variables() {
    run(async {
        let at = sandbox();
        let mut env = replaced(&at);
        env.insert("SECRET_TOKEN".into(), "test-secret".into());
        let options = at.options(env);
        let driver = start_driver(&at.folder, &options).await.unwrap();
        driver.open("com.apple.TextEdit").await.unwrap();
        open_pane(Permission::Screen, &options).await.unwrap();
        assert_eq!(at.actions().len(), 2);
        for action in at.actions() {
            assert_eq!(action["env"]["SECRET_TOKEN"], Value::Null);
        }
    });
}

/// says a permission request or a pane failed as any other failure
#[test]
fn says_a_permission_request_or_a_pane_failed_as_any_other_failure() {
    run(async {
        let at = sandbox();
        let env = Environment::from([("OFFICE_COMPUTER_DRIVER".into(), text(&at.bin.join("absent")))]);
        let options = at.options(env);
        fails(ask_permission(&at.folder, Permission::Screen, &options).await, DriverReason::Refused, "permission");
        fails(open_pane(Permission::Screen, &options).await, DriverReason::Refused, "settings");
    });
}

/// uses /usr/bin/open for them otherwise
#[test]
fn uses_usr_bin_open_for_them_otherwise() {
    assert_eq!(open_command(&Environment::new(), &["-b", "com.apple.TextEdit"]), ("/usr/bin/open".to_owned(), vec!["-b".to_owned(), "com.apple.TextEdit".to_owned()]));
}

/// are in a folder of its own, without their picture, the last one only, and gone once clicked
#[test]
fn captures_are_in_a_folder_of_its_own() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        let first = driver.look(41).await.unwrap().snapshot;
        assert_eq!(kept(&at.own_home()), [first.clone(), format!("{first}/snapshot.json")]);
        let second = driver.look(41).await.unwrap().snapshot;
        assert_eq!(kept(&at.own_home()), [second.clone(), format!("{second}/snapshot.json")]);
        driver.click(click_at(&second)).await.unwrap();
        assert!(kept(&at.own_home()).is_empty());
    });
}

/// are gone when a click fails too
#[test]
fn captures_are_gone_when_a_click_fails_too() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        driver.look(41).await.unwrap();
        fails(driver.click(click_at("ps1_gone")).await, DriverReason::Refused, "");
        let snapshot = driver.look(41).await.unwrap().snapshot;
        at.screen(json!({ "die": true }));
        fails(driver.click(click_at(&snapshot)).await, DriverReason::Stopped, "");
        assert!(kept(&at.own_home()).is_empty());
    });
}

/// are gone when the driver is killed
#[test]
fn captures_are_gone_when_the_driver_is_killed() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        driver.look(41).await.unwrap();
        driver.kill();
        assert!(kept(&at.own_home()).is_empty());
    });
}

/// of an earlier run are gone at the next start, pictures too
#[test]
fn captures_of_an_earlier_run_are_gone_at_the_next_start() {
    run(async {
        let at = sandbox();
        for left in [at.own_home().join(".peekaboo/snapshots/ps1_old/raw.png"), at.folder.join("pictures/old.png")] {
            fs::create_dir_all(left.parent().unwrap()).unwrap();
            fs::write(left, "left by a crash").unwrap();
        }
        let _driver = at.start().await;
        assert!(kept(&at.own_home()).is_empty());
        assert_eq!(files(&at.folder.join("pictures")), 0);
    });
}

/// are removed from the account’s home too, should the driver not heed its own
#[test]
fn captures_are_removed_from_the_accounts_home_too() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "ignoresHome": true }));
        let driver = at.start().await;
        let snapshot = driver.look(41).await.unwrap().snapshot;
        assert_eq!(kept(&at.account_home()), [snapshot.clone(), format!("{snapshot}/snapshot.json")]);
        driver.click(click_at(&snapshot)).await.unwrap();
        assert!(kept(&at.account_home()).is_empty());
        driver.look(41).await.unwrap();
        driver.kill();
        assert!(kept(&at.account_home()).is_empty());
    });
}

/// leave the user’s own Peekaboo captures alone
#[test]
fn captures_of_the_user_are_left_alone() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "ignoresHome": true }));
        fs::create_dir_all(at.account_home().join(".peekaboo/snapshots/ps1_theirs")).unwrap();
        let driver = at.start().await;
        driver.look(41).await.unwrap();
        driver.kill();
        assert_eq!(kept(&at.account_home()), ["ps1_theirs"]);
    });
}

/// kills it and all it started within a second while a call hangs
#[test]
fn kills_it_and_all_it_started_within_a_second_while_a_call_hangs() {
    run(async {
        let at = sandbox();
        let driver = at.start().await;
        at.screen(json!({ "hang": true }));
        let mut before = Instant::now();
        let (looked, typed, ()) = tokio::join!(driver.look(41), driver.type_text(41, "a".into()), async {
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
        assert!(tokio::time::timeout(Duration::from_millis(50), driver.look(41)).await.is_err());
        until(|| !driver.alive()).await;
        assert_eq!(files(&at.folder.join("pictures")), 0);
    });
}

/// A look nobody waits for any more still leaves no picture behind.
#[test]
fn a_look_given_up_still_leaves_no_picture() {
    run(async {
        let at = sandbox();
        at.screen(json!({ "ignoresHome": true }));
        let driver = at.start().await;
        // given up as soon as it was asked, before the program takes its picture
        assert!(tokio::time::timeout(Duration::ZERO, driver.look(41)).await.is_err());
        until(|| kept(&at.account_home()).iter().any(|file| file.ends_with("snapshot.json"))).await;
        driver.permissions().await.unwrap();
        assert_eq!(files(&at.folder.join("pictures")), 0);
        assert!(!kept(&at.account_home()).iter().any(|file| file.ends_with(".png")), "{:?}", kept(&at.account_home()));
    });
}
