//! A Playwright connected to a Chrome through Snowkite, which sees each of its commands on the way.

use std::time::Duration;

use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{Message, Utf8Bytes};

use super::cdp;
use crate::base::json::{self, Json};

/// A frozen Chrome, or a peer that no longer reads, is not waited for longer.
const PATIENCE: Duration = Duration::from_secs(15);

/// A message passed on: as it came, or another in its place.
pub enum Forward {
    AsIs,
    Instead(Json),
}

/// What becomes of a message of Playwright.
#[derive(Default)]
pub struct FromClient {
    pub upstream: Option<Forward>,
    /// an answer of the filter itself
    pub client: Option<Json>,
    pub close: bool,
}

/// What becomes of a message of Chrome, and the calls of the filter's own.
#[derive(Default)]
pub struct FromUpstream {
    pub client: Option<Forward>,
    pub upstream: Vec<Json>,
}

/// What a relay does with each message: the shared browser's filter. A browser of one owner has none.
pub trait CdpFilter {
    fn on_client(&mut self, message: &Json) -> FromClient;
    fn on_upstream(&mut self, message: &Json) -> FromUpstream;
}

fn parsed(text: &str) -> Option<Json> {
    json::parse(text).map(|value| json::as_json(&value).clone())
}

fn written(message: &Json) -> Message {
    Message::text(json::stringify(message))
}

/// Writes what is queued until the queue is dropped, then closes.
async fn write<S: AsyncRead + AsyncWrite + Unpin>(mut sink: SplitSink<WebSocketStream<S>, Message>, mut queued: mpsc::UnboundedReceiver<Message>) {
    while let Some(message) = queued.recv().await {
        if sink.send(message).await.is_err() {
            return;
        }
    }
    let _ = sink.close().await;
}

/// `client`, Playwright's WebSocket on Snowkite's server, relayed to `upstream_url` until either side closes, which closes
/// the other: a Playwright whose browser went away connects again at its next call. `on_command` sees what reaches Chrome.
pub async fn relay<S>(client: WebSocketStream<S>, upstream_url: &str, filter: Option<Box<dyn CdpFilter>>, on_command: impl Fn(&Json))
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (client_sink, mut from_client) = client.split();
    let (to_client, client_queue) = mpsc::unbounded_channel();
    let connecting = tokio_tungstenite::connect_async_with_config(upstream_url, Some(cdp::config()), true);
    let Ok(Ok((upstream, _))) = tokio::time::timeout(PATIENCE, connecting).await else {
        drop(to_client);
        let _ = tokio::time::timeout(PATIENCE, write(client_sink, client_queue)).await;
        return;
    };
    let (upstream_sink, mut from_upstream) = upstream.split();
    let (to_upstream, upstream_queue) = mpsc::unbounded_channel();
    let filter = std::cell::RefCell::new(filter);
    let reading = async {
        let commands = async {
            // a close frame ends it: the peer may take its time to hang up
            while let Some(Ok(message)) = from_client.next().await.filter(|next| !matches!(next, Ok(Message::Close(_)))) {
                let Ok(text) = text_of(message) else { continue };
                let Some(command) = parsed(&text) else { continue };
                let result = match filter.borrow_mut().as_mut() {
                    Some(filter) => filter.on_client(&command),
                    None => FromClient { upstream: Some(Forward::AsIs), ..FromClient::default() },
                };
                match result.upstream {
                    Some(Forward::AsIs) => {
                        on_command(&command);
                        let _ = to_upstream.send(Message::Text(text));
                    }
                    Some(Forward::Instead(other)) => {
                        on_command(&other);
                        let _ = to_upstream.send(written(&other));
                    }
                    None => {}
                }
                if let Some(answer) = result.client {
                    let _ = to_client.send(written(&answer));
                }
                if result.close {
                    break;
                }
            }
        };
        let answers = async {
            while let Some(Ok(message)) = from_upstream.next().await.filter(|next| !matches!(next, Ok(Message::Close(_)))) {
                let Ok(text) = text_of(message) else { continue };
                let result = match filter.borrow_mut().as_mut() {
                    Some(filter) => {
                        let Some(answer) = parsed(&text) else { continue };
                        filter.on_upstream(&answer)
                    }
                    None => FromUpstream { client: Some(Forward::AsIs), upstream: Vec::new() },
                };
                for call in &result.upstream {
                    let _ = to_upstream.send(written(call));
                }
                match result.client {
                    Some(Forward::AsIs) => drop(to_client.send(Message::Text(text))),
                    Some(Forward::Instead(other)) => drop(to_client.send(written(&other))),
                    None => {}
                }
            }
        };
        tokio::select! {
            () = commands => {}
            () = answers => {}
        }
        // the queues go with the readers: each writer sends what is left, then closes its side
        drop((to_client, to_upstream));
    };
    let writing = async { futures_util::join!(write(client_sink, client_queue), write(upstream_sink, upstream_queue)) };
    tokio::pin!(writing);
    tokio::select! {
        () = reading => {}
        _ = &mut writing => return,
    }
    let _ = tokio::time::timeout(PATIENCE, writing).await;
}

/// The text of a message that carries data (CDP's are JSON), else nothing to pass on.
fn text_of(message: Message) -> Result<Utf8Bytes, ()> {
    match message {
        Message::Text(text) => Ok(text),
        Message::Binary(bytes) => Utf8Bytes::try_from(bytes).map_err(drop),
        _ => Err(()),
    }
}
