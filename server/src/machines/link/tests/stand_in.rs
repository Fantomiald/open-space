//! A machine for the tests of this computer's side: the real web server, devices,
//! scope and once-only filter, with sessions that are only a list of events. A relay stands between the two, to cut the
//! link or to have it swallow what goes through, as a sleeping computer's does.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::io;
use std::rc::Rc;
use std::time::Duration;

use crate::devices::rules::DEFAULT_DEVICE_PERMISSIONS;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::accounts::app::CAPABILITIES;
use shared::types::{ClientMessage, DeviceKind, DeviceVia, Secret, ServerMessage};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, LocalSet, spawn_local};

use crate::base::once::Once;
use crate::base::{json as js, now_ms};
use crate::devices::linked::answers::{DeviceAnswers, Held as HeldAnswer};
use crate::devices::linked::computer_scope::{Caller, computer_may, computer_scope, shown_to};
use crate::devices::linked::devices::{Claim, Devices, Link, Pairing, parse_claim_input, parse_link_input};
use crate::devices::push::Pipe;
use crate::machines::link::{Dial, Timing};
use crate::settings::preferences::default_preferences;
use crate::web::http::sides::{self, ClaimOutcome, LinkOutcome};
use crate::web::http::{Connection, Door, Options, Server};
use crate::web::security::{Principal, allow_phone, loopback_policy};

pub const HOST: &str = "box.example.ts.net";
pub const ADDRESS: &str = "https://box.example.ts.net";

pub async fn local<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

/// Longer than a loaded computer takes over anything: for a wait that only ends a test that would hang.
pub const LONG: Duration = Duration::from_secs(60);

/// A link that waits out a loaded computer: a silent one is dead after 30 s here, 20 s for real.
pub const TIMING: Timing = Timing {
    ping: Duration::from_millis(30),
    dead: Duration::from_secs(30),
    min_retry: Duration::from_millis(5),
    max_retry: Duration::from_millis(40),
    stale: Duration::from_secs(300),
};

/// For the tests of the silence itself: dead after 2 s, so that a stall of a loaded computer is not taken for it.
pub const SILENT: Timing = Timing { dead: Duration::from_secs(2), ..TIMING };

/// Waits until `ready` is true, or fails after [`LONG`].
pub async fn until(what: &str, ready: impl Fn() -> bool) {
    until_within(LONG, what, ready).await;
}

/// Waits for a [`SILENT`] link to be found dead. The stand-in's own server pings every 25 s and closes what does not
/// answer: a longer wait would pass with a link that drops nothing on silence.
pub async fn found_dead(ready: impl Fn() -> bool) {
    until_within(Duration::from_secs(15), "found dead", ready).await;
}

async fn until_within(limit: Duration, what: &str, ready: impl Fn() -> bool) {
    let end = tokio::time::Instant::now() + limit;
    while tokio::time::Instant::now() < end {
        if ready() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("never happened: {what}");
}

struct Linked(Rc<Devices>, Rc<DeviceAnswers>);

impl sides::Devices for Linked {
    fn authenticate(&self, cookie: &str, via: DeviceVia) -> Option<String> {
        self.0.authenticate(cookie, &via).map(|device| device.id)
    }
    fn challenge(&self, device_id: &str) -> String {
        self.0.challenge(device_id)
    }
    fn proof_valid(&self, device_id: &str, proof: Option<&str>) -> bool {
        self.0.proof_valid(device_id, proof)
    }
    fn computer(&self, device_id: &str) -> bool {
        self.0.computer(device_id)
    }
    fn hold(&self, device_id: &str) -> Option<HeldAnswer> {
        Some(self.1.hold(device_id))
    }
    fn offer_open(&self, via: DeviceVia, kind: DeviceKind) -> bool {
        self.0.offer_open(&via, &kind)
    }
    fn link(&self, body: Value, via: DeviceVia, kind: DeviceKind) -> LocalBoxFuture<'static, LinkOutcome> {
        let outcome = match self.0.link(parse_link_input(&body), &via, &kind) {
            Link::Requested { request_id, .. } => LinkOutcome::Requested { request_id },
            Link::Cancelled => LinkOutcome::Cancelled,
            Link::Refused => LinkOutcome::Refused,
            Link::Closed => LinkOutcome::Closed,
        };
        Box::pin(async move { outcome })
    }
    fn claim(&self, body: &Value, via: DeviceVia) -> Option<ClaimOutcome> {
        let (request_id, code) = parse_claim_input(body)?;
        Some(match self.0.claim(&request_id, code.expose(), &via).unwrap() {
            Claim::Pending => ClaimOutcome::Pending,
            Claim::Linked { cookie, .. } => ClaimOutcome::Linked { cookie },
            Claim::Refused => ClaimOutcome::Refused,
            Claim::Expired => ClaimOutcome::Expired,
            Claim::Cancelled => ClaimOutcome::Cancelled,
            Claim::Full => ClaimOutcome::Full,
            Claim::Busy => ClaimOutcome::Busy,
        })
    }
    fn trusted(&self, _: &str) -> bool {
        false
    }
    fn link_trusted(&self, _: &Value, _: DeviceVia) -> Option<ClaimOutcome> {
        None
    }
    fn deny(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
        false
    }
    fn allow(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
        false
    }
    fn resubscribe(&self, _: &str, _: &Value) -> bool {
        false
    }
}

/// What the machine holds and saw.
#[derive(Default)]
pub struct Held {
    /// the sessions, and the events of each
    pub sessions: RefCell<Vec<(Value, Vec<Value>)>>,
    /// what each `send` it applied said
    pub applied: RefCell<Vec<String>>,
    /// every message it got, as it arrived
    pub arrived: RefCell<Vec<Value>>,
    pub connections: Cell<usize>,
    clients: RefCell<Vec<crate::web::http::Client>>,
    /// which connection shows which terminal
    attached: RefCell<Vec<(String, crate::web::http::Client)>>,
    once: RefCell<Rc<Once>>,
    boot: Cell<u32>,
    speaks: RefCell<Option<(String, Vec<String>)>>,
}

struct Relay {
    swallow: Cell<(bool, bool)>,
    lumping: Cell<u64>,
    /// pieces of so many bytes, so many ms apart
    trickle: Cell<Option<(usize, u64)>>,
    relayed: RefCell<Vec<AbortHandle>>,
}

pub struct StandIn {
    pub devices: Rc<Devices>,
    pub held: Rc<Held>,
    answers: Rc<DeviceAnswers>,
    relay: Rc<Relay>,
    port: u16,
    web_port: u16,
    listening: Vec<AbortHandle>,
    folder: tempfile::TempDir,
}

/// What this computer's side connects with, in place of TLS to the machine's name; `dialled` counts.
pub struct Plain {
    port: u16,
    pub dialled: Rc<Cell<usize>>,
}

impl Dial for Plain {
    fn dial(&self, hostname: &str) -> LocalBoxFuture<'static, io::Result<Pipe>> {
        assert_eq!(hostname, HOST);
        self.dialled.set(self.dialled.get() + 1);
        let port = self.port;
        Box::pin(async move { Ok(Box::new(TcpStream::connect(("127.0.0.1", port)).await?) as Pipe) })
    }
}

fn say(client: &crate::web::http::Client, caller: &Caller, message: Value) {
    let message: ServerMessage = serde_json::from_value(message).expect("a message of a server");
    if let Some(shown) = shown_to(caller, &message, &DEFAULT_DEVICE_PERMISSIONS) {
        client.send(js::stringify(&shown));
    }
}

fn welcome(devices: Rc<Devices>, held: Rc<Held>, connection: Connection) {
    let Connection { client, mut incoming, caller, .. } = connection;
    let device_id = match caller {
        Principal::Device { device_id } => device_id,
        Principal::Master => String::new(),
    };
    let caller = Caller::Device { device_id: device_id.clone(), computer: true };
    held.connections.set(held.connections.get() + 1);
    held.clients.borrow_mut().retain(crate::web::http::Client::is_open);
    held.clients.borrow_mut().push(client.clone());
    let (version, capabilities) = held.speaks.borrow().clone().unwrap_or_else(|| ("2.6.2".into(), CAPABILITIES.iter().map(|one| one.as_str().to_owned()).collect()));
    let sessions: Vec<Value> = held.sessions.borrow().iter().map(|(info, _)| info.clone()).collect();
    let preferences = serde_json::to_value(default_preferences("/home/lina")).unwrap();
    say(
        &client,
        &caller,
        json!({
            "t": "hello", "claude": { "found": true, "version": "2.1.0" }, "roots": ["/home/lina/work"], "sessions": sessions, "commands": [], "folderCommands": {},
            "models": [{ "value": "default", "label": "Default", "efforts": [] }], "quota": null, "build": "dev", "capabilities": capabilities, "crew": [],
            "preferences": preferences, "onboarded": true, "rootsLocked": false, "claudeDefaults": { "current": {}, "outputStyles": [] }, "appUpdate": null, "browsers": {},
            "browserAvailable": false, "device": { "id": device_id, "name": "laptop", "scope": computer_scope() }, "version": version, "boot": format!("boot{}", held.boot.get())
        }),
    );
    spawn_local(async move {
        while let Some(text) = incoming.recv().await {
            let raw = js::parse(&text).unwrap_or_default();
            held.arrived.borrow_mut().push(raw.clone());
            let message = serde_json::from_value::<ClientMessage>(raw.clone()).ok();
            let once = held.once.borrow().clone();
            let handle = async {
                let Some(message) = message.filter(computer_may) else { return };
                match message {
                    ClientMessage::Send { text, .. } => held.applied.borrow_mut().push(text),
                    ClientMessage::TerminalAttach { terminal_id } => held.attached.borrow_mut().push((terminal_id, client.clone())),
                    ClientMessage::UnlinkMe => {
                        let _ = devices.revoke(&device_id);
                        client.terminate();
                    }
                    ClientMessage::Log { session_id, after, .. } => {
                        let events = held.sessions.borrow().iter().find(|(info, _)| info["id"] == session_id.as_str()).map(|(_, events)| events.clone());
                        if let Some(events) = events {
                            let events: Vec<Value> = events.into_iter().filter(|event| event["seq"].as_f64() > Some(after.0)).collect();
                            say(&client, &caller, json!({ "t": "log", "sessionId": session_id, "events": events, "truncated": false }));
                        }
                    }
                    _ => {}
                }
            };
            once.apply(&device_id, &raw, handle, |mid| say(&client, &caller, json!({ "t": "took", "mid": mid }))).await;
        }
    });
}

async fn pass(near: TcpStream, port: u16, relay: Rc<Relay>) {
    let Ok(far) = TcpStream::connect(("127.0.0.1", port)).await else { return };
    let (mut near_read, mut near_write) = near.into_split();
    let (mut far_read, mut far_write) = far.into_split();
    let up = async {
        let mut chunk = [0; 65536];
        while let Ok(read @ 1..) = near_read.read(&mut chunk).await {
            if !relay.swallow.get().0 && far_write.write_all(&chunk[..read]).await.is_err() {
                break;
            }
        }
    };
    let down = async {
        let mut chunk = [0; 65536];
        while let Ok(read @ 1..) = far_read.read(&mut chunk).await {
            if relay.swallow.get().1 {
                continue;
            }
            let mut held = chunk[..read].to_vec();
            if relay.lumping.get() > 0 {
                let release = tokio::time::Instant::now() + Duration::from_millis(relay.lumping.get());
                while let Ok(Ok(read @ 1..)) = tokio::time::timeout_at(release, far_read.read(&mut chunk)).await {
                    held.extend_from_slice(&chunk[..read]);
                }
            }
            let (size, pause) = relay.trickle.get().unwrap_or((held.len(), 0));
            for piece in held.chunks(size) {
                if near_write.write_all(piece).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(pause)).await;
            }
        }
    };
    tokio::select! {
        () = up => {}
        () = down => {}
    }
}

impl StandIn {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let devices = Rc::new(Devices::new(None, now_ms, |_| {}));
        let held = Rc::new(Held::default());
        let web = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let web_port = web.local_addr().unwrap().port();
        let policy = Rc::new(RefCell::new(loopback_policy(&[web_port], Secret::from("test-secret".to_owned()))));
        allow_phone(&mut policy.borrow_mut(), HOST);
        let base = folder.path().to_owned();
        let mut options = Options::new(policy, base.clone(), base.clone(), base.clone(), base.clone(), base);
        let answers = Rc::new(DeviceAnswers::default());
        options.devices = Some(Rc::new(Linked(devices.clone(), answers.clone())));
        let (linked, kept) = (devices.clone(), held.clone());
        options.on_connection = Box::new(move |connection| welcome(linked.clone(), kept.clone(), connection));
        let shown = folder.path().to_owned();
        // every session works in the machine's folder
        options.session_file = Some(Box::new(move |_, relative, _| Some(shown.join(relative)).filter(|file| file.is_file())));
        let server = spawn_local(Server::new(options).serve(web, Door::Main)).abort_handle();
        let relay = Rc::new(Relay { swallow: Cell::default(), lumping: Cell::default(), trickle: Cell::default(), relayed: RefCell::default() });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let through = relay.clone();
        let relaying = spawn_local(async move {
            while let Ok((near, _)) = listener.accept().await {
                let task = spawn_local(pass(near, web_port, through.clone()));
                through.relayed.borrow_mut().push(task.abort_handle());
            }
        })
        .abort_handle();
        Self { devices, held, answers, relay, port, web_port, listening: vec![server, relaying], folder }
    }

    /// Where its server listens, past the relay.
    pub fn web_port(&self) -> u16 {
        self.web_port
    }

    /// Unlinks a device, and cuts what is being sent to it, as the server does.
    pub fn unlink(&self, device_id: &str) {
        self.devices.revoke(device_id).1.unwrap();
        self.answers.cut(&[device_id.to_owned()]);
    }

    /// Where its pictures, uploads and session files are.
    pub fn folder(&self) -> &std::path::Path {
        self.folder.path()
    }

    /// Output of a terminal, to who shows it.
    pub fn print(&self, terminal_id: &str, data: &str) {
        for (_, client) in self.held.attached.borrow().iter().filter(|(shown, _)| shown == terminal_id) {
            client.send(json!({ "t": "terminalOutput", "terminalId": terminal_id, "data": data }).to_string());
        }
    }

    pub fn dial(&self) -> Plain {
        Plain { port: self.port, dialled: Rc::default() }
    }

    /// The link a machine prints.
    pub fn offer(&self) -> String {
        let offer = self.devices.create_offer(DeviceVia::Tailscale, DeviceKind::Computer).expect("room for one more");
        format!("{ADDRESS}/computer#{}.{}", offer.id, offer.code.expose())
    }

    /// The user's yes (or no) on the request shown; the 6 digits it showed.
    pub fn approve(&self, allow: bool) -> Option<String> {
        let request = self.devices.pairing().and_then(|Pairing { request, .. }| request)?;
        self.devices.decide(&request.id, allow);
        Some(request.code)
    }

    pub fn add(&self, session: Value) {
        self.held.sessions.borrow_mut().push((session, Vec::new()));
    }

    /// An event of a session, kept and told to whoever is connected.
    pub fn emit(&self, session_id: &str, text: &str) {
        let event = {
            let mut sessions = self.held.sessions.borrow_mut();
            let (_, events) = sessions.iter_mut().find(|(info, _)| info["id"] == session_id).expect("a session of the machine");
            let event = json!({ "seq": events.len() + 1, "at": 1, "ev": { "k": "say", "who": "chef", "text": text } });
            events.push(event.clone());
            event
        };
        let mut told = json!({ "t": "ev", "sessionId": session_id });
        told.as_object_mut().unwrap().extend(event.as_object().unwrap().clone());
        self.raw(&told.to_string());
    }

    /// Whatever is given, as is: what a machine that is not to be trusted sends.
    pub fn raw(&self, payload: &str) {
        for client in self.held.clients.borrow().iter() {
            client.send(payload.to_owned());
        }
    }

    pub fn cut(&self) {
        for task in self.relay.relayed.borrow_mut().drain(..) {
            task.abort();
        }
    }

    pub fn swallow(&self, up: bool, down: bool) {
        self.relay.swallow.set((up, down));
    }

    /// What the machine sends is held `ms` and arrives in one piece.
    pub fn lump(&self, ms: u64) {
        self.relay.lumping.set(ms);
    }

    pub fn trickle(&self, size: usize, pause: u64) {
        self.relay.trickle.set(Some((size, pause)));
    }

    /// Another run of the server: its devices stay, what it had of mids and its boot do not.
    pub fn restart(&self) {
        *self.held.once.borrow_mut() = Rc::default();
        self.held.boot.set(self.held.boot.get() + 1);
        self.cut();
    }

    pub fn speaks(&self, version: &str, capabilities: &[&str]) {
        *self.held.speaks.borrow_mut() = Some((version.to_owned(), capabilities.iter().map(|&one| one.to_owned()).collect()));
    }

    pub fn close(&self) {
        self.cut();
        for task in &self.listening {
            task.abort();
        }
    }
}
