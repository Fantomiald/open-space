//! server/machine-link.ts: one WebSocket to a machine (machines.rs), from challenge to close, that comes back by itself.
//! The nonce the machine gives is signed with the key made at pairing, then the socket is watched: a silent one (the other
//! computer asleep) is dropped. What acts carries a `mid` the machine applies once (base/once.rs), and is kept until it
//! says it took it: sent again, in order, to the same run of the machine only, else said not to have arrived. Everything
//! that comes in goes through `from_machine`, everything that leaves through `to_machine` (messages.rs).

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::Value;
use shared::types::{ClientMessage, MachineState, OwnMessage, ServerMessage, ToastKind};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{Notify, mpsc};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_tungstenite::client_async_with_config;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, ORIGIN};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use super::machines::{Dial, Machine, Machines, hostname, post};
use super::messages::{from_machine, to_machine};
use crate::agents::specs::limit_question::random_id;
use crate::base::{json as js, now_ms, order};
use crate::devices::push::Pipe;
use crate::i18n::st;
use crate::web::security::DEVICE_COOKIE;

/// what a machine must speak (shared/capabilities.ts)
const NEEDED: [&str; 2] = ["protocol-1", "computer-1"];
/// reads, and what is of the moment only: never kept, never sent again
const NOT_KEPT: [&str; 16] = [
    "log",
    "presence",
    "directories",
    "folderInfo",
    "conversations",
    "changes",
    "branches",
    "listFolder",
    "readFile",
    "findPaths",
    "inspect",
    "terminalAttach",
    "terminalDetach",
    "terminalInput",
    "terminalResize",
    "browserInput",
];
/// messages sent and not taken yet: past this, the machine is not taking them and no more are
const MAX_KEPT: usize = 500;
/// the largest message read from a machine: a larger one ends the connection
const MAX_FRAME: usize = 32_000_000;

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub ping: Duration,
    /// a connection that says nothing for this long is dead
    pub dead: Duration,
    pub min_retry: Duration,
    pub max_retry: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { ping: Duration::from_secs(10), dead: Duration::from_secs(20), min_retry: Duration::from_millis(500), max_retry: Duration::from_secs(15) }
    }
}

pub struct LinkOptions {
    pub machines: Rc<Machines>,
    pub id: String,
    /// the version of Atrium here, to say which side is behind
    pub version: String,
    /// this computer's home folder, for the folders a machine's settings write with `~`
    pub home: String,
    /// what the machine says, filtered; a `machine` snapshot comes first at each connection
    pub on_message: Box<dyn Fn(ServerMessage)>,
    pub on_state: Box<dyn Fn(MachineState)>,
    pub dial: Rc<dyn Dial>,
    pub timing: Timing,
}

struct Inner {
    options: LinkOptions,
    state: RefCell<MachineState>,
    version: RefCell<Option<String>>,
    seen_at: Cell<Option<i64>>,
    closed: Cell<bool>,
    /// what goes out on the connection, from its opening to its close
    socket: RefCell<Option<mpsc::UnboundedSender<Message>>>,
    /// waiting out the back off, which `retry` cuts short
    waiting: Cell<bool>,
    retry: Notify,
    tries: Cell<u32>,
    /// the run of the machine what is kept was sent to
    boot: RefCell<Option<String>>,
    /// what acts and was not taken yet, its mid and its text, in the order sent
    kept: RefCell<Vec<(String, String)>>,
}

/// The link, in a task of its own: called in a `LocalSet`. Dropping it closes it.
pub struct MachineLink {
    inner: Rc<Inner>,
    task: RefCell<Option<AbortHandle>>,
}

impl Drop for MachineLink {
    fn drop(&mut self) {
        self.close();
    }
}

impl MachineLink {
    pub fn new(options: LinkOptions) -> Self {
        let inner = Rc::new(Inner {
            options,
            state: RefCell::new(MachineState::Connecting),
            version: RefCell::default(),
            seen_at: Cell::default(),
            closed: Cell::default(),
            socket: RefCell::default(),
            waiting: Cell::default(),
            retry: Notify::new(),
            tries: Cell::default(),
            boot: RefCell::default(),
            kept: RefCell::default(),
        });
        let task = spawn_local(inner.clone().run()).abort_handle();
        Self { inner, task: RefCell::new(Some(task)) }
    }

    pub fn state(&self) -> MachineState {
        self.inner.state.borrow().clone()
    }

    /// the version of Atrium on the machine, once it said one
    pub fn version(&self) -> Option<String> {
        self.inner.version.borrow().clone()
    }

    /// when it last answered, ms
    pub fn seen_at(&self) -> Option<i64> {
        self.inner.seen_at.get()
    }

    /// Sends a message of the page to the machine; false when it was not: the machine is away (the page keeps the text),
    /// the message is not one for it, or too many wait to be taken.
    pub fn send(&self, message: &ClientMessage) -> bool {
        self.inner.send(message)
    }

    /// Tries at once instead of waiting out the back off.
    pub fn retry(&self) {
        if self.inner.waiting.replace(false) {
            self.inner.tries.set(0);
            self.inner.retry.notify_one();
        }
    }

    /// Has the machine forget this computer, if it is there to hear it, and closes for good.
    pub fn unlink(&self) {
        self.inner.send(&ClientMessage::UnlinkMe);
        if let Some(socket) = self.inner.socket.borrow_mut().take() {
            // closed after what was just sent, where stopping the task could drop it: it ends by itself
            let _ = socket.send(Message::Close(None));
            self.task.borrow_mut().take();
        }
        self.close();
    }

    pub fn close(&self) {
        self.inner.closed.set(true);
        self.inner.socket.borrow_mut().take();
        if let Some(task) = self.task.borrow_mut().take() {
            task.abort();
        }
    }
}

/// What the connection goes through, noting when a byte was last heard: a long message on a slow link is no silence.
struct Heard {
    pipe: Pipe,
    at: Rc<Cell<Instant>>,
}

impl AsyncRead for Heard {
    fn poll_read(mut self: Pin<&mut Self>, context: &mut Context<'_>, buffer: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let read = Pin::new(&mut self.pipe).poll_read(context, buffer);
        if buffer.filled().len() > before {
            self.at.set(Instant::now());
        }
        read
    }
}

impl AsyncWrite for Heard {
    fn poll_write(mut self: Pin<&mut Self>, context: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.pipe).poll_write(context, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(context)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(context)
    }
}

/// The id of the last session asked for among these (SessionOptions.ref): the page that waits for it is told.
fn asked_for(kept: &[(String, String)]) -> Option<String> {
    kept.iter().rev().find_map(|(_, payload)| Some(js::parse(payload)?["options"]["ref"].as_str()?.to_owned()))
}

impl Inner {
    async fn run(self: Rc<Self>) {
        let LinkOptions { machines, id, dial, timing, .. } = &self.options;
        while !self.closed.get() {
            let Some(Machine { address, cookie: Some(cookie), key: Some(key), .. }) = machines.get(id) else { return self.revoked() };
            // an error: nothing answered, tried again later
            if let Ok(challenge) = post(&**dial, &address, "/device/challenge", None, Some(&cookie), timing.dead).await {
                if challenge.status == 401 {
                    if let Err(error) = machines.revoke(id) {
                        eprintln!("Atrium: machines.json cannot be saved: {error}");
                    }
                    return self.revoked();
                }
                let nonce = challenge.body.get("nonce").and_then(Value::as_str).filter(|_| challenge.status == 200);
                if let (Some(nonce), Some(key)) = (nonce, key.key()) {
                    let signature: Signature = SigningKey::from(&key).sign(nonce.as_bytes());
                    let proof: String = url::form_urlencoded::byte_serialize(format!("{nonce}.{}", BASE64URL.encode(signature.to_bytes())).as_bytes()).collect();
                    self.connected(&address, cookie.expose(), &proof).await;
                }
            }
            self.again().await;
        }
    }

    /// Opens the socket and watches it until it is over.
    async fn connected(&self, address: &str, cookie: &str, proof: &str) {
        let Timing { ping, dead, max_retry, .. } = self.options.timing;
        let Some(host) = hostname(address) else { return };
        let Ok(mut request) = format!("wss://{host}/ws?proof={proof}").into_client_request() else { return };
        let (Ok(origin), Ok(cookie)) = (address.parse(), format!("{DEVICE_COOKIE}={cookie}").parse()) else { return };
        request.headers_mut().insert(ORIGIN, origin);
        request.headers_mut().insert(COOKIE, cookie);
        let config = WebSocketConfig::default().max_message_size(Some(MAX_FRAME)).max_frame_size(Some(MAX_FRAME));
        let at = Rc::new(Cell::new(Instant::now()));
        let opening = async {
            let pipe = self.options.dial.dial(&host).await.ok()?;
            client_async_with_config(request, Heard { pipe, at: at.clone() }, Some(config)).await.ok()
        };
        let Ok(Some((socket, _))) = timeout(dead, opening).await else { return };
        let (mut sink, mut source) = socket.split();
        let (outbox, mut queued) = mpsc::unbounded_channel();
        *self.socket.borrow_mut() = Some(outbox.clone());
        at.set(Instant::now());
        let mut since = None;
        let reading = async {
            while let Some(Ok(message)) = source.next().await {
                let text = match &message {
                    Message::Text(text) => text.as_str().into(),
                    Message::Binary(bytes) => String::from_utf8_lossy(bytes),
                    _ => continue,
                };
                if !self.closed.get() && !self.hear(&text, &outbox, &mut since) {
                    break;
                }
            }
        };
        let writing = async {
            while let Some(message) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    break;
                }
            }
            // the reader says when it is over
            std::future::pending::<()>().await;
        };
        let pinging = async {
            loop {
                sleep(ping).await;
                let _ = outbox.send(Message::Ping(Bytes::new()));
            }
        };
        let silent = async {
            while Instant::now() < at.get() + dead {
                sleep_until(at.get() + dead).await;
            }
        };
        tokio::select! {
            () = reading => {}
            () = writing => {}
            () = pinging => {}
            () = silent => {}
        }
        self.socket.borrow_mut().take();
        // a connection that held starts the back off over; one that drops at once does not
        if since.is_some_and(|since: Instant| since.elapsed() >= max_retry) {
            self.tries.set(0);
        }
    }

    /// One message of the machine; false when the connection is to be cut.
    fn hear(&self, text: &str, socket: &mpsc::UnboundedSender<Message>, since: &mut Option<Instant>) -> bool {
        let Some(raw) = js::parse(text).filter(Value::is_object) else { return true };
        match raw["t"].as_str() {
            // one is taken on a connection: a later one is dropped, never read as a message like the others
            Some("hello") => {
                if since.is_none() {
                    let Some(online) = self.welcome(&raw, socket) else { return false };
                    *since = online.then(Instant::now);
                }
            }
            _ if since.is_none() => {}
            Some("took") => {
                if let Some(mid) = raw["mid"].as_str() {
                    self.kept.borrow_mut().retain(|(kept, _)| kept != mid);
                }
            }
            _ => {
                if let Some(message) = from_machine(&self.options.id, &raw, &self.options.home) {
                    (self.options.on_message)(message);
                }
            }
        }
        true
    }

    /// The machine's `hello`: whether it can be worked with, None when the connection is to be cut. What was not taken
    /// goes again before anything newer.
    fn welcome(&self, hello: &Value, socket: &mpsc::UnboundedSender<Message>) -> Option<bool> {
        self.seen_at.set(Some(now_ms()));
        let version = hello["version"].as_str().map(str::to_owned);
        self.version.borrow_mut().clone_from(&version);
        let capabilities = js::as_array(&hello["capabilities"]);
        if !NEEDED.iter().all(|&needed| capabilities.iter().any(|one| one == needed)) {
            let newer = order::compare_numeric(version.as_deref().unwrap_or_default(), &self.options.version) == Ordering::Greater;
            self.become_state(if newer { MachineState::Newer } else { MachineState::Older });
            let _ = socket.send(Message::Close(None));
            return Some(false);
        }
        let snapshot = from_machine(&self.options.id, hello, &self.options.home)?;
        let boot = hello["boot"].as_str()?.to_owned();
        let restarted = self.boot.borrow_mut().replace(boot.clone()).is_some_and(|before| before != boot);
        let lost = restarted && !self.kept.borrow().is_empty();
        let asked = asked_for(&self.kept.borrow()).filter(|_| lost);
        if restarted {
            self.kept.borrow_mut().clear();
        }
        for (_, payload) in self.kept.borrow().iter() {
            let _ = socket.send(Message::text(payload.clone()));
        }
        self.become_state(MachineState::Online);
        (self.options.on_message)(snapshot);
        if lost {
            self.not_arrived(asked);
        }
        Some(true)
    }

    fn send(&self, message: &ClientMessage) -> bool {
        if *self.state.borrow() != MachineState::Online {
            return false;
        }
        let Some(socket) = self.socket.borrow().clone() else { return false };
        let Some(out) = to_machine(&self.options.id, message) else { return false };
        let Ok(mut out) = serde_json::to_value(&out) else { return false };
        if NOT_KEPT.iter().any(|&kind| out["t"] == kind) {
            return socket.send(Message::text(js::stringify(&out))).is_ok();
        }
        if self.kept.borrow().len() >= MAX_KEPT {
            return false;
        }
        let mid = random_id();
        out["mid"] = mid.as_str().into();
        let payload = js::stringify(&out);
        self.kept.borrow_mut().push((mid, payload.clone()));
        // kept, so that a connection that is just ending loses nothing
        let _ = socket.send(Message::text(payload));
        true
    }

    fn not_arrived(&self, reference: Option<String>) {
        let name = self.options.machines.get(&self.options.id).map(|machine| machine.name).unwrap_or_default();
        let toast = OwnMessage::Toast { kind: ToastKind::Error, text: (st().machines.not_arrived)(&name), r#ref: reference };
        (self.options.on_message)(ServerMessage { message: toast, machine: Some(self.options.id.clone()) });
    }

    fn revoked(&self) {
        let (lost, asked) = {
            let mut kept = self.kept.borrow_mut();
            let found = (!kept.is_empty(), asked_for(&kept));
            kept.clear();
            found
        };
        if lost {
            self.not_arrived(asked);
        }
        self.become_state(MachineState::Revoked);
    }

    /// Waits before the next try, longer each time.
    async fn again(&self) {
        if self.closed.get() {
            return;
        }
        if matches!(*self.state.borrow(), MachineState::Online | MachineState::Connecting) {
            self.become_state(MachineState::Offline);
        }
        let Timing { min_retry, max_retry, .. } = self.options.timing;
        let delay = min_retry.saturating_mul(2u32.saturating_pow(self.tries.get())).min(max_retry);
        self.tries.set(self.tries.get().saturating_add(1));
        self.waiting.set(true);
        tokio::select! {
            () = sleep(delay) => {}
            () = self.retry.notified() => {}
        }
        self.waiting.set(false);
    }

    fn become_state(&self, state: MachineState) {
        if *self.state.borrow() == state {
            return;
        }
        if *self.state.borrow() == MachineState::Online {
            self.seen_at.set(Some(now_ms()));
        }
        *self.state.borrow_mut() = state.clone();
        (self.options.on_state)(state);
    }
}
