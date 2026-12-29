//! What carries a call to Discord or Slack: HTTPS, and the socket each opens for what comes in. Behind a trait so that a
//! test sends nothing out. Where a call may go is checked by who makes it ([`is_on`]); no redirect is followed.

use std::{cell::Cell, rc::Rc, time::Duration};

use bytes::Bytes;
use futures_util::{SinkExt, StreamExt, future::LocalBoxFuture};
use serde_json::Value;
use tokio::{
    sync::mpsc,
    task::spawn_local,
    time::{Instant, sleep, timeout},
};
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{
        Message,
        protocol::{CloseFrame, WebSocketConfig},
    },
};
use url::Url;

use super::chat::ChatError;
use crate::{
    base::{environment::Environment, json, net},
    devices::push::https::Https,
    tools::http::Web,
};

const CALL: Duration = Duration::from_secs(30);
const UPLOAD: Duration = Duration::from_secs(120);
const HANDSHAKE: Duration = Duration::from_secs(15);
const PING: Duration = Duration::from_secs(30);
/// Longer without a byte, the connection is dead: a Mac that slept is told nothing.
const SILENT: Duration = Duration::from_secs(75);
const CLOSING: Duration = Duration::from_secs(2);
const MAX_FRAME: usize = 8 * 1024 * 1024;
/// What a bot can download.
pub const MAX_DOWNLOAD: usize = 20 * 1024 * 1024;
/// Closes a socket without ending what Discord calls its session.
const LEAVING: u16 = 4000;

/// Whether an address is on `domain` or under it, with this scheme and its usual port.
pub fn is_on(address: &str, scheme: &str, domain: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        let host = url.host_str().unwrap_or_default();
        url.scheme() == scheme && url.port().is_none() && (host == domain || host.strip_suffix(domain).is_some_and(|under| under.ends_with('.')))
    })
}

/// The wait before the next try, longer after each failure: a minute at most.
pub fn before_retry(failures: u32) -> Duration {
    Duration::from_secs((1 << failures.min(6)).min(60))
}

// no Debug: the address and the headers hold keys
#[derive(Clone, Default)]
pub struct Call {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Default)]
pub struct Reply {
    pub status: u16,
    /// the `Retry-After` header, in seconds
    pub retry_after: Option<f64>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json(&self) -> Value {
        std::str::from_utf8(&self.body).ok().and_then(json::parse).unwrap_or_default()
    }
}

/// A socket open; dropped, it is closed.
pub struct Socket {
    heard: mpsc::UnboundedReceiver<Value>,
    say: mpsc::UnboundedSender<Value>,
    code: Rc<Cell<u16>>,
}

/// The other end of a [`Socket`].
pub struct Line {
    pub tell: mpsc::UnboundedSender<Value>,
    pub said: mpsc::UnboundedReceiver<Value>,
    pub code: Rc<Cell<u16>>,
}

impl Socket {
    pub fn pair() -> (Self, Line) {
        let (tell, heard) = mpsc::unbounded_channel();
        let (say, said) = mpsc::unbounded_channel();
        let code = Rc::new(Cell::new(0));
        (Self { heard, say, code: code.clone() }, Line { tell, said, code })
    }

    /// The next JSON object said to it; the code it was closed with once it is, 0 without one.
    pub async fn next(&mut self) -> Result<Value, u16> {
        self.heard.recv().await.ok_or_else(|| self.code.get())
    }

    pub fn send(&self, message: Value) {
        let _ = self.say.send(message);
    }
}

pub trait Outside {
    /// The answer, or a [`ChatError`] of code 0 when there is none.
    fn call(&self, call: Call) -> LocalBoxFuture<'_, Result<Reply, ChatError>>;
    fn open(&self, url: String) -> LocalBoxFuture<'_, Option<Socket>>;
}

/// Discord and Slack over the network.
pub struct Network {
    web: Web,
    https: Https,
}

impl Network {
    /// `environment`: the server's, for the proxy and the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        Self { web: Web::new(environment), https: Https::new(environment) }
    }

    async fn exchange(&self, call: Call) -> Result<Reply, ChatError> {
        // what failed is not quoted: an address may hold a key
        let host = Url::parse(&call.url).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
        let limit = if call.body.len() > 64 * 1024 { UPLOAD } else { CALL };
        let headers: Vec<(&str, &str)> = call.headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let answered = async {
            let answer = self.web.send(call.method, &call.url, &headers, call.body).await.map_err(|_| ChatError::new(0, format!("cannot reach {host}")))?;
            let (status, retry_after) = (answer.status, answer.header("retry-after").parse().ok());
            let body = answer.read(MAX_DOWNLOAD).await.ok_or_else(ChatError::too_large)?;
            Ok(Reply { status, retry_after, body })
        };
        timeout(limit, answered).await.map_err(|_| ChatError::new(0, format!("no answer from {host} in time")))?
    }

    async fn dial(&self, url: String) -> Option<Socket> {
        let address = Url::parse(&url).ok()?;
        let host = address.host_str()?.to_owned();
        let port = address.port_or_known_default()?;
        let config = WebSocketConfig::default().max_message_size(Some(MAX_FRAME)).max_frame_size(Some(MAX_FRAME));
        let opening = async {
            let pipe = match address.scheme() {
                "wss" => self.https.secure(&host, self.https.reach(&host, port).await.ok()?).await.ok()?,
                _ => Box::new(net::connect(&host, port).await.ok()?),
            };
            client_async_with_config(url, pipe, Some(config)).await.ok()
        };
        let (stream, _) = timeout(HANDSHAKE, opening).await.ok()??;
        let (socket, mut line) = Socket::pair();
        spawn_local(async move {
            let (mut out, mut source) = stream.split();
            let mut heard_at = Instant::now();
            let mut ping_at = heard_at + PING;
            loop {
                tokio::select! {
                    message = source.next() => {
                        heard_at = Instant::now();
                        let said = match message {
                            Some(Ok(Message::Text(text))) => json::parse(&text),
                            Some(Ok(Message::Close(frame))) => {
                                line.code.set(frame.map_or(0, |frame| frame.code.into()));
                                return;
                            }
                            Some(Ok(_)) => None,
                            Some(Err(_)) | None => return,
                        };
                        if let Some(said) = said.filter(Value::is_object) {
                            // nobody hears it any more: the queue below ends
                            let _ = line.tell.send(said);
                        }
                    }
                    said = line.said.recv() => {
                        let Some(said) = said else {
                            let leaving = CloseFrame { code: LEAVING.into(), reason: "".into() };
                            let _ = timeout(CLOSING, out.send(Message::Close(Some(leaving)))).await;
                            return;
                        };
                        if out.send(Message::text(json::stringify(&said))).await.is_err() {
                            return;
                        }
                    }
                    () = sleep(ping_at.saturating_duration_since(Instant::now())) => {
                        if heard_at.elapsed() > SILENT || out.send(Message::Ping(Bytes::new())).await.is_err() {
                            return;
                        }
                        ping_at = Instant::now() + PING;
                    }
                }
            }
        });
        Some(socket)
    }
}

impl Outside for Network {
    fn call(&self, call: Call) -> LocalBoxFuture<'_, Result<Reply, ChatError>> {
        Box::pin(self.exchange(call))
    }

    fn open(&self, url: String) -> LocalBoxFuture<'_, Option<Socket>> {
        Box::pin(self.dial(url))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;
    use crate::messengers::bots::talk::fake::local;

    #[test]
    fn keeps_to_the_hosts_of_the_app() {
        for on in ["wss://discord.gg", "wss://gateway-us-east1-b.discord.gg/?v=10", "wss://discord.gg:443/"] {
            assert!(is_on(on, "wss", "discord.gg"), "{on}");
        }
        for off in [
            "ws://discord.gg",
            "wss://discord.gg:8443",
            "wss://evildiscord.gg",
            "wss://discord.gg.evil.com",
            "wss://evil.com/discord.gg",
            "wss://discord.gg@evil.com",
            "discord.gg",
            "",
        ] {
            assert!(!is_on(off, "wss", "discord.gg"), "{off}");
        }
    }

    #[test]
    fn waits_longer_after_each_failure() {
        assert_eq!([1, 2, 3, 5, 6, 90].map(|failures| before_retry(failures).as_secs()), [2, 4, 8, 32, 60, 60]);
    }

    /// what is said both ways, the code it is closed with, and that dropping it closes it
    #[tokio::test]
    async fn speaks_over_a_real_socket() {
        local(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}/", listener.local_addr().unwrap());
            let network = Network::new(&Environment::new());
            let server = async {
                let mut heard = Vec::new();
                for code in [Some(4004), None] {
                    let mut socket = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0).await.unwrap();
                    socket.send(Message::text("not json")).await.unwrap();
                    socket.send(Message::text(r#"{"op":10}"#)).await.unwrap();
                    heard.push(socket.next().await.unwrap().unwrap());
                    match code {
                        Some(code) => socket.send(Message::Close(Some(CloseFrame { code: u16::into(code), reason: "".into() }))).await.unwrap(),
                        None => heard.push(socket.next().await.unwrap().unwrap()),
                    }
                }
                heard
            };
            let client = async {
                let mut socket = network.open(url.clone()).await.unwrap();
                assert_eq!(socket.next().await, Ok(json!({ "op": 10 })));
                socket.send(json!({ "op": 2 }));
                assert_eq!(socket.next().await, Err(4004));
                let mut socket = network.open(url.clone()).await.unwrap();
                socket.next().await.unwrap();
                socket.send(json!({ "op": 6 }));
            };
            let (heard, ()) = tokio::join!(server, client);
            let closed = Message::Close(Some(CloseFrame { code: LEAVING.into(), reason: "".into() }));
            assert_eq!(heard, [Message::text(r#"{"op":2}"#), Message::text(r#"{"op":6}"#), closed]);
        })
        .await;
    }
}
