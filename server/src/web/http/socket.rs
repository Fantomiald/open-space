//! A WebSocket of the page, kept alive and never let to pile up.

use std::cell::Cell;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use shared::types::{Num, OwnMessage};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::web::security::Principal;

const PING_INTERVAL: Duration = Duration::from_secs(25);
/// A client this long without a sign of life is gone, plus the time a slow link takes for what was sent to it since.
const SILENCE: Duration = Duration::from_secs(50);
const SLOW_LINK_BYTES_A_SECOND: u64 = 10_000;
const LONGEST_SILENCE: Duration = Duration::from_secs(5 * 60);
/// A message over this is announced to the page (`coming`), which hears nothing until the whole of it is there.
const ANNOUNCED_BYTES: usize = 50_000;
/// A client that does not read (a frozen tab) must not make the server pile up what it sends.
const MAX_BUFFERED_BYTES: usize = 8_000_000;
/// The same for the answers, which a client asks for: several long threads at once stay under it, a client that asks
/// again and again without reading does not.
const MAX_ANSWERING_BYTES: usize = 128_000_000;

#[derive(Default)]
struct State {
    /// bytes of what was not asked for, queued and not yet written
    buffered: Cell<usize>,
    /// bytes of answers queued and not yet written
    answering: Cell<usize>,
    closed: Cell<bool>,
    /// closed by `terminate`, not by either end saying goodbye
    was_cut: Cell<bool>,
    cut: Notify,
}

impl State {
    fn queued(&self, answer: bool) -> &Cell<usize> {
        if answer { &self.answering } else { &self.buffered }
    }
}

/// The last sign of life of a client: a byte read from it, or its link taking bytes while a ping waits behind them.
struct Life {
    seen_at: Cell<Instant>,
    /// when it was first asked for one since
    asked_at: Cell<Option<Instant>>,
    sent_since: Cell<u64>,
    ping_waits: Cell<bool>,
}

impl Life {
    fn seen(&self) {
        self.seen_at.set(Instant::now());
        self.asked_at.set(None);
        self.sent_since.set(0);
    }

    fn is_over(&self) -> bool {
        let allowed = SILENCE + Duration::from_secs(self.sent_since.get() / SLOW_LINK_BYTES_A_SECOND);
        let asked = self.asked_at.get().is_some_and(|at| at.elapsed() >= PING_INTERVAL);
        asked && self.seen_at.get().elapsed() >= allowed.min(LONGEST_SILENCE)
    }
}

/// The connection under a WebSocket, which sees a long message go by piece by piece.
pub struct Metered<S> {
    inner: S,
    life: Rc<Life>,
}

impl<S> Metered<S> {
    pub fn new(inner: S) -> Self {
        Self { inner, life: Rc::new(Life { seen_at: Cell::new(Instant::now()), asked_at: Cell::default(), sent_since: Cell::new(0), ping_waits: Cell::new(false) }) }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Metered<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buffer: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        ready!(Pin::new(&mut self.inner).poll_read(cx, buffer))?;
        if buffer.filled().len() > before {
            self.life.seen();
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Metered<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.inner).poll_write(cx, bytes))?;
        if self.life.ping_waits.get() {
            self.life.seen_at.set(Instant::now());
        }
        self.life.sent_since.set(self.life.sent_since.get() + written as u64);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// What is sent to one WebSocket. Once it is gone, sending does nothing.
#[derive(Clone)]
pub struct Client {
    /// each message, and whether it answers what the client asked
    queue: mpsc::UnboundedSender<(Message, bool)>,
    state: Rc<State>,
}

impl Client {
    /// Queues what nobody asked for (news, a terminal's output); a client with more than 8 MB of it still to read is cut
    /// off instead.
    pub fn send(&self, text: String) {
        self.queue_within(text, false, MAX_BUFFERED_BYTES);
    }

    /// Queues the answer to what the client asked, which does not count with the news: a page that asks for several long
    /// threads at once must get them while news goes on, or it would come back and ask again for ever. Answers have their
    /// own limit, of 128 MB still to read.
    pub fn answer(&self, text: String) {
        self.queue_within(text, true, MAX_ANSWERING_BYTES);
    }

    fn queue_within(&self, text: String, answer: bool, limit: usize) {
        if !self.is_open() {
            return;
        }
        if self.state.queued(answer).get() > limit {
            self.terminate();
            return;
        }
        self.queue_up(Message::text(text), answer);
    }

    fn queue_up(&self, message: Message, answer: bool) {
        let queued = self.state.queued(answer);
        queued.set(queued.get() + message.len());
        let _ = self.queue.send((message, answer));
    }

    /// Says goodbye, once what is queued is written.
    pub fn close(&self) {
        if self.is_open() {
            self.queue_up(Message::Close(None), false);
        }
    }

    /// Cuts the connection now, what is queued lost.
    pub fn terminate(&self) {
        self.state.closed.set(true);
        self.state.was_cut.set(true);
        self.state.cut.notify_one();
    }

    /// Whether the server cut it off: what it had already sent is then not heard, as Node's `ws` does after `terminate`.
    pub fn was_cut(&self) -> bool {
        self.state.was_cut.get()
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

fn coming(size: usize) -> Message {
    let coming = OwnMessage::Coming { bytes: Num(size as f64) };
    Message::text(serde_json::to_string(&coming).expect("a message is JSON"))
}

/// Runs a WebSocket until either side ends it: what it sends comes out of the receiver. Called in a `LocalSet`.
pub fn open<S>(socket: WebSocketStream<Metered<S>>) -> (Client, mpsc::UnboundedReceiver<String>)
where
    S: AsyncRead + AsyncWrite + Unpin + 'static,
{
    let (queue, mut queued) = mpsc::unbounded_channel::<(Message, bool)>();
    let (received, incoming) = mpsc::unbounded_channel();
    let client = Client { queue, state: Rc::default() };
    let kept = client.clone();
    tokio::task::spawn_local(async move {
        let life = socket.get_ref().life.clone();
        let (mut sink, mut source) = socket.split();
        let reading = async {
            while let Some(Ok(message)) = source.next().await {
                let text = match message {
                    Message::Text(text) => text.to_string(),
                    Message::Binary(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                    _ => continue,
                };
                let _ = received.send(text);
            }
        };
        let writing = async {
            while let Some((message, answer)) = queued.recv().await {
                let size = message.len();
                if message.is_ping() {
                    life.ping_waits.set(false);
                }
                if size > ANNOUNCED_BYTES && sink.feed(coming(size)).await.is_err() {
                    break;
                }
                if sink.send(message).await.is_err() {
                    break;
                }
                let waiting = kept.state.queued(answer);
                waiting.set(waiting.get() - size);
            }
        };
        let beating = async {
            let mut rounds = tokio::time::interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
            rounds.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                rounds.tick().await;
                if life.is_over() {
                    return;
                }
                life.asked_at.set(life.asked_at.get().or(Some(Instant::now())));
                if !life.ping_waits.replace(true) {
                    kept.queue_up(Message::Ping(Bytes::new()), false);
                }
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
