//! The iOS simulators (crate::simulators), as the app gives them to the pages and the sessions.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::join_all;
use shared::types::{ClientMessage, Hello, OwnMessage, SessionInfo, SessionState, SimulatorAction, SimulatorOrientation, SimulatorPhase, SimulatorSettingsAction};
use tokio::task::spawn_local;

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::files::guard::uploads::{upload_path, uploads_folder};
use crate::i18n::st;
use crate::simulators::devices::session_of_simulator;
use crate::simulators::film::film_screen;
use crate::simulators::host::{AppHost, Host, NodeHost};
use crate::simulators::settings::{SettingsControl, SettingsDeps};
use crate::simulators::{Deps, Run, Simulators, run, run_detached};

/// The process of the simulators, as it lies beside the program; in the repository, where its sources are.
const HOST_SCRIPT: &str = "simulator-host.mjs";

pub struct Simulator {
    hub: Rc<Hub>,
    /// made at the start, on the server's LocalSet: it starts tasks of its own
    plugged: OnceCell<Plugged>,
}

struct Plugged {
    devices: Rc<Simulators>,
    settings: Rc<SettingsControl>,
}

/// The process of the sharp picture and that of the light one: the app's when it runs the server, else this computer's
/// Node.
fn hosts(hub: &Hub) -> (Rc<dyn Host>, Rc<dyn Host>) {
    let beside = std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join(HOST_SCRIPT))).filter(|script| script.is_file());
    let script = beside.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop").join(HOST_SCRIPT));
    let host = |light| -> Rc<dyn Host> {
        match &hub.app_port {
            Some(port) => Rc::new(AppHost::new(port.clone(), light)),
            None => {
                let system = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from).to_vec();
                let needs_node = || st().simulator.needs_node.to_owned();
                Rc::new(NodeHost::new(script.clone(), hub.env.clone(), PathBuf::from(&hub.home), system, light, needs_node))
            }
        }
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

impl Plugged {
    fn new(hub: &Rc<Hub>, os: &'static str, arch: &'static str, run: Run, (host, light_host): (Rc<dyn Host>, Rc<dyn Host>)) -> Self {
        let data_dir = hub.config().data_dir.clone();
        let (told, supported, log, detached) = (hub.clone(), hub.clone(), hub.clone(), run_detached);
        let devices = Simulators::new(Deps {
            os,
            arch,
            file: data_dir.join("simulators.json"),
            host,
            light_host,
            run: run.clone(),
            run_detached: Box::new(detached),
            film: Box::new(film_screen),
            on_state: Box::new(move |id, simulator| told.broadcast(OwnMessage::Simulator { session_id: id.to_owned(), simulator })),
            on_support: Box::new(move |support| supported.broadcast(OwnMessage::SimulatorSupport { support: support.clone() })),
            log: Box::new(move |what, why| log.log(what, why)),
            now: Box::new(crate::base::now_ms),
        });
        let (live, erased, shown) = (devices.clone(), devices.clone(), hub.clone());
        let uploads = uploads_folder(&data_dir);
        let settings = SettingsControl::new(SettingsDeps {
            run,
            devices: PathBuf::from(&hub.home).join("Library/Developer/CoreSimulator/Devices"),
            live_device: Box::new(move |id| live.state(id).filter(|state| state.phase == SimulatorPhase::Live).map(|state| state.udid)),
            // the part that launches apps names the one of a session
            app_of: Box::new(|_| None),
            media: Box::new(move |upload| upload_path(&uploads, upload).filter(|file| is_media(file))),
            erase: Box::new(move |id| {
                let devices = erased.clone();
                async move { devices.erase(&id).await.map_err(|error| error.to_string()) }.boxed_local()
            }),
            on_state: Box::new(move |id, settings| shown.broadcast(OwnMessage::SimulatorSettings { session_id: id.to_owned(), settings })),
        });
        Self { devices, settings: Rc::new(settings) }
    }
}

impl Simulator {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), plugged: OnceCell::new() }
    }

    fn plugged(&self) -> &Plugged {
        self.plugged.get_or_init(|| Plugged::new(&self.hub, std::env::consts::OS, std::env::consts::ARCH, run(), hosts(&self.hub)))
    }

    /// Makes the simulators, once, on a computer of this kind.
    pub fn plug(&self, os: &'static str, arch: &'static str, run: Run, hosts: (Rc<dyn Host>, Rc<dyn Host>)) {
        self.plugged.get_or_init(|| Plugged::new(&self.hub, os, arch, run, hosts));
    }

    pub fn devices(&self) -> &Rc<Simulators> {
        &self.plugged().devices
    }

    /// Whether the session of a device is there and at work.
    fn awake(&self, id: &str) -> bool {
        let session = session_of_simulator(id);
        self.hub.app().is_some_and(|app| app.sessions.manager.list().iter().any(|each| each.id == session && !is_over(each)))
    }

    /// Every device of the session leaves it, without making anyone wait.
    fn leave(&self, session_id: &str) {
        // not made: nothing was ever started
        let Some(plugged) = self.plugged.get() else { return };
        let (devices, session_id) = (plugged.devices.clone(), session_id.to_owned());
        spawn_local(async move { devices.stop_all(&session_id).await });
    }

    /// A session changed: one at rest or ended has no simulator.
    pub fn session_changed(&self, session: &SessionInfo) {
        if is_over(session) {
            self.leave(&session.id);
        }
    }

    pub fn session_forgotten(&self, session_id: &str) {
        self.leave(session_id);
    }

    /// The buttons of the page over the device.
    async fn act(&self, page: &Page, id: &str, mut action: SimulatorAction, all: bool) -> Result<(), crate::simulators::Error> {
        let devices = self.devices();
        // all to the same side, wherever each one was
        if all
            && matches!(action, SimulatorAction::Rotate { .. })
            && let Some(state) = devices.state(id)
        {
            let to = if state.orientation == SimulatorOrientation::Portrait { SimulatorOrientation::LandscapeLeft } else { SimulatorOrientation::Portrait };
            action = SimulatorAction::Rotate { to: Some(to) };
        }
        let ids = if all && shared_button(&action) { devices.live_of(session_of_simulator(id)) } else { vec![id.to_owned()] };
        join_all(ids.iter().map(|id| devices.act(id, action.clone()))).await.into_iter().collect::<Result<(), _>>()?;
        if action == SimulatorAction::Elements {
            let (udid, elements) = devices.elements(id).await.unwrap_or_default();
            self.hub.send(page, OwnMessage::SimulatorElements { session_id: id.to_owned(), udid, elements });
        }
        if action == SimulatorAction::Devices {
            self.hub.send(page, OwnMessage::SimulatorDevices { devices: devices.devices().await? });
        }
        Ok(())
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
    /// Looks for Xcode, and shuts down what a crash left on, without holding the start back.
    async fn start(&self) -> std::io::Result<()> {
        let devices = self.devices().clone();
        spawn_local(async move { devices.init().await });
        Ok(())
    }

    /// Kept to this computer's browsers, and to phones with full access, by the devices' scopes before it gets here.
    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        match message {
            ClientMessage::Simulator { session_id, action, all } => {
                if self.awake(&session_id) {
                    self.act(&from.page, &session_id, action, all).await.map_err(|error| {
                        self.hub.log("simulator", Some(&error.to_string()));
                        (st().simulator.failed)(&error.to_string())
                    })?;
                }
            }
            // a touch lost while the simulator goes off is not worth telling
            ClientMessage::SimulatorInput { session_id, input, all } => {
                let devices = self.devices();
                let ids = if all { devices.live_of(session_of_simulator(&session_id)) } else { vec![session_id] };
                join_all(ids.iter().map(|id| devices.input(id, input.clone()))).await;
            }
            ClientMessage::SimulatorSettings { session_id, action } => {
                if self.awake(&session_id) {
                    self.set(&session_id, action).await?;
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, _page: &Page) -> Vec<OwnMessage> {
        let devices = self.devices();
        hello.simulators = Some(devices.states().into_iter().collect());
        hello.simulator_support = Some(devices.support());
        Vec::new()
    }

    async fn shutdown(&self) {
        if let Some(plugged) = self.plugged.get() {
            plugged.devices.shutdown();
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

    use super::Simulator;
    use crate::app::App;
    use crate::app::areas::terminal::tests::{Screen, on_a_session, screen};
    use crate::app::areas::{Area, Asker};
    use crate::app::hub::Page;
    use crate::i18n::st;
    use crate::simulators::host::{Gone, Host};
    use crate::simulators::{Ran, Run};
    use crate::web::messages::parse_client_message;

    const PRO: &str = "AAAAAAAA-0000-0000-0000-000000000001";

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

    /// The area on a Mac with one iPhone, once it has looked for Xcode.
    async fn plugged(app: &Rc<App>) -> Simulator {
        let area = Simulator::new(&app.hub);
        area.plug("macos", "aarch64", mac(), (Rc::new(NoHost), Rc::new(NoHost)));
        area.devices().check().await;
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
            assert!(!area.devices().has("nobody"));
            let mut unknown = start("kept");
            unknown["action"]["udid"] = json!("BBBBBBBB-0000-0000-0000-000000000009");
            assert_eq!(say(&area, &page, unknown).await.unwrap_err(), (st().simulator.failed)("unknown device"));
            let setting = json!({ "t": "simulatorSettings", "sessionId": "kept", "action": { "kind": "appearance", "value": "dark" } });
            assert!(say(&area, &page, setting).await.unwrap_err().contains("no simulator is live"));
            // a touch lost while the simulator goes off is not worth telling
            let touch = json!({ "t": "simulatorInput", "sessionId": "kept", "input": { "kind": "text", "text": "a" } });
            assert!(say(&area, &page, touch).await.unwrap().is_none());
            // what is not its own goes on to who answers it
            let app_action = json!({ "t": "simulatorApp", "sessionId": "kept", "action": { "kind": "launch" } });
            assert!(say(&area, &page, app_action).await.unwrap().is_some());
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
                assert!(area.devices().has("kept"));
                match &gone {
                    Some(session) => area.session_changed(session),
                    None => area.session_forgotten("kept"),
                }
                loop {
                    if heard(&mut screen, "simulator").await["simulator"].is_null() {
                        break;
                    }
                }
                assert!(!area.devices().has("kept"));
            }
            // one that only changes keeps it
            say(&area, &page, start("kept")).await.unwrap();
            area.session_changed(&kept);
            tokio::task::yield_now().await;
            assert!(area.devices().has("kept"));
            area.shutdown().await;
            assert!(!area.devices().has("kept"));
        })
        .await;
    }
}
