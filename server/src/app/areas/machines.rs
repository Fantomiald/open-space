//! Remote machines: the machines this computer drives, as the app gives them to the pages, the phones and the
//! server's addresses (machines/relays.rs).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use crate::devices::rules::device_name;
use shared::lists::redact::mask_known;
use shared::types::{ClientMessage, Hello, MachineState, OwnMessage, ServerMessage, SessionInfo, ToastKind};

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::base::server_log::{Level, Source};
use crate::devices::linked::computer_scope::shown_to;
use crate::i18n::st;
use crate::machines::link::{Dial, Machine, Machines as Store, Timing, Tls};
use crate::machines::relays::START;
use crate::machines::relays::{Linked, MachineFilesOptions, MachineRelays, POLL, PageRelay, RelayOptions, machine_files};
use crate::web::http::sides::MachineFiles;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::types::{MachineKnown, SessionOptions};

pub struct Machines {
    hub: Rc<Hub>,
    /// the machines this computer drives, in OFFICE_DIR/machines.json
    store: Rc<Store>,
    /// how a machine is reached
    dial: RefCell<Rc<dyn Dial>>,
    /// made when the server starts: their links are tasks
    relays: Rc<OnceCell<MachineRelays>>,
    /// each page's own links, by the page's number
    pages: RefCell<HashMap<u64, PageRelay>>,
}

impl Machines {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let store = Rc::new(Store::new(hub.config().data_dir.join("machines.json")));
        let dial: Rc<dyn Dial> = Rc::new(Tls::new(&hub.env));
        Self { hub: hub.clone(), store, dial: RefCell::new(dial), relays: Rc::default(), pages: RefCell::default() }
    }

    /// A message about a machine or a session of one is passed on to it: true, and it is not handled here.
    pub fn route(&self, message: &ClientMessage, from: &Asker) -> bool {
        self.pages.borrow().get(&from.page.id).is_some_and(|relay| relay.route(message, from.from_phone()))
    }

    /// The machines this computer drives, with the sessions known of each, for the sessions' tools.
    pub fn list(&self) -> Vec<MachineKnown> {
        self.relays.get().map(MachineRelays::list).unwrap_or_default()
    }

    /// Starts a session on a machine for an agent of this computer.
    pub fn start_on(&self, id: &str, options: SessionOptions) -> LocalBoxFuture<'static, Result<SessionInfo, String>> {
        match self.relays.get() {
            Some(relays) => relays.start(id, options, START).boxed_local(),
            None => ready(Err((st().machines.offline)(""))).boxed_local(),
        }
    }

    /// A session of a machine as its notifications name it; None when no machine has it.
    pub fn session(&self, id: &str) -> Option<SessionInfo> {
        self.relays.get()?.session(id)
    }

    /// The files of a linked machine.
    pub fn web(&self) -> Option<Rc<dyn MachineFiles>> {
        let (store, relays) = (self.store.clone(), self.relays.clone());
        let find = move |id: &str| {
            let Machine { name, address, cookie, .. } = store.get(id)?;
            let online = relays.get().is_some_and(|relays| relays.list().iter().any(|each| each.info.id == id && each.info.state == MachineState::Online));
            Some(Linked { name, address, cookie, online })
        };
        Some(machine_files(MachineFilesOptions { find: Box::new(find), dial: self.dial.borrow().clone(), answer: Duration::from_secs(20) }))
    }
}

/// What a machine says, or what a page is told of one: what the page may see of it, a toast masked and kept for
/// Settings > Logs as the server's own are.
fn tell(hub: &Hub, page: &Page, mut message: ServerMessage) {
    if let OwnMessage::Toast { kind, text, .. } = &mut message.message {
        let known = hub.app().map(|app| app.known_secrets()).unwrap_or_default();
        let level = if matches!(kind, ToastKind::Error) { Level::Error } else { Level::Info };
        hub.server_log.add_with(level, Source::Toast, text, true, Some(&known));
        *text = mask_known(text, &known, false);
    }
    let permissions = hub.settings.borrow().preferences.device_permissions.clone();
    if let Some(shown) = shown_to(&page.caller, &message, &permissions) {
        page.client.send(crate::base::json::stringify(shown.as_ref()));
    }
}

impl Area for Machines {
    async fn start(&self) -> io::Result<()> {
        let (hub, told) = (self.hub.clone(), self.hub.clone());
        let made = Rc::downgrade(&self.relays);
        let relays = MachineRelays::new(RelayOptions {
            machines: self.store.clone(),
            version: hub.version.clone(),
            home: hub.home.clone(),
            name: this_computer(),
            on_change: Box::new(move || {
                if let Some(made) = made.upgrade()
                    && let Some(relays) = made.get()
                {
                    hub.broadcast(relays.message().message);
                }
            }),
            on_attention: Box::new(move |kind, session| told.tell_attention(kind, &session)),
            dial: self.dial.borrow().clone(),
            timing: Timing::default(),
            poll: POLL,
        });
        // started once
        let _ = self.relays.set(relays);
        Ok(())
    }

    async fn handle(&self, message: ClientMessage, _from: &Asker) -> Result<Option<ClientMessage>, String> {
        let Some(relays) = self.relays.get() else { return Ok(Some(message)) };
        let unsaved = |error: io::Error| error.to_string();
        match message {
            // not waited for: the machine's user takes their time, and the page follows with `machines`
            ClientMessage::MachineLink { address } => drop(relays.link(address.expose())),
            ClientMessage::MachineLinkCancel => relays.cancel(),
            ClientMessage::MachineRename { id, name } => relays.rename(&id, &name).map_err(unsaved)?,
            ClientMessage::MachineRemove { id } => relays.remove(&id).map_err(unsaved)?,
            ClientMessage::MachineRetry { id } => relays.retry(&id),
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        let Some(relays) = self.relays.get() else { return Vec::new() };
        // a linked computer reaches none: no machine behind a machine
        let kept = self.hub.pages().into_iter().find(|each| each.id == page.id && !each.computer());
        let Some(kept) = kept else { return Vec::new() };
        let hub = self.hub.clone();
        let relay = relays.page(move |message| tell(&hub, &kept, message));
        self.pages.borrow_mut().insert(page.id, relay);
        hello.machines = Some(relays.list());
        // a link being made, or why the last one was not
        if page.is_master() { vec![relays.message().message] } else { Vec::new() }
    }

    fn closed(&self, page: &Page) {
        let gone = self.pages.borrow_mut().remove(&page.id);
        drop(gone);
    }

    async fn shutdown(&self) {
        drop(self.pages.take());
        if let Some(relays) = self.relays.get() {
            relays.close();
        }
    }
}

/// The name this computer gives itself to a machine it links.
fn this_computer() -> String {
    let name = host_name();
    let end = name.len().checked_sub(".local".len()).filter(|&at| name.get(at..).is_some_and(|end| end.eq_ignore_ascii_case(".local")));
    device_name(&name[..end.unwrap_or(name.len())].into()).unwrap_or_else(|| "Snowkite".to_owned())
}

#[cfg(unix)]
fn host_name() -> String {
    let mut name = [0u8; 256];
    // SAFETY: the buffer is ours, and one byte of it is left out of the length given, so a NUL ends it
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) } != 0 {
        return String::new();
    }
    String::from_utf8_lossy(name.split(|&byte| byte == 0).next().unwrap_or_default()).into_owned()
}

#[cfg(windows)]
fn host_name() -> String {
    use windows_sys::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
    let mut name = [0u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: the buffer is ours and `length` says its size; it then holds the length written
    if unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, name.as_mut_ptr(), &mut length) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&name[..length as usize])
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::future::Future;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::spawn_local;

    use super::this_computer;
    use crate::app::App;
    use crate::app::areas::Area;
    use crate::app::hub::Page;
    use crate::app::tests::{Screen, app, app_from, page};
    use crate::base::environment::Environment;
    use crate::keys::app_port::AppPort;
    use crate::machines::link::PairOptions;
    use crate::machines::link::tests::{StandIn, local, session, until};
    use crate::web::http::{Door, Options, Server};
    use crate::web::security::{Principal, loopback_policy, session_cookie};

    /// A machine with one session, and an app that reaches it in place of TLS, not linked yet.
    pub(crate) struct World {
        pub(crate) app: Rc<App>,
        machine: StandIn,
        _folder: tempfile::TempDir,
    }

    impl World {
        pub(crate) async fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let app = app(folder.path());
            Self::with(app, folder).await
        }

        async fn with(app: Rc<App>, folder: tempfile::TempDir) -> Self {
            let machine = StandIn::new().await;
            machine.add(session("s1", json!({})));
            *app.machines.dial.borrow_mut() = Rc::new(machine.dial());
            Self { app, machine, _folder: folder }
        }

        /// Linked before the server starts, as a saved file has it; its id.
        pub(crate) async fn linked(&self) -> String {
            let (offer, dial) = (self.machine.offer(), self.machine.dial());
            let on_code = |_: &str| drop(self.machine.approve(true));
            let options = PairOptions { link: &offer, name: "laptop", on_code: &on_code, dial: &dial, poll: Duration::from_millis(5) };
            self.app.machines.store.pair(options).await.unwrap().id
        }

        async fn open(&self, caller: Principal, computer: bool) -> (Rc<Page>, Screen) {
            let (page, screen) = page(&self.app, caller, computer).await;
            self.app.greet(&page);
            (page, screen)
        }

        fn say(&self, page: &Rc<Page>, message: Value) {
            self.app.hear(page, message.to_string());
        }
    }

    fn phone() -> Principal {
        Principal::Device { device_id: "phone".to_owned() }
    }

    /// The next message of that kind that `wanted` says yes to, what came before left aside.
    async fn told(screen: &mut Screen, kind: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let message = screen.next().await;
            if message["t"] == kind && wanted(&message) {
                return message;
            }
        }
        panic!("never told: {kind}");
    }

    async fn in_state(screen: &mut Screen, state: &str) -> Value {
        told(screen, "machines", |message| message["machines"][0]["state"] == state).await
    }

    /// The machine told online and its sessions told: the server sends the two in either order.
    async fn online_with_sessions(screen: &mut Screen) -> Value {
        let (mut online, mut sessions) = (None, false);
        for _ in 0..200 {
            let message = screen.next().await;
            sessions |= message["t"] == "machine";
            if message["t"] == "machines" && message["machines"][0]["state"] == "online" {
                online = Some(message);
            }
            if let (Some(online), true) = (&online, sessions) {
                return online.clone();
            }
        }
        panic!("never told: the machine online and its sessions");
    }

    fn on_a_world<F: Future<Output = ()>>(test: impl FnOnce(World) -> F) -> impl Future<Output = ()> {
        local(async move { test(World::new().await).await })
    }

    #[tokio::test]
    async fn a_page_is_told_the_machines_and_their_sessions_and_a_linked_computer_is_not() {
        on_a_world(|world| async move {
            let id = world.linked().await;
            world.app.machines.start().await.unwrap();
            let (_, mut before) = world.open(Principal::Master, false).await;
            assert_eq!(before.next().await["machines"][0]["id"], id.as_str());
            assert_eq!(told(&mut before, "machines", |_| true).await["linking"], Value::Null);
            let snapshot = told(&mut before, "machine", |_| true).await;
            assert_eq!(snapshot["sessions"][0]["id"], format!("{id}_s1"));

            // what the standing link knows is in the hello of the next page
            until("known", || world.app.machines.session(&format!("{id}_s1")).is_some()).await;
            let (_, mut phone) = world.open(phone(), false).await;
            assert_eq!(phone.next().await["machines"][0]["sessions"][0]["id"], format!("{id}_s1"));

            let (computer, mut laptop) = world.open(Principal::Device { device_id: "laptop".to_owned() }, true).await;
            assert_eq!(laptop.next().await["machines"], Value::Null);
            assert!(!world.app.machines.pages.borrow().contains_key(&computer.id));
        })
        .await;
    }

    #[tokio::test]
    async fn a_machine_linked_from_a_page_is_followed_and_what_names_it_goes_to_it() {
        on_a_world(|world| async move {
            world.app.machines.start().await.unwrap();
            let (master, mut screen) = world.open(Principal::Master, false).await;
            world.say(&master, json!({ "t": "machineLink", "address": world.machine.offer() }));
            let asked = told(&mut screen, "machines", |message| message["linking"]["code"].is_string()).await;
            assert_eq!(world.machine.approve(true).as_deref(), asked["linking"]["code"].as_str());
            let online = online_with_sessions(&mut screen).await;
            let id = online["machines"][0]["id"].as_str().unwrap().to_owned();

            world.say(&master, json!({ "t": "send", "sessionId": format!("{id}_s1"), "text": "go on" }));
            until("applied there", || *world.machine.held.applied.borrow() == ["go on"]).await;

            world.machine.cut();
            in_state(&mut screen, "offline").await;
            world.say(&master, json!({ "t": "machineRetry", "id": id }));
            online_with_sessions(&mut screen).await;

            world.say(&master, json!({ "t": "machineRename", "id": id, "name": "Workshop" }));
            told(&mut screen, "machines", |message| message["machines"][0]["name"] == "Workshop").await;
            world.say(&master, json!({ "t": "machineRemove", "id": id }));
            told(&mut screen, "machines", |message| message["machines"] == json!([])).await;
        })
        .await;
    }

    #[tokio::test]
    async fn a_pairing_given_up_says_nothing_more() {
        on_a_world(|world| async move {
            world.app.machines.start().await.unwrap();
            let (master, mut screen) = world.open(Principal::Master, false).await;
            world.say(&master, json!({ "t": "machineLink", "address": world.machine.offer() }));
            told(&mut screen, "machines", |message| message["linking"]["code"].is_string()).await;
            world.say(&master, json!({ "t": "machineLinkCancel" }));
            told(&mut screen, "machines", |message| message["linking"] == Value::Null).await;
            world.machine.approve(true);
            tokio::time::sleep(Duration::from_millis(1700)).await;
            assert!(world.app.machines.store.list().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn a_phone_without_full_access_starts_only_what_it_may_on_a_machine() {
        on_a_world(|world| async move {
            let id = world.linked().await;
            world.app.hub.settings.borrow_mut().preferences.device_permissions.full = false;
            world.app.machines.start().await.unwrap();
            let (page, mut screen) = world.open(phone(), false).await;
            told(&mut screen, "machine", |_| true).await;
            // no account of the machine: the phone does not know which one is paid per use
            world.say(&page, json!({ "t": "create", "machine": id, "options": { "cwd": "/home/lina/work", "account": "work" } }));
            let refused = told(&mut screen, "toast", |_| true).await;
            assert_eq!(refused["text"], crate::i18n::st().devices.forbidden);
            world.say(&page, json!({ "t": "create", "machine": id, "options": { "cwd": "/home/lina/work" } }));
            until("asked there", || world.machine.held.arrived.borrow().iter().any(|message| message["t"] == "create")).await;
            let arrived = world.machine.held.arrived.borrow().iter().find(|message| message["t"] == "create").cloned().unwrap();
            assert_eq!((&arrived["options"]["provider"], &arrived["options"]["account"]), (&json!("claude"), &Value::Null));
        })
        .await;
    }

    #[tokio::test]
    async fn a_page_gone_and_the_stop_close_their_links() {
        on_a_world(|world| async move {
            world.linked().await;
            world.app.machines.start().await.unwrap();
            let (master, mut screen) = world.open(Principal::Master, false).await;
            told(&mut screen, "machine", |_| true).await;
            world.app.hub.leave(&master);
            world.app.machines.closed(&master);
            assert!(world.app.machines.pages.borrow().is_empty());
            world.app.machines.shutdown().await;
            let open = world.machine.held.connections.get();
            world.machine.cut();
            tokio::time::sleep(Duration::from_millis(1200)).await;
            assert_eq!(world.machine.held.connections.get(), open, "nothing connects again");
        })
        .await;
    }

    #[tokio::test]
    async fn the_files_of_a_session_of_a_machine_are_served() {
        on_a_world(|world| async move {
            let id = world.linked().await;
            world.app.machines.start().await.unwrap();
            let (_, mut screen) = world.open(Principal::Master, false).await;
            in_state(&mut screen, "online").await;
            std::fs::write(world.machine.folder().join("shot.png"), "from the machine").unwrap();

            let front = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = front.local_addr().unwrap().port();
            let secret = shared::types::Secret::from("front-secret".to_owned());
            let folder = world.machine.folder().to_owned();
            let policy = Rc::new(std::cell::RefCell::new(loopback_policy(&[port], secret.clone())));
            let mut options = Options::new(policy, folder.clone(), folder.clone(), folder.clone(), folder.clone(), folder);
            options.machine_files = world.app.machines.web();
            spawn_local(Server::new(options).serve(front, Door::Main));

            let cookie = session_cookie(&secret).expose().split(';').next().unwrap().to_owned();
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let request = format!("GET /machines/{id}/files/{id}_s1/shot.png HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n");
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).await.unwrap();
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
            assert!(answer.contains("from the machine"), "{answer}");
        })
        .await;
    }

    /// What the server writes to the desktop app.
    struct Writes(Sender<String>);

    impl Write for Writes {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.0.send(String::from_utf8_lossy(bytes).into_owned());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn notified(written: &Receiver<String>) -> Option<String> {
        written.try_iter().find(|line| line.contains("\"notify\""))
    }

    #[tokio::test]
    async fn a_session_of_a_machine_that_starts_to_wait_is_told_on_the_desktop() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let env = Environment::from([("OFFICE_DIR".to_owned(), folder.path().to_string_lossy().into_owned())]);
            let (sender, written) = channel();
            let (port, _events) = AppPort::new(io::empty(), Writes(sender));
            let app = app_from(folder.path(), env, Some(port), Vec::new());
            app.hub.settings.borrow_mut().preferences.notifications = true;
            let world = World::with(app, folder).await;
            let id = world.linked().await;
            world.app.machines.start().await.unwrap();
            until("known", || world.app.machines.session(&format!("{id}_s1")).is_some()).await;

            let asking = session("s1", json!({ "state": "perm", "permissions": [{ "requestId": "r1", "who": "chef", "tool": "Bash", "detail": "ls", "canAlways": false }] }));
            world.machine.raw(&json!({ "t": "session", "session": asking }).to_string());
            let said = RefCell::new(None);
            until("notified", || {
                if let Some(line) = notified(&written) {
                    *said.borrow_mut() = Some(line);
                }
                said.borrow().is_some()
            })
            .await;
            assert!(said.borrow().as_deref().unwrap().contains(&format!("{id}_s1")), "a click opens it");
        })
        .await;
    }

    #[test]
    fn this_computer_names_itself_as_a_machine_is_shown_it() {
        let name = this_computer();
        assert!(!name.is_empty() && !name.to_lowercase().ends_with(".local"), "{name}");
    }
}
