//! A CDP connection: calls answered by id, events (of the browser or of an attached tab's session) to whoever listens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use tokio::task::spawn_local;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::base::json::{self, Json, Value, as_json};

/// The largest message taken: a screenshot Playwright asks for weighs tens of MB.
pub(super) const MAX_MESSAGE: usize = 64_000_000;
const CLOSED: &str = "browser closed";

pub(super) fn config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE))
}

type Listener = Rc<dyn Fn(&str, &Json, Option<&str>)>;
type Answer = oneshot::Sender<Result<Json, String>>;

#[derive(Default)]
struct State {
    calls: RefCell<HashMap<u64, Answer>>,
    events: RefCell<Option<Listener>>,
    closed: RefCell<Option<Box<dyn FnOnce()>>>,
    /// nothing answers any more
    over: Cell<bool>,
}

pub struct Cdp {
    /// None once closed
    out: RefCell<Option<mpsc::UnboundedSender<Message>>>,
    next: Cell<u64>,
    state: Rc<State>,
}

impl Cdp {
    pub async fn connect(url: &str, patience: Duration) -> Result<Self, String> {
        let connecting = tokio_tungstenite::connect_async_with_config(url, Some(config()), true);
        let connected = tokio::time::timeout(patience, connecting).await.map_err(|_| "the browser did not answer".to_owned())?;
        let (mut sink, mut source) = connected.map_err(|error| error.to_string())?.0.split();
        let (out, mut queued) = mpsc::unbounded_channel::<Message>();
        spawn_local(async move {
            while let Some(message) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    return;
                }
            }
            let _ = sink.close().await;
        });
        let state = Rc::new(State::default());
        let reading = state.clone();
        spawn_local(async move {
            while let Some(Ok(message)) = source.next().await {
                match message {
                    Message::Text(text) => reading.receive(&text),
                    // a close frame ends it: Chrome may take its time to hang up
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            reading.end();
        });
        Ok(Self { out: RefCell::new(Some(out)), next: Cell::new(0), state })
    }

    /// Every event from now on.
    pub fn listen(&self, events: impl Fn(&str, &Json, Option<&str>) + 'static) {
        self.state.events.replace(Some(Rc::new(events)));
    }

    /// Once, when the connection ends.
    pub fn on_close(&self, closed: impl FnOnce() + 'static) {
        self.state.closed.replace(Some(Box::new(closed)));
    }

    /// The call is on its way when this returns, whether or not its answer is waited for.
    pub fn send(&self, method: &str, params: serde_json::Value, session: Option<&str>) -> impl Future<Output = Result<Json, String>> + use<> {
        let id = self.next.get() + 1;
        self.next.set(id);
        let (answer, answered) = oneshot::channel();
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        let sent = !self.state.over.get() && self.out.borrow().as_ref().is_some_and(|out| out.send(Message::text(json::stringify(&message))).is_ok());
        if sent {
            self.state.calls.borrow_mut().insert(id, answer);
        }
        async move { answered.await.unwrap_or_else(|_| Err(CLOSED.to_owned())) }
    }

    /// Nothing more is sent. An answer already on its way still comes; the rest are "browser closed" once it has ended.
    pub fn close(&self) {
        self.out.take();
    }
}

impl State {
    fn receive(&self, text: &str) {
        let Some(message) = json::parse(text) else {
            return;
        };
        if let Some(id) = message["id"].as_u64() {
            let call = self.calls.borrow_mut().remove(&id);
            if let Some(call) = call {
                let answer = match message.get("error").filter(|error| error.is_object()) {
                    Some(error) => Err(json::as_string(&error["message"], "").to_owned()),
                    None => Ok(as_json(&message["result"]).clone()),
                };
                let _ = call.send(answer);
            }
            return;
        }
        let listener = self.events.borrow().clone();
        if let (Some(method), Some(listener)) = (message["method"].as_str(), listener) {
            listener(method, as_json(message.get("params").unwrap_or(&Value::Null)), message["sessionId"].as_str());
        }
    }

    fn end(&self) {
        self.over.set(true);
        // dropping what waits answers it "browser closed"
        self.calls.borrow_mut().clear();
        self.events.take();
        let closed = self.closed.take();
        if let Some(closed) = closed {
            closed();
        }
    }
}
