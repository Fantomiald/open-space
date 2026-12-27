//! The Mac apps: Computers, as the app gives it to the sessions, the pages and the server's addresses.

use std::cell::{OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use bytes::Bytes;
use futures_util::future::{LocalBoxFuture, ready};
use futures_util::{FutureExt, StreamExt};
use shared::types::{ClientMessage, ComputerApp, ComputerState, ComputerSupport, Hello, OwnMessage, PermissionMode, Secret, SessionInfo, SessionState};
use tokio::task::spawn_local;

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::computer::rules::watch::{ComputerWatch, app_icon, app_names};
use crate::computer::sessions::{AgreedApps, ComputerOutcome, ComputerRequest, ComputerServer, Computers, ComputersDeps, Limits, MacDriver};
use crate::computer::tools::may_use_computer;
use crate::computer::tools::{ComputerCaller, Switch, computer_host, computer_mcp_config, computer_support, handle_computer, translated_driver};
use crate::devices::linked::computer_scope::To;
use crate::i18n::st;
use crate::web::http::sides::{self, McpReply};
use crate::web::security::computer_key;
use shared::types::ComputerCommand;

pub struct Computer {
    hub: Rc<Hub>,
    /// made at the start, on the server's LocalSet: it starts tasks of its own
    plugged: OnceCell<Rc<Plugged>>,
    /// the sessions whose use_mac_apps question was just answered yes at this computer
    agreed: RefCell<HashSet<String>>,
}

struct Plugged {
    computers: Rc<Computers>,
    switch: Switch,
    support: ComputerSupport,
}

/// The key to a session's address.
fn key(hub: &Hub, session_id: &str) -> Secret {
    computer_key(&hub.policy.borrow().secret, session_id)
}

fn session(hub: &Hub, session_id: &str) -> Option<SessionInfo> {
    hub.app()?.sessions.manager.list().into_iter().find(|session| session.id == session_id)
}

/// The session's mode, asked at each call.
fn plan_mode(hub: &Hub, session_id: &str) -> bool {
    session(hub, session_id).is_some_and(|session| session.permission_mode == PermissionMode::Plan)
}

/// The kernel's release, as `os.release()` gives it; "" off a Mac, where it says nothing of the apps.
#[cfg(target_os = "macos")]
fn release() -> String {
    let mut name = std::mem::MaybeUninit::<libc::utsname>::zeroed();
    // SAFETY: uname writes into the struct it is given, whose strings end with a NUL (all zeroes when it failed)
    let name = unsafe {
        libc::uname(name.as_mut_ptr());
        name.assume_init()
    };
    // SAFETY: a NUL ends it, within its array
    unsafe { std::ffi::CStr::from_ptr(name.release.as_ptr()) }.to_string_lossy().into_owned()
}

#[cfg(not(target_os = "macos"))]
fn release() -> String {
    String::new()
}

impl Computer {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), plugged: OnceCell::new(), agreed: RefCell::default() }
    }

    fn plugged(&self) -> &Rc<Plugged> {
        self.plug(computer_support(std::env::consts::OS, &release()))
    }

    /// Makes Computers, once, on a computer that does or does not have the apps.
    fn plug(&self, support: ComputerSupport) -> &Rc<Plugged> {
        self.plugged.get_or_init(|| {
            let hub = &self.hub;
            let folder = hub.config().data_dir.join("computer");
            // what the driver of before may have left of the screen
            for left in ["pictures", "home"] {
                let _ = std::fs::remove_dir_all(folder.join(left));
            }
            let log = hub.clone();
            let driver = translated_driver(Rc::new(MacDriver::new(&folder, hub.env.clone())), move |what, why| log.log(what, Some(&why.message)));
            let env = hub.env.clone();
            let unreadable = hub.clone();
            let always = AgreedApps::new(hub.config().data_dir.join("computer-apps.json"), move |message| unreadable.log(message, None));
            let computers = Computers::new(ComputersDeps {
                always,
                driver,
                watch: Box::new(move |on_reading| Box::new(ComputerWatch::new(on_reading, env))),
                support: support.clone(),
                server: Rc::new(Server { hub: hub.clone(), on: RefCell::default(), cards: RefCell::default() }),
                limits: Limits::default(),
            });
            Rc::new(Plugged { switch: Switch::new(computers.clone()), computers, support })
        })
    }

    /// Whether a session may be given the Mac's apps: use_mac_apps is offered to it.
    pub fn offered_to(&self, session_id: &str) -> bool {
        self.plugged().support == ComputerSupport::Yes && session(&self.hub, session_id).is_some_and(|session| may_use_computer(&session))
    }

    /// The user's yes to use_mac_apps, clicked on this computer's own page: a phone's or a chat's turns nothing on.
    pub fn agreed_here(&self, session_id: &str) {
        self.agreed.borrow_mut().insert(session_id.to_owned());
    }

    /// Turns the apps on for a session whose yes was given here, once for that yes. Ok(None): it was not.
    pub async fn turn_on_agreed(&self, session_id: &str) -> Result<Option<Vec<String>>, String> {
        let agreed = self.agreed.borrow_mut().remove(session_id);
        let Some(session) = session(&self.hub, session_id).filter(|_| agreed) else { return Ok(None) };
        let plugged = self.plugged();
        plugged.switch.command(plugged.support.clone(), &session, ComputerCommand::On)?.await;
        let missing = plugged.computers.state(session_id).map(|state| state.missing).unwrap_or_default();
        Ok(Some(missing.iter().map(|permission| permission.as_str().to_owned()).collect()))
    }

    /// A session changed: whether it may still use the Mac's apps.
    pub fn session_changed(&self, session: &SessionInfo) {
        // not made: none has them on
        if let Some(plugged) = self.plugged.get() {
            plugged.switch.follow(session);
        }
    }

    pub fn session_forgotten(&self, session_id: &str) {
        self.agreed.borrow_mut().remove(session_id);
        if let Some(plugged) = self.plugged.get() {
            plugged.computers.forget(session_id);
        }
    }

    pub fn turn_ended(&self, session_id: &str) {
        self.agreed.borrow_mut().remove(session_id);
        if let Some(plugged) = self.plugged.get() {
            plugged.computers.turn_ended(session_id);
        }
    }

    /// The session rests.
    pub fn rested(&self, session_id: &str) {
        if let Some(plugged) = self.plugged.get() {
            plugged.computers.rest(session_id);
        }
    }

    /// Devices just unlinked: their picture streams are cut.
    pub fn cut_off(&self, device_ids: &[String]) {
        if let Some(plugged) = self.plugged.get() {
            plugged.computers.cut_off(device_ids);
        }
    }

    /// The --mcp-config of the computer server while the session has the Mac apps on.
    pub fn mcp_config(&self, session_id: &str) -> Option<String> {
        self.plugged.get()?.computers.state(session_id).filter(|state| state.on)?;
        let url = format!("http://127.0.0.1:{}/computer/{session_id}/{}", self.hub.config().port, key(&self.hub, session_id).expose());
        Some(computer_mcp_config(&url))
    }

    /// What answers behind the computer's addresses.
    pub fn web(&self) -> Option<Rc<dyn sides::Computer>> {
        Some(Rc::new(Web { hub: self.hub.clone(), computers: self.plugged().computers.clone() }))
    }
}

impl Area for Computer {
    /// Before the sessions: what they follow is there.
    async fn start(&self) -> std::io::Result<()> {
        self.plugged();
        Ok(())
    }

    /// Kept to the computer's own browsers by the devices' scopes, before it gets here.
    async fn handle(&self, message: ClientMessage, _from: &Asker) -> Result<Option<ClientMessage>, String> {
        match message {
            ClientMessage::Computer { session_id, action } => {
                if let Some(session) = session(&self.hub, &session_id) {
                    let plugged = self.plugged();
                    plugged.switch.command(plugged.support.clone(), &session, action)?.await;
                }
            }
            ClientMessage::ComputerAnswer { session_id, card_id, answer } => self.plugged().computers.answer(&session_id, &card_id, answer),
            ClientMessage::ComputerStop { session_id } => self.plugged().computers.stop(&session_id),
            ClientMessage::ComputerForget { bundle_id } => self.plugged().computers.forget_app(&bundle_id).map_err(|error| error.to_string())?,
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn hello(&self, hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        let plugged = self.plugged();
        hello.computers = Some(plugged.computers.states());
        hello.computer_support = Some(plugged.support.clone());
        let full = self.hub.settings.borrow().preferences.device_permissions.full;
        let owner = page.is_master() || (page.device_id().is_some() && !page.computer() && full);
        owner.then(|| OwnMessage::ComputerApps { apps: plugged.computers.apps() }).into_iter().collect()
    }

    async fn shutdown(&self) {
        if let Some(plugged) = self.plugged.get() {
            plugged.computers.shutdown().await;
        }
    }
}

/// What Computers asks of the server around it.
struct Server {
    hub: Rc<Hub>,
    /// the sessions that have the apps on, as last told: their processes change only when this does
    on: RefCell<HashSet<String>>,
    /// the cards the user was told of
    cards: RefCell<HashSet<String>>,
}

impl ComputerServer for Server {
    fn plan_mode(&self, session_id: &str) -> bool {
        plan_mode(&self.hub, session_id)
    }

    // a page of this computer: a phone's web browser says nothing of this screen
    fn snowkite_in_browser(&self) -> bool {
        self.hub.pages().iter().any(|page| page.is_master() && page.in_browser.get())
    }

    fn is_snowkite_page(&self, url: &str) -> bool {
        let port = self.hub.config().port;
        ["127.0.0.1", "localhost"].iter().any(|host| url.starts_with(&format!("http://{host}:{port}/")))
    }

    fn in_turn(&self, session_id: &str) -> bool {
        session(&self.hub, session_id).is_some_and(|session| matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm))
    }

    fn app_names<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Vec<(String, String)>> {
        app_names(bundle_id.to_owned(), self.hub.env.clone()).boxed_local()
    }

    fn app_icon<'a>(&'a self, bundle_id: &'a str) -> LocalBoxFuture<'a, Option<Vec<u8>>> {
        app_icon(bundle_id.to_owned(), self.hub.env.clone()).boxed_local()
    }

    fn on_apps(&self, apps: Vec<ComputerApp>) {
        self.hub.broadcast_to(OwnMessage::ComputerApps { apps }, To::Master);
    }

    fn interrupt(&self, session_id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        ready(self.hub.app().map_or(Ok(()), |app| app.sessions.manager.interrupt(session_id))).boxed_local()
    }

    fn on_state(&self, session_id: &str, state: Option<&ComputerState>) {
        self.hub.broadcast(OwnMessage::Computer { session_id: session_id.to_owned(), computer: state.cloned() });
        let changed = match state.is_some_and(|state| state.on) {
            true => self.on.borrow_mut().insert(session_id.to_owned()),
            false => self.on.borrow_mut().remove(session_id),
        };
        if changed && !self.hub.stopping() {
            // not from within a session's own news, which may be what turned it off
            let (hub, id) = (self.hub.clone(), session_id.to_owned());
            spawn_local(async move {
                if let Some(app) = hub.app() {
                    app.sessions.manager.computer_changed(&id);
                }
            });
        }
        let Some(card) = state.and_then(|state| state.card.as_ref()) else { return };
        if self.cards.borrow_mut().insert(card.id.clone()) {
            let name = session(&self.hub, session_id).map(|session| session.name).unwrap_or_default();
            self.hub.tell_screen(&name, &(st().computer.asks)(&card.app.name), session_id);
        }
    }

    fn host(&self) -> String {
        computer_host(self.hub.app_port.is_some(), &self.hub.env)
    }

    fn log(&self, message: &str, error: &str) {
        self.hub.log(message, Some(error));
    }
}

struct Web {
    hub: Rc<Hub>,
    computers: Rc<Computers>,
}

/// What a session's address reaches of Computers.
struct Caller {
    hub: Rc<Hub>,
    computers: Rc<Computers>,
    session_id: String,
}

impl ComputerCaller for Caller {
    fn act(&self, request: ComputerRequest) -> LocalBoxFuture<'static, ComputerOutcome> {
        self.computers.act(&self.session_id, request).boxed_local()
    }

    fn plan_mode(&self) -> bool {
        plan_mode(&self.hub, &self.session_id)
    }
}

impl sides::Computer for Web {
    fn key(&self, session_id: &str) -> Secret {
        key(&self.hub, session_id)
    }

    fn on(&self, session_id: &str) -> bool {
        self.computers.state(session_id).is_some_and(|state| state.on)
    }

    fn handle(&self, session_id: String, body: String) -> LocalBoxFuture<'static, McpReply> {
        let caller = Caller { hub: self.hub.clone(), computers: self.computers.clone(), session_id };
        async move { handle_computer(&caller, &body, &caller.hub.version).await }.boxed_local()
    }

    fn icon(&self, session_id: String, bundle_id: String) -> LocalBoxFuture<'static, Option<Bytes>> {
        let computers = self.computers.clone();
        async move { computers.icon(&session_id, &bundle_id).await }.boxed_local()
    }

    fn watch(&self, session_id: &str, device_id: Option<&str>) -> Option<sides::Pictures> {
        self.computers.watch(session_id, device_id.map(str::to_owned)).map(|viewer| viewer.boxed_local() as sides::Pictures)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::future::Future;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::Duration;

    use futures_util::StreamExt;
    use serde_json::{Value, json};
    use shared::types::ComputerSupport;
    use tokio::task::LocalSet;

    use super::Server;
    #[cfg(target_os = "macos")]
    use crate::claude::process::ClaudeBinary;
    use crate::computer::sessions::ComputerServer;
    use std::cell::RefCell;
    use tokio::time::timeout;

    use crate::app::App;
    use crate::app::areas::terminal::tests::{Screen, screen};
    use crate::app::hub::Page;
    use crate::base::environment::Environment;
    use crate::i18n::st;
    use crate::web::security::Principal;

    /// An app on a fake Mac of its own, with one saved session "kept" and a linked phone and computer.
    async fn on_a_mac<F: Future<Output = ()>>(test: impl FnOnce(Rc<App>) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let work = root.join("work");
        std::fs::create_dir(&work).unwrap();
        let saved = json!({ "sessions": [{ "id": "kept", "name": "Alpha", "cwd": work, "state": "wait" }] });
        std::fs::write(root.join("sessions.json"), saved.to_string()).unwrap();
        let device = |id: &str, scope: &str, hash: &str| {
            json!({ "id": id, "name": id, "scope": scope, "createdAt": 4_000_000_000_000_u64, "lastSeenAt": 4_000_000_000_000_u64,
                "lastAddress": "100.64.0.7", "tokenHash": hash.repeat(64),
                "publicKey": { "kty": "EC", "crv": "P-256", "x": "axfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpY", "y": "T-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU" } })
        };
        let devices = json!({ "devices": [device("phone0000001", "mobile", "a"), device("laptop000001", "computer", "b")] });
        std::fs::write(root.join("devices.json"), devices.to_string()).unwrap();
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/fake-computer.mjs").to_string_lossy().into_owned();
        let env = [("OFFICE_DIR", &root), ("HOME", &root), ("FAKE_COMPUTER", &root)].map(|(name, path)| (name.to_owned(), path.to_string_lossy().into_owned()));
        let mut env = Environment::from(env);
        env.insert("PATH".to_owned(), std::env::var("PATH").unwrap());
        env.insert("OFFICE_COMPUTER_DRIVER".to_owned(), fake.clone());
        env.insert("OFFICE_COMPUTER_WATCH".to_owned(), fake);
        let app = crate::app::tests::app_from(&root, env, None, Vec::new());
        app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
        app.hub.apply_settings();
        LocalSet::new()
            .run_until(async {
                app.sessions.manager.init().await.unwrap();
                app.computer.plug(ComputerSupport::Yes);
                test(app.clone()).await;
                app.shutdown().await;
            })
            .await;
    }

    fn say(app: &Rc<App>, page: &Rc<Page>, message: Value) {
        app.hear(page, message.to_string());
    }

    fn switch(app: &Rc<App>, page: &Rc<Page>, action: &str) {
        say(app, page, json!({ "t": "computer", "sessionId": "kept", "action": action }));
    }

    /// The next state of "kept" with the Mac apps that is like that.
    async fn state(screen: &mut Screen, like: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = screen.until("computer").await;
            if message["sessionId"] == "kept" && like(&message["computer"]) {
                return message["computer"].clone();
            }
        }
    }

    async fn turned_on(app: &Rc<App>) -> (Rc<Page>, Screen) {
        let (page, mut screen) = screen(app).await;
        switch(app, &page, "on");
        state(&mut screen, |computer| computer["phase"] == "ready").await;
        (page, screen)
    }

    #[tokio::test]
    async fn a_phone_and_a_linked_computer_may_not_turn_them_on() {
        on_a_mac(|app| async move {
            app.hub.settings.borrow_mut().preferences.device_permissions.full = true;
            for (id, computer) in [("phone0000001", false), ("laptop000001", true)] {
                let (page, mut theirs) = crate::app::tests::page(&app, Principal::Device { device_id: id.to_owned() }, computer).await;
                switch(&app, &page, "on");
                assert_eq!(theirs.next().await["text"], st().devices.forbidden, "{id}");
            }
            assert!(app.computer.mcp_config("kept").is_none(), "nothing was turned on");
            turned_on(&app).await;
            assert!(app.computer.mcp_config("kept").is_some());
        })
        .await;
    }

    #[tokio::test]
    async fn an_unlinked_phone_is_sent_no_more_of_the_picture() {
        on_a_mac(|app| async move {
            let (page, _screen) = turned_on(&app).await;
            let web = app.computer.web().expect("the address answers");
            let mut theirs = web.watch("kept", Some("phone0000001")).expect("a stream");
            let mut mine = web.watch("kept", None).expect("a stream");
            assert!(theirs.next().await.is_some() && mine.next().await.is_some(), "the head of a picture");
            say(&app, &page, json!({ "t": "deviceRevoke", "id": "phone0000001" }));
            assert_eq!(timeout(Duration::from_secs(5), theirs.next()).await.expect("ended at once"), None);
            assert!(timeout(Duration::from_millis(100), mine.next()).await.is_err(), "this computer's goes on");
        })
        .await;
    }

    /// Its turn under way, with contract/fake-claude.ts waiting on a permission: the Mac's apps are used in a turn only.
    #[cfg(target_os = "macos")]
    async fn in_turn(app: &Rc<App>, page: &Rc<Page>) {
        app.hub.set_claude(ClaudeBinary { path: concat!(env!("CARGO_MANIFEST_DIR"), "/../contract/fake-claude.ts").to_owned(), version: "2.1.337".to_owned() });
        say(app, page, json!({ "t": "send", "sessionId": "kept", "text": "ask permission" }));
        timeout(Duration::from_secs(20), async {
            while app.sessions.manager.session("kept").map_or(true, |session| session.snapshot().permissions.is_empty()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the fake Claude asks a permission");
    }

    /// does nothing for a session whose turn is over, and takes a page of this computer's web browser for one that may show
    /// Snowkite
    #[tokio::test]
    async fn an_apps_call_outside_a_turn_does_nothing() {
        on_a_mac(|app| async move {
            let (page, _screen) = turned_on(&app).await;
            let web = app.computer.web().unwrap();
            let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "look", "arguments": {} } });
            let answer = web.handle("kept".to_owned(), call.to_string()).await.json.unwrap();
            assert_eq!(answer["result"]["content"][0]["text"], (st().computer.failed.turn_ended));
            let server = Server { hub: app.hub.clone(), on: RefCell::default(), cards: RefCell::default() };
            assert!(!server.snowkite_in_browser());
            say(&app, &page, json!({ "t": "presence", "active": false, "inBrowser": true }));
            // heard in its turn
            timeout(Duration::from_secs(5), async {
                while !server.snowkite_in_browser() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("a page in a web browser");
            let port = app.hub.config().port;
            assert!(server.is_snowkite_page(&format!("http://localhost:{port}/")) && server.is_snowkite_page(&format!("http://127.0.0.1:{port}/x")));
            assert!(!server.is_snowkite_page(&format!("http://example.com:{port}/")));
        })
        .await;
    }

    /// removes at once the captures of the screen the driver of before left
    #[tokio::test]
    async fn removes_what_the_driver_of_before_left_of_the_screen() {
        on_a_mac(|app| async move {
            let folder = app.hub.config().data_dir.join("computer");
            std::fs::create_dir_all(folder.join("pictures")).unwrap();
            std::fs::create_dir_all(folder.join("home/.peekaboo/snapshots")).unwrap();
            std::fs::write(folder.join("pictures/last.png"), "a picture").unwrap();
            // as the server does when it starts again
            let started = super::Computer::new(&app.hub);
            started.plug(ComputerSupport::Yes);
            assert!(!folder.join("pictures").exists() && !folder.join("home").exists());
        })
        .await;
    }

    /// keeps the apps agreed to for good, tells them to this computer's pages, and forgets one taken back
    #[tokio::test]
    async fn the_apps_agreed_to_are_told_to_this_computer_and_taken_back() {
        on_a_mac(|app| async move {
            let file = app.hub.config().data_dir.join("computer-apps.json");
            std::fs::write(&file, r#"[{"bundleId":"com.apple.Notes","name":"Notes"}]"#).unwrap();
            app.computer.plug(ComputerSupport::Yes);
            let (page, mut screen) = turned_on(&app).await;
            say(&app, &page, json!({ "t": "computerForget", "bundleId": "com.apple.Notes" }));
            let told = screen.until("computerApps").await;
            assert_eq!(told["apps"], json!([]));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "[]");
        })
        .await;
    }

    // the app is looked for where macOS keeps its own
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn an_apps_card_is_told_once_at_this_screen() {
        on_a_mac(|app| async move {
            app.hub.settings.borrow_mut().preferences.notifications = true;
            let (page, mut screen) = turned_on(&app).await;
            say(&app, &page, json!({ "t": "presence", "active": true }));
            in_turn(&app, &page).await;
            let web = app.computer.web().unwrap();
            let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "open_app", "arguments": { "app": "TextEdit" } } });
            let asked = tokio::task::spawn_local(web.handle("kept".to_owned(), call.to_string()));
            let (mut card, mut toasts) = (Value::Null, 0);
            while card.is_null() || toasts == 0 {
                let message = screen.next().await;
                if message["t"] == "toast" {
                    assert!(message["text"].as_str().unwrap().contains("TextEdit"), "{message}");
                    toasts += 1;
                } else if message["t"] == "computer" {
                    card = message["computer"]["card"].clone();
                }
            }
            say(&app, &page, json!({ "t": "computerAnswer", "sessionId": "kept", "cardId": card["id"], "answer": "refuse" }));
            asked.await.unwrap();
            say(&app, &page, json!({ "t": "computerStop", "sessionId": "kept" }));
            loop {
                let message = screen.next().await;
                assert_ne!(message["t"], "toast", "{message}");
                if message["t"] == "computer" && message["computer"]["on"] == false {
                    break;
                }
            }
            assert_eq!(toasts, 1);
        })
        .await;
    }

    #[tokio::test]
    async fn a_session_at_rest_has_them_off_and_a_forgotten_one_says_so() {
        on_a_mac(|app| async move {
            let (page, mut screen) = turned_on(&app).await;
            say(&app, &page, json!({ "t": "rest", "sessionId": "kept" }));
            state(&mut screen, |computer| computer["on"] == false).await;
            assert!(app.computer.mcp_config("kept").is_none());
            say(&app, &page, json!({ "t": "forget", "sessionId": "kept" }));
            state(&mut screen, Value::is_null).await;
        })
        .await;
    }
}
