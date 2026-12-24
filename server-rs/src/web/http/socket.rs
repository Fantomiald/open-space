//! A WebSocket of the page, kept alive and never let to pile up.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::web::security::Principal;

/// Each round a ping is sent; a client that answered none since the last one is gone.
const PING_INTERVAL: Duration = Duration::from_secs(25);
/// A client that does not read (a frozen tab) must not make the server pile up what it sends.
const MAX_BUFFERED_BYTES: usize = 8_000_000;

#[derive(Default)]
struct State {
    /// bytes of what was not asked for, queued and not yet written
    buffered: Cell<usize>,
    closed: Cell<bool>,
    cut: Notify,
}

/// What is sent to one WebSocket. Once it is gone, sending does nothing.
#[derive(Clone)]
pub struct Client {
    /// each message with what it weighs on `State::buffered`
    queue: mpsc::UnboundedSender<(Message, usize)>,
    state: Rc<State>,
}

impl Client {
    /// Queues what nobody asked for (news, a terminal's output); a client with more than 8 MB of it still to read is cut
    /// off instead.
    pub fn send(&self, text: String) {
        if !self.is_open() {
            return;
        }
        if self.state.buffered.get() > MAX_BUFFERED_BYTES {
            self.terminate();
            return;
        }
        let weight = text.len();
        self.queue_up(Message::text(text), weight);
    }

    /// Queues the answer to what the client asked, which does not count: a page that asks for several long threads at once
    /// must get them while news goes on, or it would come back and ask again for ever.
    pub fn answer(&self, text: String) {
        if self.is_open() {
            self.queue_up(Message::text(text), 0);
        }
    }

    fn queue_up(&self, message: Message, weight: usize) {
        self.state.buffered.set(self.state.buffered.get() + weight);
        let _ = self.queue.send((message, weight));
    }

    /// Says goodbye, once what is queued is written.
    pub fn close(&self) {
        if self.is_open() {
            self.queue_up(Message::Close(None), 0);
        }
    }

    /// Cuts the connection now, what is queued lost.
    pub fn terminate(&self) {
        self.state.closed.set(true);
        self.state.cut.notify_one();
    }

    pub fn is_open(&self) -> bool {
        !self.state.closed.get()
    }
}

/// A WebSocket let in, handed to whoever answers it.
pub struct Connection {
    pub client: Client,
    /// what it sends, ended once it is gone
    pub incoming: mpsc::UnboundedReceiver<String>,
    pub caller: Principal,
    /// where it comes from, for Settings > Devices
    pub address: String,
}

/// Runs a WebSocket until either side ends it: what it sends comes out of the receiver. Called in a `LocalSet`.
pub fn open<S>(socket: WebSocketStream<S>) -> (Client, mpsc::UnboundedReceiver<String>)
where
    S: AsyncRead + AsyncWrite + Unpin + 'static,
{
    let (queue, mut queued) = mpsc::unbounded_channel::<(Message, usize)>();
    let (received, incoming) = mpsc::unbounded_channel();
    let client = Client { queue, state: Rc::default() };
    let kept = client.clone();
    tokio::task::spawn_local(async move {
        let (mut sink, mut source) = socket.split();
        let alive = Cell::new(true);
        let reading = async {
            while let Some(Ok(message)) = source.next().await {
                let text = match message {
                    Message::Text(text) => text.to_string(),
                    Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                    Message::Pong(_) => {
                        alive.set(true);
                        continue;
                    }
                    _ => continue,
                };
                let _ = received.send(text);
            }
        };
        let writing = async {
            while let Some((message, weight)) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    break;
                }
                kept.state.buffered.set(kept.state.buffered.get() - weight);
            }
        };
        let beating = async {
            let mut rounds = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
            rounds.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                rounds.tick().await;
                if !alive.replace(false) {
                    return;
                }
                kept.queue_up(Message::Ping(Bytes::new()), 0);
            }
        };
        tokio::select! {
            () = reading => {}
            // the writer ends on its own only when the socket refuses more: the reader still has to see the goodbye
            () = async { writing.await; std::future::pending::<()>().await } => {}
            () = beating => {}
            () = kept.state.cut.notified() => {}
        }
        kept.state.closed.set(true);
    });
    (client, incoming)
}
