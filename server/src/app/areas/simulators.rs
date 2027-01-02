//! The iOS simulators and Android emulators (crate::simulators), as the app gives them to the pages and the sessions: the
//! devices, their settings, and the app of a session's folder run on them (crate::simulators::apps).

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use bytes::Bytes;
use futures_util::future::{LocalBoxFuture, Shared, join_all};
use futures_util::{FutureExt, StreamExt};
use shared::lists::redact::mask_known;
use shared::types::{
    AppLog, ClientMessage, Hello, Num, OwnMessage, PageElement, ScreenElement, SessionInfo, SessionState, SimulatorAct, SimulatorAction, SimulatorApp, SimulatorAppAction,
    SimulatorDevice, SimulatorFold, SimulatorOrientation, SimulatorPhase, SimulatorSettings, SimulatorSettingsAction, SimulatorState,
};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::base::environment::{Environment, build_claude_environment, without_claude_only};
use crate::files::guard::uploads::{upload_path, uploads_folder};
use crate::i18n::st;
use crate::mcp::server::{Device, SimulatorApi};
use crate::simulators::android::control::EmulatorControl;
use crate::simulators::android::emulators::{Deps as AndroidDeps, Emulators, launch};
use crate::simulators::android::sdk::android_home;
use crate::simulators::android::video::record;
use crate::simulators::apps::dropped::DroppedApps;
use crate::simulators::apps::node::{installed_nodes, node_folder};
use crate::simulators::apps::projects::{IosProjects, SessionPlaces, is_ios_project};
use crate::simulators::apps::{Deps as AppsDeps, OnLine, Program, SimulatorApps, Start, Started, mark, metro, starter};
use crate::simulators::devices::{place_of_simulator, session_of_simulator};
use crate::simulators::film::film_screen;
use crate::simulators::host::{Host, NodeHost, host_environment};
use crate::simulators::manager::{Picture, Quality};
use crate::simulators::phones::Phones;
use crate::simulators::pointed;
use crate::simulators::settings::{SettingsControl, SettingsDeps};
use crate::simulators::{Deps, Run, RunOptions, Simulators, run, run_detached, run_in, shot_in};
use crate::web::http::sides::{self, ClientSocket, Pictures};

/// The process of the simulators, as it lies beside the program; in the repository, where its sources are.
const HOST_SCRIPT: &str = "simulator-host.mjs";
/// The window of macOS that asks which app to install.
const PICK_APP: &str = r#"POSIX path of (choose file of type {"com.apple.application-bundle"})"#;
const PICKING: Duration = Duration::from_secs(10 * 60);
const SIMULATOR_LANE: f64 = 97.0;
const READ_AGAIN: Duration = Duration::from_millis(800);
const TOO_OLD: Duration = Duration::from_secs(5);
const READING: Duration = Duration::from_secs(8);
const SETTLED: Duration = Duration::from_millis(600);
const MAX_READS: u32 = 5;

type Reading = Shared<LocalBoxFuture<'static, Rc<Vec<ScreenElement>>>>;

#[derive(Clone, PartialEq)]
struct Look {
    udid: String,
    orientation: SimulatorOrientation,
    fold: Option<SimulatorFold>,
    act: Option<SimulatorAct>,
    agent_touches: f64,
    user_moves: u64,
}

struct OnScreen {
    look: Option<Look>,
    elements: Option<Rc<Vec<ScreenElement>>>,
    read: Instant,
    reading: Option<Reading>,
}

struct Moved {
    times: u64,
    last: Instant,
}

pub struct Simulator {
    hub: Rc<Hub>,
    /// made at the start, on the server's LocalSet: it starts tasks of its own
    plugged: OnceCell<Rc<Plugged>>,
    ios: Rc<IosFolders>,
}

struct Plugged {
    hub: Rc<Hub>,
    phones: Rc<Phones>,
    settings: Rc<SettingsControl>,
    apps: Rc<SimulatorApps>,
    /// the server's own programs, as `run` gives them
    run: Run,
    dropped: DroppedApps,
    on_screen: RefCell<HashMap<String, OnScreen>>,
    moved: RefCell<HashMap<String, Moved>>,
    hovers: Cell<u64>,
    /// the phones watching a screen, each cut off once unlinked
    viewers: RefCell<Vec<(String, oneshot::Sender<()>)>>,
}

/// The sessions' folders with an app for a phone: their windows show the Simulator tab.
#[derive(Default)]
struct IosFolders {
    projects: IosProjects,
    places: RefCell<SessionPlaces>,
    told: RefCell<Vec<String>>,
}

impl IosFolders {
    /// Looks at the folders of the sessions at work, and tells the pages when those with an app changed.
    fn look(&self, hub: &Hub) -> Vec<String> {
        let Some(app) = hub.app() else { return self.told.borrow().clone() };
        let (home, now) = (PathBuf::from(&hub.home), crate::base::now_ms());
        let mut found: Vec<String> = app.sessions.manager.list().into_iter().filter(|session| !is_over(session)).map(|session| session.cwd).collect();
        found.sort_unstable();
        found.dedup();
        found.retain(|cwd| self.projects.has(Path::new(cwd), now, |folder| is_ios_project(folder, &home)));
        if *self.told.borrow() != found {
            self.told.borrow_mut().clone_from(&found);
            hub.broadcast(OwnMessage::IosFolders { folders: found.clone() });
        }
        found
    }
}

/// What a build of a project may read, and what runs it: never the server's own environment. Gradle is told where the
/// Android SDK is.
fn code_environment(hub: &Hub) -> Environment {
    let mut environment = android_home(&hub.env, std::env::consts::OS, Path::new(&hub.home));
    environment.extend(without_claude_only(&build_claude_environment(&hub.env, &hub.config().passthrough)));
    environment.insert("EXPO_NO_TELEMETRY".to_owned(), "1".to_owned());
    environment
}

/// The process of the sharp picture and that of the light one, both run by this computer's Node.
fn hosts(hub: &Hub) -> (Rc<dyn Host>, Rc<dyn Host>) {
    let beside = std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join(HOST_SCRIPT))).filter(|script| script.is_file());
    let script = beside.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../native/package").join(HOST_SCRIPT));
    let host = |light| -> Rc<dyn Host> {
        let needs_node = || st().simulator.needs_node.to_owned();
        let given = host_environment(&hub.env, light);
        let mut host = NodeHost::new(script.clone(), hub.env.clone(), PathBuf::from(&hub.home), Vec::new(), given, needs_node);
        // serve-sim asks for it
        host.min = 20;
        Rc::new(host)
    };
    (host(false), host(true))
}

/// A picture, a video or a contact, as a device's photo library and contacts take them.
fn is_media(file: &Path) -> bool {
    let kinds = ["jpg", "jpeg", "png", "heic", "gif", "mp4", "mov", "m4v", "vcf"];
    file.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| kinds.iter().any(|each| kind.eq_ignore_ascii_case(each)))
}

/// The buttons that go to every device of a session at once, when its gestures do.
fn shared_button(action: &SimulatorAction) -> bool {
    use SimulatorAction as A;
    matches!(action, A::Home | A::Back | A::Rotate { .. } | A::Lock | A::AppSwitcher | A::VolumeUp | A::VolumeDown)
}

/// However it ends (rest, end, a run capped, a branch merged): no simulator for it, nothing would shut it down.
fn is_over(session: &SessionInfo) -> bool {
    session.state == SessionState::Closed || session.resting == Some(true)
}

/// What a device of a session became: told to the pages, and to the app launched on it.
fn shown_by(hub: Rc<Hub>, apps: Rc<OnceCell<Weak<SimulatorApps>>>) -> impl Fn(&str, Option<SimulatorState>) {
    move |id, simulator| {
        let shown = simulator.as_ref().map(|simulator| (simulator.udid.clone(), simulator.phase.clone()));
        hub.broadcast(OwnMessage::Simulator { session_id: id.to_owned(), simulator });
        let Some(apps) = apps.get().and_then(Weak::upgrade) else { return };
        let shown = shown.as_ref().map(|(udid, phase)| (udid.as_str(), phase.clone()));
        match place_of_simulator(id) {
            Some(0) => apps.device_changed(id, shown),
            _ => apps.beside_changed(session_of_simulator(id), shown),
        }
    }
}

/// Follows what `adb` prints about an emulator, in a process group of its own.
fn follow(emulators: &Emulators, udid: &str, args: Vec<String>, on_line: OnLine) -> Result<Started, String> {
    let (program, before, environment) = emulators.adb_for(udid).ok_or("no simulator is live in this session")?;
    Ok(starter(environment)(Program { program, args: before.into_iter().chain(args).collect(), cwd: None, node: None, on_line }))
}

fn shown(element: &ScreenElement) -> PageElement {
    PageElement { label: pointed::name_of(element), at: pointed::box_of(element), text: None, picture: None }
}

async fn read_screen(phones: &Phones, id: &str) -> Rc<Vec<ScreenElement>> {
    let read = tokio::time::timeout(READING, phones.elements(id)).await;
    Rc::new(read.ok().and_then(Result::ok).and_then(|(_, elements)| elements).unwrap_or_default())
}

impl Plugged {
    fn moves(&self, id: &str) {
        let mut all = self.moved.borrow_mut();
        let moved = all.entry(session_of_simulator(id).to_owned()).or_insert_with(|| Moved { times: 0, last: Instant::now() });
        (moved.times, moved.last) = (moved.times + 1, Instant::now());
    }

    fn look(&self, id: &str) -> Option<Look> {
        let state = self.state_of(id)?;
        let user_moves = self.moved.borrow().get(session_of_simulator(id)).map_or(0, |moved| moved.times);
        let agent_touches = state.pointer.map_or(0.0, |pointer| pointer.touches.0);
        Some(Look { udid: state.udid, orientation: state.orientation, fold: state.fold, act: state.act, agent_touches, user_moves })
    }

    fn state_of(&self, id: &str) -> Option<SimulatorState> {
        self.phones.states().into_iter().find(|(each, _)| each == id).map(|(_, state)| state)
    }

    async fn settled(&self, id: &str) {
        loop {
            let since = self.moved.borrow().get(session_of_simulator(id)).map_or(SETTLED, |moved| moved.last.elapsed());
            if since >= SETTLED {
                return;
            }
            tokio::time::sleep(SETTLED.saturating_sub(since)).await;
        }
    }

    async fn read_still(&self, id: &str) -> Rc<Vec<ScreenElement>> {
        let mut tries = 0;
        loop {
            self.settled(id).await;
            let look = self.look(id);
            let elements = read_screen(&self.phones, id).await;
            tries += 1;
            if look == self.look(id) || tries == MAX_READS {
                self.on_screen.borrow_mut().insert(id.to_owned(), OnScreen { look, elements: Some(elements.clone()), read: Instant::now(), reading: None });
                return elements;
            }
        }
    }

    fn on_screen(self: &Rc<Self>, id: &str) -> Result<Rc<Vec<ScreenElement>>, Reading> {
        let look = self.look(id);
        let mut all = self.on_screen.borrow_mut();
        all.retain(|_, seen| seen.reading.is_some() || seen.read.elapsed() < TOO_OLD);
        let seen = all.entry(id.to_owned()).or_insert_with(|| OnScreen { look: None, elements: None, read: Instant::now(), reading: None });
        if seen.look != look {
            (seen.look, seen.elements) = (look, None);
        }
        let known = seen.elements.clone();
        let old = known.is_none() || seen.read.elapsed() >= READ_AGAIN;
        if let Some(known) = known.clone().filter(|_| !old) {
            return Ok(known);
        }
        let reading = seen.reading.get_or_insert_with(|| {
            let (plugged, id) = (self.clone(), id.to_owned());
            let reading = async move { plugged.read_still(&id).await }.boxed_local().shared();
            spawn_local(reading.clone());
            reading
        });
        known.ok_or_else(|| reading.clone())
    }

    fn found(&self, elements: &[ScreenElement], id: &str, (x, y): (f64, f64)) -> Option<(ScreenElement, Vec<String>)> {
        if let Some(element) = pointed::element_at(elements, x, y) {
            return Some((element.clone(), Vec::new()));
        }
        let state = self.state_of(id)?;
        let size = state.size.map(|size| (size.width.0, size.height.0))?;
        let size = if state.orientation == SimulatorOrientation::LandscapeLeft { (size.1, size.0) } else { size };
        Some((pointed::area_at((x, y), size, st().prompt.screen_area), pointed::names_near(elements, (x, y), size)))
    }

    async fn pointed(self: &Rc<Self>, id: &str, at: (f64, f64)) -> Option<PageElement> {
        let elements = match self.on_screen(id) {
            Ok(elements) => elements,
            Err(reading) => reading.await,
        };
        let screen = self.phones.capture(id).await.ok()?;
        let (element, near) = self.found(&elements, id, at)?;
        let device = self.state_of(id).map(|state| format!("{}, {}", state.name, state.version)).unwrap_or_default();
        let mut found = shown(&element);
        found.text = Some(pointed::told(&element, &near, &device, st().prompt.screen_element));
        let place = found.at.clone();
        found.picture = tokio::task::spawn_blocking(move || pointed::cut(&screen, &place)).await.ok().flatten().map(|cut| BASE64_STANDARD.encode(cut));
        Some(found)
    }

    /// `run` and `hosts`: the server's own programs; `code` and `start`: those that run what a session's folder holds.
    /// `os` and `arch` are those the iOS simulators are looked for on.
    fn new(hub: &Rc<Hub>, os: &'static str, arch: &'static str, (run, code, start): (Run, Run, Start), (host, light_host): (Rc<dyn Host>, Rc<dyn Host>)) -> Self {
        let data_dir = hub.config().data_dir.clone();
        let apps_of: Rc<OnceCell<Weak<SimulatorApps>>> = Rc::default();
        // each engine asks the other whose places are taken
        let android_of: Rc<OnceCell<Weak<Emulators>>> = Rc::default();
        let (supported, log, android, apps) = (hub.clone(), hub.clone(), android_of.clone(), apps_of.clone());
        let devices = Simulators::new(Deps {
            os,
            arch,
            file: data_dir.join("simulators.json"),
            host,
            light_host,
            run: run.clone(),
            run_detached: Box::new(run_detached),
            film: Box::new(film_screen),
            held: Box::new(move |id| android.get().and_then(Weak::upgrade).is_some_and(|android| android.holding(id))),
            on_state: Box::new(shown_by(hub.clone(), apps)),
            on_support: Box::new(move |support| supported.broadcast(OwnMessage::SimulatorSupport { support: support.clone() })),
            log: Box::new(move |what, why| log.log(what, why)),
            now: Box::new(crate::base::now_ms),
        });
        let (supported, log, ios, apps) = (hub.clone(), hub.clone(), Rc::downgrade(&devices), apps_of.clone());
        let emulators = Emulators::new(AndroidDeps {
            os: std::env::consts::OS,
            env: hub.env.clone(),
            home: PathBuf::from(&hub.home),
            file: data_dir.join("emulators.json"),
            programs: Box::new(|environment| (run_in(environment.clone()), shot_in(environment))),
            run_detached: Box::new(run_detached),
            launch: launch(),
            record: Rc::new(record),
            connect: Box::new(|port, token| Rc::new(EmulatorControl::new(port, token))),
            held: Box::new(move |id| ios.upgrade().is_some_and(|ios| ios.holding(id))),
            on_state: Box::new(shown_by(hub.clone(), apps)),
            on_support: Box::new(move |support| supported.broadcast(OwnMessage::AndroidSupport { support: support.clone() })),
            log: Box::new(move |what, why| log.log(what, why)),
            now: Box::new(crate::base::now_ms),
        });
        let _ = android_of.set(Rc::downgrade(&emulators));
        let gone = shown_by(hub.clone(), apps_of.clone());
        let phones = Rc::new(Phones::new(devices, emulators, Box::new(move |id| gone(id, None))));
        let apps = Self::apps(hub, &phones, code, start);
        let _ = apps_of.set(Rc::downgrade(&apps));
        let (live, erased, told, app_of, asked) = (phones.clone(), phones.clone(), hub.clone(), apps.clone(), phones.android.clone());
        let uploads = uploads_folder(&data_dir);
        let settings = SettingsControl::new(SettingsDeps {
            run: run.clone(),
            devices: PathBuf::from(&hub.home).join("Library/Developer/CoreSimulator/Devices"),
            live_device: Box::new(move |id| live_udid(&live, id)),
            adb: Box::new(move |udid| asked.adb_of(udid)),
            app_of: Box::new(move |id| app_of.state(session_of_simulator(id)).and_then(|app| app.bundle_id)),
            media: Box::new(move |upload| upload_path(&uploads, upload).filter(|file| is_media(file))),
            erase: Box::new(move |id| {
                let phones = erased.clone();
                async move { phones.erase(&id).await.map_err(|error| error.to_string()) }.boxed_local()
            }),
            on_state: Box::new(move |id, settings| told.broadcast(OwnMessage::SimulatorSettings { session_id: id.to_owned(), settings })),
        });
        Self {
            hub: hub.clone(),
            phones,
            settings: Rc::new(settings),
            apps,
            run,
            dropped: DroppedApps::default(),
            on_screen: RefCell::default(),
            moved: RefCell::default(),
            hovers: Cell::default(),
            viewers: RefCell::default(),
        }
    }

    fn apps(hub: &Rc<Hub>, phones: &Rc<Phones>, code: Run, start: Start) -> Rc<SimulatorApps> {
        let data_dir = hub.config().data_dir.clone();
        let (home, node_run) = (PathBuf::from(&hub.home), code.clone());
        let (folders, started, live, beside, told, lines, log) = (hub.clone(), phones.clone(), phones.clone(), phones.clone(), hub.clone(), hub.clone(), hub.clone());
        let (asked, followed) = (phones.android.clone(), phones.android.clone());
        SimulatorApps::new(AppsDeps {
            file: Some(data_dir.join("simulator-apps.json")),
            times_file: Some(data_dir.join("simulator-launches.json")),
            metro_port: metro::FIRST_PORT,
            node_for: Box::new(move |root| {
                let (home, run) = (home.clone(), node_run.clone());
                async move { node_folder(&root, &run, installed_nodes(&home)).await }.boxed_local()
            }),
            run: code,
            start,
            folder_of: Box::new(move |id| {
                let sessions = folders.app()?;
                let awake = sessions.sessions.manager.list().iter().any(|each| each.id == id && !is_over(each));
                sessions.sessions.manager.code_folder(id).filter(|_| awake).map(PathBuf::from)
            }),
            device: Box::new(move |id, kind| {
                let (phones, id) = (started.clone(), id.to_owned());
                async move { phones.ensure(&id, kind).await.map_err(|error| error.to_string()) }.boxed_local()
            }),
            adb: Box::new(move |udid| asked.adb_of(udid)),
            follow_adb: Box::new(move |udid, args, on_line| follow(&followed, udid, args, on_line)),
            live_device: Box::new(move |id| live_udid(&live, id)),
            beside: Box::new(move |id| beside.live_of(id).iter().filter(|each| *each != id).filter_map(|each| live_udid(&beside, each)).collect()),
            mark: Box::new(|folder| mark::source_mark(folder).boxed_local()),
            on_state: Box::new(move |id, app| told.broadcast(OwnMessage::SimulatorApp { session_id: id.to_owned(), app })),
            on_log: Box::new(move |id, entries, cleared| lines.broadcast(OwnMessage::SimulatorLog { session_id: id.to_owned(), entries, cleared })),
            log: Box::new(move |what, why| log.log(what, Some(&why))),
            now: Box::new(crate::base::now_ms),
        })
    }

    /// The buttons of the app; an app to install comes from the page's drop, or from a window of macOS on this computer.
    async fn app_action(&self, page: &Page, id: &str, action: SimulatorAppAction) -> Result<(), String> {
        use SimulatorAppAction as A;
        // what changes the apps of the device is answered with their list
        let listed = matches!(action, A::Installed | A::Open { .. } | A::Close { .. } | A::Uninstall { .. } | A::Install { .. } | A::Pick);
        match action {
            A::Install { upload } => {
                let app = self.dropped.path(&upload).ok_or("this is no app for a phone")?;
                let installed = self.apps.install(id, &app).await;
                self.dropped.drop_app(&upload);
                installed?;
            }
            A::Pick => {
                let args = ["-e".to_owned(), PICK_APP.to_owned()];
                let picked = (self.run)("/usr/bin/osascript", &args, RunOptions { timeout: Some(PICKING), ..RunOptions::default() }).await;
                let app = picked.stdout.trim();
                // the window closed without a choice is no error
                if picked.code == 0 && !app.is_empty() {
                    self.apps.install(id, Path::new(app)).await?;
                }
            }
            action => self.apps.act(id, action).await?,
        }
        if listed {
            let apps = self.apps.installed(id).await?;
            self.hub.send(page, OwnMessage::InstalledApps { session_id: id.to_owned(), apps });
        }
        Ok(())
    }

    /// Ends once that phone is unlinked; never for this computer.
    fn cut(&self, device_id: Option<String>) -> LocalBoxFuture<'static, ()> {
        let Some(device_id) = device_id else { return std::future::pending().boxed_local() };
        let (cut, unlinked) = oneshot::channel();
        let mut viewers = self.viewers.borrow_mut();
        viewers.retain(|(_, cut)| !cut.is_closed());
        viewers.push((device_id, cut));
        async move {
            if unlinked.await.is_err() {
                std::future::pending::<()>().await;
            }
        }
        .boxed_local()
    }

    fn cut_off(&self, device_ids: &[String]) {
        let gone: Vec<_> = self.viewers.borrow_mut().extract_if(.., |(device, _)| device_ids.contains(device)).collect();
        for (_, cut) in gone {
            let _ = cut.send(());
        }
    }
}

fn live_udid(phones: &Phones, id: &str) -> Option<String> {
    let found = phones.states().into_iter().find(|(each, _)| each == id);
    found.filter(|(_, state)| state.phase == SimulatorPhase::Live).map(|(_, state)| state.udid)
}

/// What the server's addresses ask (web/http/simulators.rs).
struct Screens(Rc<Plugged>);

impl sides::Simulators for Screens {
    fn watch(&self, session_id: String, device_id: Option<String>) -> LocalBoxFuture<'static, Result<Option<(String, Pictures)>, String>> {
        let (phones, cut) = (self.0.phones.clone(), self.0.cut(device_id));
        async move {
            let watched = phones.watch(&session_id).await.map_err(|error| error.to_string())?;
            Ok(watched.map(|(kind, left, pictures)| {
                let over = async move {
                    tokio::select! {
                        () = left => {}
                        () = cut => {}
                    }
                };
                (kind, Box::pin(pictures.take_until(over.boxed_local())) as Pictures)
            }))
        }
        .boxed_local()
    }

    fn stream(&self, session_id: String, device_id: Option<String>, socket: ClientSocket, quality: Option<String>) -> LocalBoxFuture<'static, ()> {
        let (phones, cut) = (self.0.phones.clone(), self.0.cut(device_id));
        let quality = match quality.as_deref() {
            Some("sharp") => Quality::Sharp,
            Some("light") => Quality::Light,
            _ => Quality::Auto,
        };
        async move {
            tokio::select! {
                () = phones.stream(&session_id, socket, quality) => {}
                () = cut => {}
            }
        }
        .boxed_local()
    }

    fn capture(&self, session_id: String) -> LocalBoxFuture<'static, Option<Vec<u8>>> {
        let phones = self.0.phones.clone();
        async move { phones.capture(&session_id).await.ok() }.boxed_local()
    }

    fn film(&self, session_id: &str) -> Option<PathBuf> {
        self.0.phones.film(session_id)
    }

    fn drop_app(&self, upload: String, name: String, bytes: Vec<u8>) -> LocalBoxFuture<'static, std::io::Result<bool>> {
        let plugged = self.0.clone();
        async move { plugged.dropped.add(&upload, &name, &Bytes::from(bytes)).await }.boxed_local()
    }
}

/// What the sessions' agent asks of the simulators (mcp/simulators): each call goes on by itself once asked.
struct Driven(Rc<Plugged>);

impl Driven {
    fn phones<T: 'static, F: Future<Output = Result<T, crate::simulators::Error>>>(&self, call: impl FnOnce(Rc<Phones>) -> F + 'static) -> Device<T> {
        let phones = self.0.phones.clone();
        async move { call(phones).await }.boxed_local()
    }

    fn apps<T: 'static, F: Future<Output = T>>(&self, call: impl FnOnce(Rc<SimulatorApps>) -> F + 'static) -> LocalBoxFuture<'static, T> {
        let apps = self.0.apps.clone();
        async move { call(apps).await }.boxed_local()
    }
}

impl SimulatorApi for Driven {
    fn states(&self) -> Vec<(String, SimulatorState)> {
        self.0.phones.states()
    }

    fn devices(&self) -> Device<Vec<SimulatorDevice>> {
        self.phones(async |phones| phones.devices().await)
    }

    fn start(&self, id: &str, udid: &str) -> Device<()> {
        let (id, udid) = (id.to_owned(), udid.to_owned());
        self.phones(async move |phones| phones.start(&id, &udid).await)
    }

    fn start_beside(&self, id: &str, udid: &str) -> Device<Option<String>> {
        let (id, udid) = (id.to_owned(), udid.to_owned());
        self.phones(async move |phones| phones.start_beside(&id, &udid).await)
    }

    fn stop(&self, id: &str) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| {
            phones.stop(&id).await;
            Ok(())
        })
    }

    fn touch(&self, id: &str, x: f64, y: f64, held: Duration) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.touch(&id, x, y, held).await)
    }

    fn swipe(&self, id: &str, from: (f64, f64), to: (f64, f64), over: Duration) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.swipe(&id, from, to, over).await)
    }

    fn write(&self, id: &str, text: &str) -> Device<()> {
        let (id, text) = (id.to_owned(), text.to_owned());
        self.phones(async move |phones| phones.write(&id, &text).await)
    }

    fn home(&self, id: &str) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.home(&id))
    }

    fn back(&self, id: &str) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.back(&id))
    }

    fn rotate(&self, id: &str) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.rotate(&id).await)
    }

    fn fold(&self, id: &str, to: SimulatorFold) -> Device<()> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.fold_and_wait(&id, to).await)
    }

    fn look(&self, id: &str) -> Device<Picture> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.look(&id).await)
    }

    fn agent_size(&self, id: &str) -> Result<(u32, u32), crate::simulators::Error> {
        self.0.phones.agent_size(id)
    }

    fn list_elements(&self, id: &str) -> Device<String> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.list_elements(&id).await)
    }

    fn touch_element(&self, id: &str, element: &str, long: bool) -> Device<String> {
        let (id, element) = (id.to_owned(), element.to_owned());
        self.phones(async move |phones| phones.touch_element(&id, &element, long).await)
    }

    fn settle(&self, id: &str) -> Device<String> {
        let id = id.to_owned();
        self.phones(async move |phones| phones.settle(&id).await)
    }

    fn app_state(&self, session_id: &str) -> Option<SimulatorApp> {
        self.0.apps.state(session_id)
    }

    fn app_look(&self, session_id: &str) -> Option<SimulatorApp> {
        self.0.apps.look(session_id)
    }

    fn app_choose(&self, session_id: &str, app: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let (session_id, app) = (session_id.to_owned(), app.to_owned());
        self.apps(async move |apps| apps.act(&session_id, SimulatorAppAction::Choose { app: Some(app), configuration: None, relaunch: None }).await)
    }

    fn app_launch(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let session_id = session_id.to_owned();
        self.apps(async move |apps| apps.launch(&session_id).await)
    }

    fn app_reload(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let session_id = session_id.to_owned();
        self.apps(async move |apps| apps.reload(&session_id).await)
    }

    fn app_ended(&self, session_id: &str) -> LocalBoxFuture<'static, ()> {
        let session_id = session_id.to_owned();
        self.apps(async move |apps| apps.ended(&session_id).await)
    }

    fn app_stop(&self, session_id: &str) {
        self.0.apps.stop(session_id);
    }

    fn app_logs(&self, session_id: &str) -> Vec<AppLog> {
        self.0.apps.logs(session_id)
    }

    fn settings_act(&self, id: &str, action: SimulatorSettingsAction) -> LocalBoxFuture<'static, Result<(), String>> {
        let (settings, id) = (self.0.settings.clone(), id.to_owned());
        async move { settings.act(&id, action).await.map(drop) }.boxed_local()
    }

    fn settings_read(&self, id: &str) -> LocalBoxFuture<'static, Result<SimulatorSettings, String>> {
        let (settings, id) = (self.0.settings.clone(), id.to_owned());
        async move { settings.read(&id, None).await }.boxed_local()
    }
}

impl Simulator {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), plugged: OnceCell::new(), ios: Rc::default() }
    }

    fn plugged(&self) -> &Rc<Plugged> {
        self.plugged.get_or_init(|| {
            let environment = code_environment(&self.hub);
            let programs = (run(), run_in(environment.clone()), starter(environment));
            Rc::new(Plugged::new(&self.hub, std::env::consts::OS, std::env::consts::ARCH, programs, hosts(&self.hub)))
        })
    }

    /// Makes the simulators, once, on a computer of this kind.
    pub fn plug(&self, os: &'static str, arch: &'static str, run: Run, start: Start, hosts: (Rc<dyn Host>, Rc<dyn Host>)) {
        self.plugged.get_or_init(|| Rc::new(Plugged::new(&self.hub, os, arch, (run.clone(), run, start), hosts)));
    }

    /// Whether a session is offered the simulator tools: its folder holds an app for a phone, or it has a device.
    pub fn offered_to(&self, session_id: &str) -> bool {
        let phones = self.phones();
        let Some(app) = self.hub.app() else { return false };
        let Some(session) = app.sessions.manager.list().into_iter().find(|session| session.id == session_id) else { return false };
        let home = PathBuf::from(&self.hub.home);
        phones.ready()
            && (self.ios.projects.has(Path::new(&session.cwd), crate::base::now_ms(), |folder| is_ios_project(folder, &home))
                || phones.states().iter().any(|(id, _)| id == session_id))
    }

    /// The devices and the apps as the sessions' agent drives them.
    pub fn for_agents(&self) -> Rc<dyn SimulatorApi> {
        Rc::new(Driven(self.plugged().clone()))
    }

    /// The apps of the sessions' folders, as the sessions' agent launches them too.
    pub fn apps(&self) -> &Rc<SimulatorApps> {
        &self.plugged().apps
    }

    pub fn web(&self) -> Option<Rc<dyn sides::Simulators>> {
        Some(Rc::new(Screens(self.plugged().clone())))
    }

    /// Cuts the screens these devices watch: at once, once unlinked.
    pub fn cut_off(&self, device_ids: &[String]) {
        if let Some(plugged) = self.plugged.get() {
            plugged.cut_off(device_ids);
        }
    }

    pub fn phones(&self) -> &Rc<Phones> {
        &self.plugged().phones
    }

    /// Whether the session of a device is there and at work.
    fn awake(&self, id: &str) -> bool {
        let session = session_of_simulator(id);
        self.hub.app().is_some_and(|app| app.sessions.manager.list().iter().any(|each| each.id == session && !is_over(each)))
    }

    /// Every device of the session leaves it, and its app, without making anyone wait.
    fn leave(&self, session_id: &str) {
        // not made: nothing was ever started
        let Some(plugged) = self.plugged.get() else { return };
        plugged.apps.leave(session_id, true);
        let (phones, session_id) = (plugged.phones.clone(), session_id.to_owned());
        spawn_local(async move { phones.stop_all(&session_id).await });
    }

    /// Looks at the folders again once what is told now is over.
    fn look_for_folders(&self) {
        let (hub, ios) = (self.hub.clone(), self.ios.clone());
        spawn_local(async move { drop(ios.look(&hub)) });
    }

    /// A session changed: one at rest or ended has no simulator.
    pub fn session_changed(&self, session: &SessionInfo) {
        let folder = (!is_over(session)).then_some(session.cwd.as_str());
        if self.ios.places.borrow_mut().moved(&session.id, folder, crate::base::now_ms()) {
            self.look_for_folders();
        }
        if is_over(session) {
            self.leave(&session.id);
        }
    }

    pub fn session_forgotten(&self, session_id: &str) {
        self.ios.places.borrow_mut().forget(session_id);
        self.look_for_folders();
        self.leave(session_id);
    }

    /// A turn of the session ended: its app is launched again if the user asked for it and its files changed.
    pub fn turn_ended(&self, session_id: &str) {
        let Some(plugged) = self.plugged.get() else { return };
        let (apps, session_id) = (plugged.apps.clone(), session_id.to_owned());
        spawn_local(async move { apps.turn_ended(&session_id).await });
    }

    /// The buttons of the page over the device.
    async fn act(&self, page: &Page, id: &str, mut action: SimulatorAction, all: bool) -> Result<(), crate::simulators::Error> {
        let phones = self.phones();
        // all to the same side, wherever each one was
        if all
            && matches!(action, SimulatorAction::Rotate { .. })
            && let Some((_, state)) = phones.states().into_iter().find(|(each, _)| each == id)
        {
            let to = if state.orientation == SimulatorOrientation::Portrait { SimulatorOrientation::LandscapeLeft } else { SimulatorOrientation::Portrait };
            action = SimulatorAction::Rotate { to: Some(to) };
        }
        let ids = if all && shared_button(&action) { phones.live_of(session_of_simulator(id)) } else { vec![id.to_owned()] };
        join_all(ids.iter().map(|id| phones.act(id, action.clone()))).await.into_iter().collect::<Result<(), _>>()?;
        if action == SimulatorAction::Elements {
            let (udid, elements) = phones.elements(id).await.unwrap_or_default();
            self.hub.send(page, OwnMessage::SimulatorElements { session_id: id.to_owned(), udid, elements });
        }
        if action == SimulatorAction::Devices {
            self.hub.send(page, OwnMessage::SimulatorDevices { devices: phones.devices().await? });
        }
        Ok(())
    }

    async fn point(&self, page: &Page, id: &str, at: (f64, f64), pick: bool) {
        let plugged = self.plugged();
        let tell = |element| self.hub.send(page, OwnMessage::PointedElement { session_id: id.to_owned(), lane: Num(SIMULATOR_LANE), pick, element });
        let hover = plugged.hovers.get() + 1;
        plugged.hovers.set(hover);
        let mut element = if pick {
            plugged.pointed(id, at).await
        } else {
            let elements = match plugged.on_screen(id) {
                Ok(elements) => elements,
                Err(reading) => {
                    tell(None);
                    reading.await
                }
            };
            if plugged.hovers.get() != hover {
                return;
            }
            plugged.found(&elements, id, at).map(|(element, _)| shown(&element))
        };
        if let (Some(found), Some(app)) = (&mut element, self.hub.app()) {
            let hide = |text: &mut String| *text = mask_known(text, &app.known_secrets(), true);
            hide(&mut found.label);
            found.text.iter_mut().for_each(hide);
        }
        tell(element);
    }

    async fn set(&self, id: &str, action: SimulatorSettingsAction) -> Result<(), String> {
        let settings = self.plugged().settings.clone();
        settings
            .act(id, action)
            .await
            .map(drop)
            .map_err(|why| if why.to_lowercase().contains("not authorized") { st().simulator.push_refused.to_owned() } else { (st().simulator.failed)(&why) })
    }
}

impl Area for Simulator {
    /// Looks for Xcode and the Android SDK, and shuts down what a crash left on, without holding the start back.
    async fn start(&self) -> std::io::Result<()> {
        let phones = self.phones().clone();
        spawn_local(async move {
            tokio::join!(phones.ios.init(), phones.android.init());
        });
        Ok(())
    }

    /// Kept to this computer's browsers, and to phones with full access, by the devices' scopes before it gets here.
    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        match message {
            ClientMessage::Simulator { session_id, action: SimulatorAction::Point { x, y, pick }, .. } => {
                if self.awake(&session_id) {
                    self.point(&from.page, &session_id, (x.0, y.0), pick).await;
                }
            }
            ClientMessage::Simulator { session_id, action, all } => {
                if self.awake(&session_id) {
                    if !matches!(action, SimulatorAction::Elements | SimulatorAction::Devices) {
                        self.plugged().moves(&session_id);
                    }
                    self.act(&from.page, &session_id, action, all).await.map_err(|error| {
                        self.hub.log("simulator", Some(&error.to_string()));
                        (st().simulator.failed)(&error.to_string())
                    })?;
                }
            }
            // a touch lost while the simulator goes off is not worth telling
            ClientMessage::SimulatorInput { session_id, input, all } => {
                self.plugged().moves(&session_id);
                let phones = self.phones();
                let ids = if all { phones.live_of(session_of_simulator(&session_id)) } else { vec![session_id] };
                join_all(ids.iter().map(|id| phones.input(id, input.clone()))).await;
            }
            ClientMessage::SimulatorSettings { session_id, action } => {
                if self.awake(&session_id) {
                    self.plugged().moves(&session_id);
                    self.set(&session_id, action).await?;
                }
            }
            ClientMessage::SimulatorApp { session_id, action } => {
                if self.awake(&session_id) {
                    self.plugged().moves(&session_id);
                    self.plugged().app_action(&from.page, &session_id, action).await.map_err(|why| {
                        self.hub.log("simulator app", Some(&why));
                        (st().simulator.failed)(&why)
                    })?;
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    /// Nothing for a linked computer: the simulators run and are driven at this one, with the builds of its apps.
    fn hello(&self, hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        if page.computer() {
            return Vec::new();
        }
        let phones = self.phones();
        hello.simulators = Some(phones.states().into_iter().collect());
        hello.simulator_support = Some(phones.ios.support());
        hello.android_support = Some(phones.android.support());
        hello.simulator_apps = Some(self.apps().states().into_iter().collect());
        hello.ios_folders = Some(self.ios.look(&self.hub));
        Vec::new()
    }

    async fn shutdown(&self) {
        if let Some(plugged) = self.plugged.get() {
            plugged.apps.shutdown();
            plugged.dropped.shutdown();
            plugged.phones.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use futures_util::FutureExt;
    use futures_util::future::{LocalBoxFuture, ready};
    use serde_json::{Value, json};
    use shared::types::{ClientMessage, SessionInfo};
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::Simulator;
    use crate::app::App;
    use crate::app::areas::terminal::tests::{Screen, on_a_session, screen};
    use crate::app::areas::{Area, Asker};
    use crate::app::hub::Page;
    use crate::i18n::st;
    use crate::simulators::apps::{Start, Started};
    use crate::simulators::host::{Gone, Host};
    use crate::simulators::{Ran, Run};
    use crate::web::http::socket;
    use crate::web::messages::parse_client_message;
    use crate::web::security::Principal;

    const PRO: &str = "AAAAAAAA-0000-0000-0000-000000000001";

    /// The app holds no Node: what shows the devices runs on this computer's, as with a server alone.
    #[cfg(unix)]
    #[tokio::test]
    async fn under_the_app_the_devices_are_shown_by_the_node_of_this_computer() {
        use crate::base::environment::Environment;
        use crate::keys::app_port::AppPort;
        use std::os::unix::fs::PermissionsExt;
        use std::time::Duration;
        let folder = tempfile::tempdir().unwrap();
        let node = folder.path().join("node");
        // `node --version` for the one who looks for it, then the host script, which says where it listens
        std::fs::write(&node, "#!/bin/sh\n[ \"$1\" = --version ] && { echo v22.0.0; exit 0; }\necho '{\"address\":\"http://127.0.0.1:1/made-up\"}'\nread -r _\n").unwrap();
        std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env =
            Environment::from([("OFFICE_DIR".to_owned(), folder.path().to_string_lossy().into_owned()), ("PATH".to_owned(), format!("{}:/usr/bin:/bin", folder.path().display()))]);
        tokio::task::LocalSet::new()
            .run_until(async {
                let (app_port, _events) = AppPort::new(std::io::empty(), std::io::sink());
                let app = crate::app::tests::app_from(folder.path(), env, Some(app_port), Vec::new());
                let (host, _) = super::hosts(&app.hub);
                let address = tokio::time::timeout(Duration::from_secs(20), host.start(Box::new(|| {}))).await.expect("an address");
                assert_eq!(address, Ok("http://127.0.0.1:1/made-up".to_owned()));
                host.stop();
            })
            .await;
    }

    /// No serve-sim: a device boots, and its picture does not come.
    struct NoHost;

    impl Host for NoHost {
        fn start(&self, _: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
            ready(Err("no picture here".to_owned())).boxed_local()
        }
        fn stop(&self) {}
    }

    fn mac() -> Run {
        Rc::new(|_: &str, args: &[String], _| {
            let listed = json!({ "devices": { "com.apple.CoreSimulator.SimRuntime.iOS-27-3": [{ "udid": PRO, "name": "iPhone 18 Pro", "state": "Shutdown" }] } });
            let stdout = if args.get(1).is_some_and(|verb| verb == "list") { listed.to_string() } else { String::new() };
            ready(Ran { code: 0, stdout, stderr: String::new() }).boxed_local()
        })
    }

    /// Programs that only wait to be stopped.
    fn idle() -> Start {
        Rc::new(|_| Started::new(|| {}, std::future::pending()))
    }

    /// An Xcode project with one app in the session's folder.
    fn an_app(work: &std::path::Path) {
        std::fs::create_dir_all(work.join("Randos.xcodeproj")).unwrap();
        std::fs::write(work.join("Randos.xcodeproj/project.pbxproj"), "isa = PBXNativeTarget;\n name = Randos;\n productType = \"com.apple.product-type.application\";\n").unwrap();
    }

    fn app_action(action: Value) -> Value {
        json!({ "t": "simulatorApp", "sessionId": "kept", "action": action })
    }

    /// The area on a Mac with one iPhone, once it has looked for Xcode.
    async fn plugged(app: &Rc<App>) -> Simulator {
        let area = Simulator::new(&app.hub);
        area.plug("macos", "aarch64", mac(), idle(), (Rc::new(NoHost), Rc::new(NoHost)));
        area.phones().ios.check().await;
        area.phones().android.check();
        area
    }

    async fn say(area: &Simulator, page: &Rc<Page>, message: Value) -> Result<Option<ClientMessage>, String> {
        let message = parse_client_message(&message, "/home/ada").expect("a message of a page");
        area.handle(message, &Asker { page: page.clone(), from_device: false }).await
    }

    /// The next message of this type.
    async fn heard(screen: &mut Screen, kind: &str) -> Value {
        loop {
            let message = screen.next().await;
            if message["t"] == kind {
                return message;
            }
        }
    }

    fn start(session: &str) -> Value {
        json!({ "t": "simulator", "sessionId": session, "action": { "kind": "start", "udid": PRO } })
    }

    #[tokio::test]
    async fn a_page_lists_the_devices_and_starts_one_in_a_session_which_all_pages_are_told_of() {
        on_a_session(|app, _| async move {
            let area = plugged(&app).await;
            let (page, mut screen) = screen(&app).await;
            assert!(say(&area, &page, json!({ "t": "simulator", "sessionId": "kept", "action": { "kind": "devices" } })).await.unwrap().is_none());
            assert_eq!(heard(&mut screen, "simulatorDevices").await["devices"][0]["name"], "iPhone 18 Pro");
            say(&area, &page, start("kept")).await.unwrap();
            let starting = heard(&mut screen, "simulator").await;
            assert_eq!((&starting["sessionId"], &starting["simulator"]["phase"]), (&json!("kept"), &json!("starting")));
            let mut hello = app.hello_of_the_server();
            area.hello(&mut hello, &page);
            assert_eq!(hello.simulator_support.unwrap().as_str(), "ready");
            assert_eq!(hello.android_support.unwrap().as_str(), "noSdk");
            assert_eq!(hello.simulators.unwrap().get("kept").unwrap().udid, PRO);
        })
        .await;
    }

    #[tokio::test]
    async fn a_session_that_is_not_there_has_no_simulator_and_what_is_refused_is_told() {
        on_a_session(|app, _| async move {
            let area = plugged(&app).await;
            let (page, _screen) = screen(&app).await;
            say(&area, &page, start("nobody")).await.unwrap();
            assert!(!area.phones().ios.has("nobody"));
            let mut unknown = start("kept");
            unknown["action"]["udid"] = json!("BBBBBBBB-0000-0000-0000-000000000009");
            assert_eq!(say(&area, &page, unknown).await.unwrap_err(), (st().simulator.failed)("unknown device"));
            let setting = json!({ "t": "simulatorSettings", "sessionId": "kept", "action": { "kind": "appearance", "value": "dark" } });
            assert!(say(&area, &page, setting).await.unwrap_err().contains("no simulator is live"));
            // a touch lost while the simulator goes off is not worth telling
            let touch = json!({ "t": "simulatorInput", "sessionId": "kept", "input": { "kind": "text", "text": "a" } });
            assert!(say(&area, &page, touch).await.unwrap().is_none());
            // what is not its own goes on to who answers it
            assert!(say(&area, &page, json!({ "t": "getLogs" })).await.unwrap().is_some());
        })
        .await;
    }

    #[tokio::test]
    async fn an_emulator_asked_for_goes_to_the_android_side_which_says_what_this_computer_lacks() {
        on_a_session(|app, _| async move {
            let area = plugged(&app).await;
            let (page, _screen) = screen(&app).await;
            let mut emulator = start("kept");
            emulator["action"]["udid"] = json!("avd:Pixel");
            assert_eq!(say(&area, &page, emulator).await.unwrap_err(), (st().simulator.failed)("no emulator here: noSdk"));
        })
        .await;
    }

    #[tokio::test]
    async fn a_session_that_rests_or_is_forgotten_leaves_its_simulator() {
        on_a_session(|app, _| async move {
            let area = plugged(&app).await;
            let (page, mut screen) = screen(&app).await;
            let kept = app.sessions.manager.list().into_iter().find(|session| session.id == "kept").unwrap();
            for gone in [None, Some(SessionInfo { resting: Some(true), ..kept.clone() })] {
                say(&area, &page, start("kept")).await.unwrap();
                assert!(area.phones().ios.has("kept"));
                match &gone {
                    Some(session) => area.session_changed(session),
                    None => area.session_forgotten("kept"),
                }
                loop {
                    if heard(&mut screen, "simulator").await["simulator"].is_null() {
                        break;
                    }
                }
                assert!(!area.phones().ios.has("kept"));
            }
            // one that only changes keeps it
            say(&area, &page, start("kept")).await.unwrap();
            area.session_changed(&kept);
            tokio::task::yield_now().await;
            assert!(area.phones().ios.has("kept"));
            area.shutdown().await;
            assert!(!area.phones().ios.has("kept"));
        })
        .await;
    }
    #[tokio::test]
    async fn a_page_is_shown_the_apps_of_its_sessions_folder_and_told_why_a_launch_fails() {
        on_a_session(|app, work| async move {
            an_app(&work);
            let area = plugged(&app).await;
            let (page, mut screen) = screen(&app).await;
            assert!(say(&area, &page, app_action(json!({ "kind": "look" }))).await.unwrap().is_none());
            let told = heard(&mut screen, "simulatorApp").await;
            assert_eq!((&told["sessionId"], &told["app"]["apps"][0]["name"], &told["app"]["phase"]), (&json!("kept"), &json!("Randos"), &json!("idle")));
            // this Mac's one iPhone boots, and its picture never comes
            say(&area, &page, app_action(json!({ "kind": "launch" }))).await.unwrap();
            loop {
                let told = heard(&mut screen, "simulatorApp").await;
                if told["app"]["phase"] == "failed" {
                    assert_eq!(told["app"]["failure"], "device");
                    break;
                }
            }
            let mut hello = app.hello_of_the_server();
            area.hello(&mut hello, &page);
            assert_eq!(hello.simulator_apps.unwrap().get("kept").unwrap().chosen.as_deref(), Some(".:Randos"));
            assert_eq!(hello.ios_folders.unwrap(), [work.to_string_lossy()]);
        })
        .await;
    }

    /// the simulators run and are driven at this computer, with the builds of its apps and their paths
    #[tokio::test]
    async fn a_linked_computer_is_greeted_with_nothing_of_the_simulators() {
        on_a_session(|app, work| async move {
            an_app(&work);
            let area = plugged(&app).await;
            let (page, mut screen) = screen(&app).await;
            say(&area, &page, app_action(json!({ "kind": "look" }))).await.unwrap();
            heard(&mut screen, "simulatorApp").await;
            let (near, far) = tokio::io::duplex(1 << 16);
            let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
            let computer = app.hub.join(client, &Principal::Device { device_id: "laptop".to_owned() }, true, "127.0.0.1".to_owned());
            drop(far);
            let mut hello = app.hello_of_the_server();
            area.hello(&mut hello, &computer);
            assert!(
                hello.simulators.is_none() && hello.simulator_support.is_none() && hello.android_support.is_none() && hello.simulator_apps.is_none() && hello.ios_folders.is_none()
            );
            // this computer's own page gets them all
            area.hello(&mut hello, &page);
            assert!(
                hello.simulators.is_some() && hello.simulator_support.is_some() && hello.android_support.is_some() && hello.simulator_apps.is_some() && hello.ios_folders.is_some()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn a_folder_that_was_not_trusted_has_no_app_to_run() {
        on_a_session(|app, work| async move {
            an_app(&work);
            std::fs::create_dir(work.join(".claude")).unwrap();
            std::fs::write(work.join(".claude/settings.json"), r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}"#).unwrap();
            let area = plugged(&app).await;
            let (page, _screen) = screen(&app).await;
            say(&area, &page, app_action(json!({ "kind": "look" }))).await.unwrap();
            let refused = say(&area, &page, app_action(json!({ "kind": "launch" }))).await.unwrap_err();
            assert_eq!(refused, (st().simulator.failed)("this session may not run the code of its folder"));
            let mut hello = app.hello_of_the_server();
            area.hello(&mut hello, &page);
            assert!(hello.simulator_apps.unwrap().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn a_session_that_is_not_there_has_no_app_and_what_needs_a_device_is_told() {
        on_a_session(|app, _| async move {
            let area = plugged(&app).await;
            let (page, _screen) = screen(&app).await;
            say(&area, &page, json!({ "t": "simulatorApp", "sessionId": "nobody", "action": { "kind": "look" } })).await.unwrap();
            let why = say(&area, &page, app_action(json!({ "kind": "installed" }))).await.unwrap_err();
            assert_eq!(why, (st().simulator.failed)("no simulator is live in this session"));
            let dropped = app_action(json!({ "kind": "install", "upload": "11111111-2222-3333-4444-555555555555" }));
            assert_eq!(say(&area, &page, dropped).await.unwrap_err(), (st().simulator.failed)("this is no app for a phone"));
        })
        .await;
    }

    #[tokio::test]
    async fn the_apps_of_a_session_that_rests_or_is_forgotten_go_with_it() {
        on_a_session(|app, work| async move {
            an_app(&work);
            let area = plugged(&app).await;
            let (page, mut screen) = screen(&app).await;
            let kept = app.sessions.manager.list().into_iter().find(|session| session.id == "kept").unwrap();
            for gone in [None, Some(SessionInfo { resting: Some(true), ..kept.clone() })] {
                say(&area, &page, app_action(json!({ "kind": "look" }))).await.unwrap();
                assert!(area.apps().state("kept").is_some());
                match &gone {
                    Some(session) => area.session_changed(session),
                    None => area.session_forgotten("kept"),
                }
                assert!(area.apps().state("kept").is_none());
                while !heard(&mut screen, "simulatorApp").await["app"].is_null() {}
            }
        })
        .await;
    }
}
