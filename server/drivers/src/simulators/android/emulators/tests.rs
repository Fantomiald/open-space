use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, ready};
use futures_util::{FutureExt, StreamExt};
use shared::types::{AndroidSupport, SimulatorAction, SimulatorFailureReason, SimulatorInput, SimulatorKey, SimulatorOrientation, SimulatorPhase, SimulatorState, TouchType};
use tokio::sync::mpsc;
use tokio::task::{LocalSet, spawn_local};
use tokio::time::{Instant, sleep};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::*;
use crate::simulators::android::control::{Control, Finger, key_event, text_event, touch_event};
use crate::simulators::android::testing::write;
use crate::simulators::android::video::{self, RecordOptions};
use crate::simulators::manager::{ElementWhy, Error, Quality};
use crate::simulators::{Ran, RunOptions};

const PNG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 1];
const PIXEL: &str = "avd:Pixel";
const OTHER: &str = "avd:Other";
const EMPTY: &str = "avd:Empty";
const MISSING: &str = "system-images;android-35;default;arm64-v8a";

/// What a test sets of the computer around the engine.
pub(crate) struct Setup {
    on: &'static [&'static str],
    control: bool,
    sdk: bool,
    boots: bool,
    listed: bool,
    api: u32,
}

impl Default for Setup {
    fn default() -> Self {
        Self { on: &[], control: true, sdk: true, boots: true, listed: true, api: 36 }
    }
}

type Ended = Box<dyn FnOnce(String)>;

/// The computer: its SDK, what `adb` answers and what it was asked, the emulators launched.
#[derive(Default)]
pub(crate) struct World {
    running: RefCell<Vec<(String, String)>>,
    asked: RefCell<Vec<String>>,
    launched: RefCell<Vec<String>>,
    killed: RefCell<Vec<String>>,
    sent: RefCell<Vec<Vec<u8>>>,
    turned: RefCell<Vec<f32>>,
    pasted: RefCell<Vec<String>>,
    rotation: Cell<u32>,
    dump: RefCell<String>,
    down: Cell<bool>,
    ended: RefCell<Option<Ended>>,
    recorders: RefCell<Vec<(RecordOptions, mpsc::Sender<Vec<u8>>)>>,
    pub states: RefCell<Vec<Option<SimulatorState>>>,
    pub held: RefCell<Vec<String>>,
}

impl World {
    fn remove(&self, avd: &str) {
        self.running.borrow_mut().retain(|(each, _)| each != avd);
    }

    fn end(&self, words: &str) {
        if let Some(ended) = self.ended.borrow_mut().take() {
            ended(words.to_owned());
        }
    }

    fn answer(&self, args: &[String], boots: bool) -> Ran {
        let line = args.join(" ");
        self.asked.borrow_mut().push(line.clone());
        let said = |code: i32, stdout: &str| Ran { code, stdout: stdout.to_owned(), stderr: String::new() };
        if self.down.get() {
            return said(1, "");
        }
        if line == "devices" {
            let listed: Vec<String> = self.running.borrow().iter().map(|(_, serial)| format!("{serial}\tdevice")).collect();
            return said(0, &format!("List of devices attached\n{}\n", listed.join("\n")));
        }
        let what = args.get(2..).unwrap_or_default().join(" ");
        let avd = self.running.borrow().iter().find(|(_, serial)| Some(serial) == args.get(1)).map(|(avd, _)| avd.clone());
        let Some(avd) = avd else { return said(1, "") };
        if what == "emu avd name" {
            said(0, &format!("{avd}\r\nOK\r\n"))
        } else if what == "emu kill" {
            self.remove(&avd);
            self.end("");
            said(0, "OK")
        } else if what.contains("sys.boot_completed") {
            said(0, if boots { "1\n" } else { "\n" })
        } else if what.contains("wm size") {
            said(0, &format!("Physical size: 1080x2400\nmCurrentRotation=ROTATION_{}\n", self.rotation.get()))
        } else if what.contains("uiautomator") {
            said(0, &self.dump.borrow())
        } else {
            said(0, "")
        }
    }
}

struct FakeControl(Rc<World>);

impl Control for FakeControl {
    fn input(&self, event: Vec<u8>) {
        self.0.sent.borrow_mut().push(event);
    }
    fn turn(&self, degrees: f32) -> LocalBoxFuture<'static, Result<(), String>> {
        self.0.turned.borrow_mut().push(degrees);
        self.0.rotation.set(degrees as u32);
        ready(Ok(())).boxed_local()
    }
    fn paste(&self, text: String) -> LocalBoxFuture<'static, Result<(), String>> {
        self.0.pasted.borrow_mut().push(text);
        ready(Ok(())).boxed_local()
    }
    fn close(&self) {}
}

pub(crate) struct Made {
    pub emulators: Rc<Emulators>,
    pub world: Rc<World>,
    file: PathBuf,
    _home: tempfile::TempDir,
}

impl Made {
    fn saved(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&self.file).unwrap()).unwrap()
    }

    fn state(&self, id: &str) -> SimulatorState {
        self.emulators.state(id).expect("a device in this session")
    }

    fn last_sent(&self) -> Vec<u8> {
        self.world.sent.borrow_mut().pop().expect("an event sent")
    }

    /// What `adb` was asked of the device's shell, from the last clearing.
    fn shell(&self) -> Vec<String> {
        self.world.asked.borrow().iter().filter_map(|line| line.split_once(" shell ").map(|(_, rest)| rest.to_owned())).collect()
    }
}

/// A computer with an SDK, three emulators (one without its system image), and an `adb` that answers for those on.
pub(crate) async fn setup(options: Setup) -> Made {
    let home = tempfile::tempdir().unwrap();
    let (root, avds) = (home.path().join("sdk"), home.path().join("avd"));
    if options.sdk {
        write(root.join("platform-tools/adb"), "");
        write(root.join("emulator/emulator"), "");
    }
    write(root.join(format!("images/android-{}/system.img", options.api)), "");
    let whole = format!("images/android-{}/", options.api);
    for (id, image) in [("Pixel", whole.as_str()), ("Other", &whole), ("Empty", "system-images/android-35/default/arm64-v8a/")] {
        write(avds.join(format!("{id}.ini")), &format!("path={}\n", avds.join(format!("{id}.avd")).display()));
        write(
            avds.join(format!("{id}.avd/config.ini")),
            &format!("avd.ini.displayname={id} 7\nimage.sysdir.1={image}\nhw.lcd.width=1080\nhw.lcd.height=2400\nhw.lcd.density=420\n"),
        );
    }
    // where an emulator writes how to reach it
    let running = home.path().join(".android/avd/running");
    if options.control {
        for (at, serial) in [5554, 5580, 5582].into_iter().enumerate() {
            write(running.join(format!("pid_{at}.ini")), &format!("port.serial={serial}\ngrpc.port=8554\ngrpc.token=t\n"));
        }
    }
    let world: Rc<World> = Rc::default();
    for (at, avd) in options.on.iter().enumerate() {
        world.running.borrow_mut().push(((*avd).to_owned(), format!("emulator-{}", 5580 + at * 2)));
    }
    let file = home.path().join("emulators.json");
    let env: Environment = [("ANDROID_HOME", root.to_str().unwrap()), ("ANDROID_AVD_HOME", avds.to_str().unwrap()), ("SECRET_KEY", "x")]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let (boots, listed) = (options.boots, options.listed);
    let (answering, shooting, launching, recording, connecting, told, holding, detached) =
        (world.clone(), world.clone(), world.clone(), world.clone(), world.clone(), world.clone(), world.clone(), world.clone());
    let started = Instant::now();
    let emulators = Emulators::new(Deps {
        os: "linux",
        env,
        home: home.path().to_owned(),
        file: file.clone(),
        programs: Box::new(move |environment: Environment| {
            assert!(!environment.contains_key("SECRET_KEY"), "none of the user's keys");
            let (answering, shooting) = (answering.clone(), shooting.clone());
            let run: Run = Rc::new(move |_: &str, args: &[String], _: RunOptions| ready(answering.answer(args, boots)).boxed_local());
            let shot: Shot = Rc::new(move |_: &str, args: &[String], _: RunOptions| {
                shooting.asked.borrow_mut().push(args.join(" "));
                ready(Ok(PNG.to_vec())).boxed_local()
            });
            (run, shot)
        }),
        run_detached: Box::new(move |_, args| detached.killed.borrow_mut().push(args.join(" "))),
        launch: Box::new(move |_, args, environment, ended| {
            assert!(!environment.contains_key("SECRET_KEY"));
            launching.launched.borrow_mut().push(args.join(" "));
            let avd = args[1].clone();
            if listed {
                launching.running.borrow_mut().push((avd.clone(), "emulator-5554".to_owned()));
            }
            *launching.ended.borrow_mut() = Some(ended);
            let world = launching.clone();
            Box::new(move || {
                world.killed.borrow_mut().push("process".to_owned());
                let (world, avd) = (world.clone(), avd.clone());
                spawn_local(async move {
                    sleep(Duration::from_millis(20)).await;
                    world.remove(&avd);
                    world.end("");
                });
            })
        }),
        record: Rc::new(move |options| {
            let (sender, made) = video::channel();
            recording.recorders.borrow_mut().push((options, sender));
            made
        }),
        connect: Box::new(move |_, _| Rc::new(FakeControl(connecting.clone()))),
        held: Box::new(move |id| holding.held.borrow().iter().any(|each| each == id)),
        on_state: Box::new(move |_, state| told.states.borrow_mut().push(state)),
        on_support: Box::new(|_| {}),
        log: Box::new(|_, _| {}),
        now: Box::new(move || started.elapsed().as_millis() as i64),
    });
    emulators.init().await;
    Made { emulators, world, file, _home: home }
}

async fn until(done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        sleep(Duration::from_millis(5)).await;
    }
    panic!("never came");
}

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

fn failed(error: Error) -> String {
    error.to_string()
}

#[tokio::test(start_paused = true)]
async fn are_listed_with_their_android_and_without_their_image_told_not_to_start() {
    local(async {
        let made = setup(Setup { on: &["Other"], ..Setup::default() }).await;
        let listed: Vec<(String, String, String, bool, Option<String>)> =
            made.emulators.devices().await.unwrap().into_iter().map(|each| (each.udid, each.name, each.version, each.booted, each.broken)).collect();
        let row = |udid: &str, name: &str, version: &str, booted, broken: Option<&str>| (udid.to_owned(), name.to_owned(), version.to_owned(), booted, broken.map(str::to_owned));
        assert_eq!(
            listed,
            [row(OTHER, "Other 7", "Android 16", true, None), row(PIXEL, "Pixel 7", "Android 16", false, None), row(EMPTY, "Empty 7", "Android 15", false, Some(MISSING))]
        );
        made.emulators.start("s1", EMPTY).await.unwrap();
        let failure = made.state("s1").failure.unwrap();
        assert_eq!((failure.reason, failure.detail), (SimulatorFailureReason::Boot, format!("system image missing: {MISSING}")));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn are_none_without_the_sdk_and_adb_is_never_started_for_nothing() {
    local(async {
        let without = setup(Setup { sdk: false, ..Setup::default() }).await;
        assert_eq!(without.emulators.support(), AndroidSupport::NoSdk);
        assert!(failed(without.emulators.start("s1", PIXEL).await.unwrap_err()).contains("noSdk"));
        let made = setup(Setup::default()).await;
        assert_eq!((made.emulators.support(), made.world.asked.borrow().len()), (AndroidSupport::Ready, 0));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn starts_with_no_window_and_goes_off_with_the_session_only_if_it_was_started_here() {
    local(async {
        let made = setup(Setup { on: &["Other"], ..Setup::default() }).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        assert!(made.world.launched.borrow()[0].starts_with("-avd Pixel -no-window -no-audio "));
        let state = made.state("s1");
        let size = state.size.unwrap();
        assert_eq!((state.phase, size.width.0, size.height.0, made.saved()["owned"].clone()), (SimulatorPhase::Live, 1080.0, 2400.0, json!(["Pixel"])));
        assert!(failed(made.emulators.start("s2", PIXEL).await.unwrap_err()).contains("another session"));
        made.emulators.start("s2", OTHER).await.unwrap();
        made.emulators.stop("s2").await;
        made.emulators.stop("s1").await;
        let on: Vec<String> = made.world.running.borrow().iter().map(|(avd, _)| avd.clone()).collect();
        assert_eq!((on, made.saved()["owned"].clone(), made.world.launched.borrow().len()), (vec!["Other".to_owned()], json!([]), 1));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn goes_down_with_snowkite_while_it_still_starts_and_is_remembered_in_case_it_does_not() {
    local(async {
        let made = setup(Setup { listed: false, ..Setup::default() }).await;
        let emulators = made.emulators.clone();
        spawn_local(async move { emulators.start("s1", PIXEL).await });
        until(|| made.world.launched.borrow().len() == 1).await;
        made.emulators.shutdown();
        assert_eq!((made.world.killed.borrow().clone(), made.saved()["owned"].clone()), (vec!["process".to_owned()], json!(["Pixel"])));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn is_started_again_as_its_own_once_the_first_one_is_over() {
    local(async {
        let made = setup(Setup { listed: false, ..Setup::default() }).await;
        let start = || {
            let emulators = made.emulators.clone();
            spawn_local(async move { emulators.start("s1", PIXEL).await })
        };
        let first = start();
        until(|| made.world.launched.borrow().len() == 1).await;
        let emulators = made.emulators.clone();
        spawn_local(async move { emulators.stop("s1").await });
        sleep(Duration::from_millis(1)).await;
        let again = start();
        sleep(Duration::from_millis(5)).await;
        assert_eq!(made.world.launched.borrow().len(), 1, "not while the first one is still going");
        until(|| made.world.launched.borrow().len() == 2).await;
        made.emulators.stop("s1").await;
        first.await.unwrap().unwrap();
        again.await.unwrap().unwrap();
        assert_eq!((made.world.launched.borrow().len(), made.emulators.states().len()), (2, 0));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn is_shut_down_after_a_crash_and_those_of_the_user_are_not() {
    local(async {
        let made = setup(Setup { on: &["Pixel", "Other"], ..Setup::default() }).await;
        made.emulators.save(|saved| saved.owned = vec!["Pixel".to_owned()]);
        made.emulators.init().await;
        let on: Vec<String> = made.world.running.borrow().iter().map(|(avd, _)| avd.clone()).collect();
        assert_eq!(on, ["Other"]);
        assert_eq!(made.world.asked.borrow().iter().filter(|each| each.ends_with("emu kill")).count(), 1);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn stopped_before_it_answers_ends_its_process_and_refused_says_why() {
    local(async {
        let made = setup(Setup { boots: false, listed: false, ..Setup::default() }).await;
        let start = || {
            let emulators = made.emulators.clone();
            spawn_local(async move { emulators.start("s1", PIXEL).await })
        };
        let starting = start();
        until(|| made.world.launched.borrow().len() == 1).await;
        made.emulators.stop("s1").await;
        starting.await.unwrap().unwrap();
        assert_eq!((made.world.killed.borrow().clone(), made.emulators.states().len()), (vec!["process".to_owned()], 0));
        let again = start();
        until(|| made.world.launched.borrow().len() == 2).await;
        made.world.end("PANIC: Cannot find AVD system path");
        again.await.unwrap().unwrap();
        let state = made.state("s1");
        assert_eq!((state.phase, state.failure.unwrap().detail), (SimulatorPhase::Failed, "PANIC: Cannot find AVD system path".to_owned()));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn may_stand_beside_the_iphone_of_the_session_in_a_place_that_is_free() {
    local(async {
        let made = setup(Setup::default()).await;
        assert_eq!(made.emulators.start_beside("s1", PIXEL).await.unwrap(), None, "nothing to be beside");
        made.world.held.borrow_mut().extend(["s1".to_owned(), "s1.1".to_owned()]);
        assert_eq!(made.emulators.start_beside("s1", PIXEL).await.unwrap().as_deref(), Some("s1.2"));
        made.emulators.stop("s1.2").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn touches_the_screen_as_it_was_made_whichever_way_it_is_turned() {
    local(async {
        assert_eq!([0, 1, 2, 3].map(|quarters| made_point(quarters, 0.25, 0.5)), [(0.25, 0.5), (0.5, 0.25), (0.75, 0.5), (0.5, 0.75)]);
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        let touch = SimulatorInput::Touch { r#type: TouchType::Begin, x: Num(0.5), y: Num(1.0) };
        made.emulators.input("s1", touch).await.unwrap();
        assert_eq!(made.last_sent(), touch_event(&[Finger { x: 540, y: 2399, down: true }]));
        made.emulators.act("s1", SimulatorAction::Rotate { to: None }).await.unwrap();
        assert_eq!((made.world.turned.borrow().clone(), made.state("s1").orientation), (vec![90.0], SimulatorOrientation::LandscapeLeft));
        let pinch = SimulatorInput::Pinch { r#type: TouchType::End, x: Num(0.25), y: Num(0.5) };
        made.emulators.input("s1", pinch).await.unwrap();
        assert_eq!(made.last_sent(), touch_event(&[Finger { x: 540, y: 600, down: false }, Finger { x: 540, y: 1800, down: false }]));
        made.emulators.act("s1", SimulatorAction::Back).await.unwrap();
        assert_eq!(made.last_sent(), key_event("GoBack"));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn types_plain_letters_as_keys_and_pastes_the_others() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        made.emulators.input("s1", SimulatorInput::Text { text: "ete\nété".to_owned() }).await.unwrap();
        assert_eq!(made.world.sent.borrow().clone(), [text_event("ete"), key_event("Enter")]);
        assert_eq!(made.world.pasted.borrow().clone(), ["été"]);
        assert!(made.world.asked.borrow().last().unwrap().ends_with("input keyevent 279"));
        made.emulators.input("s1", SimulatorInput::Key { key: SimulatorKey::ArrowUp }).await.unwrap();
        assert_eq!(made.last_sent(), key_event("ArrowUp"));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn goes_by_adb_for_one_that_keeps_its_service_to_itself_the_text_whole_for_the_devices_shell() {
    local(async {
        let made = setup(Setup { control: false, on: &["Pixel"], ..Setup::default() }).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        made.world.asked.borrow_mut().clear();
        made.emulators.touch("s1", 0.5, 0.5, Duration::from_millis(60)).await.unwrap();
        made.emulators.input("s1", SimulatorInput::Text { text: "a 'b'; reboot".to_owned() }).await.unwrap();
        assert_eq!(made.shell(), ["cmd input motionevent DOWN 540 1200", "cmd input motionevent UP 540 1200", "input text 'a%s'\\''b'\\'';%sreboot'"]);
        made.world.asked.borrow_mut().clear();
        made.emulators.input("s1", SimulatorInput::Text { text: "50%s".to_owned() }).await.unwrap();
        assert_eq!(made.shell(), ["input text '50%'", "input text 's'"], "no space");
        made.world.asked.borrow_mut().clear();
        made.emulators.input("s1", SimulatorInput::Text { text: "a\nb".to_owned() }).await.unwrap();
        assert_eq!(made.shell(), ["input text 'a'", "input keyevent 66", "input text 'b'"], "the line break between the lines");
        assert!(failed(made.emulators.input("s1", SimulatorInput::Text { text: "é".to_owned() }).await.unwrap_err()).contains("plain letters"));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn gives_the_agent_the_elements_by_name_and_touches_them_where_they_are() {
    local(async {
        let made = setup(Setup::default()).await;
        let button = |top: u32, text: &str| {
            format!(r#"<node class="android.widget.Button" package="a" clickable="true" enabled="true" text="{text}" bounds="[0,{top}][1080,{}]" />"#, top + 200)
        };
        made.emulators.start("s1", PIXEL).await.unwrap();
        assert_eq!(made.emulators.list_elements("s1").await.unwrap_err(), Error::Element(ElementWhy::None));
        *made.world.dump.borrow_mut() = format!("<hierarchy>{}</hierarchy>", button(400, "Ajouter"));
        assert_eq!(made.emulators.list_elements("s1").await.unwrap(), "@e1 Button \"Ajouter\"");
        *made.world.dump.borrow_mut() = format!("<hierarchy>{}{}</hierarchy>", button(1100, "Ajouter"), button(1400, "Fini"));
        assert_eq!(made.emulators.touch_element("s1", "@e1", false).await.unwrap(), "touched Button \"Ajouter\"\nscreen: stable\nnothing named changed");
        let pointer = made.state("s1").pointer.unwrap();
        assert_eq!((pointer.x.0, pointer.y.0), (0.5, 0.5));
        assert_eq!(made.emulators.touch_element("s1", "@e9", false).await.unwrap_err(), Error::Element(ElementWhy::Gone));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn is_touched_as_its_app_turned_it_with_nobody_watching() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        made.world.rotation.set(90);
        let picture = made.emulators.look("s1").await.unwrap();
        assert_eq!((picture.width, picture.height, picture.media_type), (2400, 1080, "image/png"));
        assert_eq!(made.emulators.capture("s1").await.unwrap(), PNG);
        made.emulators.touch("s1", 0.25, 0.5, Duration::ZERO).await.unwrap();
        assert_eq!(made.last_sent(), touch_event(&[Finger { x: 540, y: 600, down: false }]));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn films_three_minutes_at_most_before_android_14() {
    local(async {
        let made = setup(Setup { api: 33, ..Setup::default() }).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        let _ = made.emulators.act("s1", SimulatorAction::Film).await;
        assert!(made.world.asked.borrow().iter().any(|each| each.contains("screenrecord --time-limit 180 ")));
        assert!(made.state("s1").film.is_none() && made.state("s1").video.is_none(), "a film that did not come is not offered");
        made.emulators.stop("s1").await;
    })
    .await;
}

type Page = WebSocketStream<tokio::io::DuplexStream>;

/// A page watching the screen of "s1".
async fn watching(emulators: &Rc<Emulators>, quality: Quality) -> Page {
    let (near, far) = tokio::io::duplex(1 << 16);
    let socket = WebSocketStream::from_raw_socket(near, Role::Server, None).await;
    let emulators = emulators.clone();
    spawn_local(async move { emulators.stream("s1", socket, quality).await });
    WebSocketStream::from_raw_socket(far, Role::Client, None).await
}

async fn closed(page: &mut Page) {
    while let Some(Ok(said)) = page.next().await {
        if said.is_close() {
            return;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn films_the_screen_for_each_page_lighter_for_the_one_that_asks_again_when_it_turns() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        let mut light = watching(&made.emulators, Quality::Light).await;
        until(|| made.world.recorders.borrow().len() == 1).await;
        {
            let recorders = made.world.recorders.borrow();
            assert_eq!((recorders[0].0.size, recorders[0].0.bit_rate, recorders[0].0.limit), (Some((544, 1200)), 2_000_000, 0));
            recorders[0].1.try_send(vec![1, 2, 3]).unwrap();
        }
        assert_eq!(light.next().await.unwrap().unwrap(), Message::binary(vec![1, 2, 3]));
        made.world.rotation.set(90);
        made.emulators.watch_all().await;
        closed(&mut light).await;
        until(|| made.world.recorders.borrow()[0].1.is_closed()).await;
        assert_eq!(made.state("s1").orientation, SimulatorOrientation::LandscapeLeft);

        let mut sharp = watching(&made.emulators, Quality::Sharp).await;
        until(|| made.world.recorders.borrow().len() == 2).await;
        assert_eq!(made.world.recorders.borrow()[1].0.size, None);
        futures_util::SinkExt::close(&mut sharp).await.unwrap();
        until(|| made.world.recorders.borrow()[1].1.is_closed()).await;
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn films_again_after_a_recorder_that_lasted_and_gives_up_on_one_that_is_refused() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        let mut page = watching(&made.emulators, Quality::Auto).await;
        until(|| made.world.recorders.borrow().len() == 1).await;
        sleep(Duration::from_secs(6)).await;
        // its own limit ended it
        made.world.recorders.borrow_mut()[0].1 = mpsc::channel(1).0;
        until(|| made.world.recorders.borrow().len() == 2).await;
        made.world.recorders.borrow_mut()[1].1 = mpsc::channel(1).0;
        closed(&mut page).await;
        assert_eq!(made.world.recorders.borrow().len(), 2, "not over and over");
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_it_is_off_once_it_left_adbs_list_for_good_not_when_adb_starts_again() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        made.world.down.set(true);
        made.emulators.watch_all().await;
        made.emulators.watch_all().await;
        made.world.down.set(false);
        assert_eq!(made.state("s1").phase, SimulatorPhase::Live);
        made.world.running.borrow_mut().clear();
        made.world.end("");
        made.emulators.watch_all().await;
        assert_eq!(made.state("s1").phase, SimulatorPhase::Live);
        made.emulators.watch_all().await;
        let state = made.state("s1");
        assert_eq!((state.phase, state.failure.unwrap().reason, state.owned), (SimulatorPhase::Failed, SimulatorFailureReason::Off, false));
        made.emulators.stop("s1").await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn is_followed_while_someone_watches_it_by_pictures_too_and_no_longer_once_cut_off() {
    local(async {
        let made = setup(Setup::default()).await;
        made.emulators.start("s1", PIXEL).await.unwrap();
        let looked = || {
            made.world.asked.borrow_mut().clear();
            async {
                made.emulators.watch_all().await;
                made.world.asked.borrow().iter().any(|each| each.contains("wm size"))
            }
        };
        let (_, _, mut pictures) = made.emulators.watch("s1").await.unwrap().unwrap();
        assert!(pictures.next().await.unwrap().starts_with(b"--frame\r\nContent-Type: image/png\r\n"));
        assert!(looked().await, "a screen watched by pictures is followed");
        drop(pictures);
        assert!(!looked().await);
        let (near, _far) = tokio::io::duplex(1 << 16);
        let socket = WebSocketStream::from_raw_socket(near, Role::Server, None).await;
        let emulators = made.emulators.clone();
        let watching = spawn_local(async move { emulators.stream("s1", socket, Quality::Sharp).await });
        until(|| made.world.recorders.borrow().len() == 1).await;
        assert!(looked().await);
        // a phone unlinked: its stream is dropped where it stands
        watching.abort();
        let _ = watching.await;
        assert!(!looked().await, "nobody watches any more");
        made.emulators.stop("s1").await;
    })
    .await;
}
