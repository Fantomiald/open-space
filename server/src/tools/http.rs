//! One request to a tool, or to who signs its users in: HTTP/1.1 on a connection of its own, no redirect followed,
//! through the proxy Node would take, the answer's body read as it comes. Dropping the call or the body closes it.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::{Frame, Incoming, SizeHint};
use hyper::client::conn::http1;
use hyper::header::{HOST, HeaderMap};
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio::task::{AbortHandle, spawn_local};
use url::{Position, Url};

use crate::base::environment::Environment;
use crate::devices::push::https::Https;

/// The request did not reach the server, or it did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreachable;

/// The connection of one answer: it ends when its body is dropped.
struct Connection(AbortHandle);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub struct Body {
    incoming: Incoming,
    _connection: Connection,
}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        Pin::new(&mut self.incoming).poll_frame(context).map(|frame| frame.map(|frame| frame.map_err(io::Error::other)))
    }

    fn is_end_stream(&self) -> bool {
        self.incoming.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.incoming.size_hint()
    }
}

pub struct Answer {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Body,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// A header as text, "" without it.
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default()
    }

    /// The whole body; None when it is longer than `max` or cut short.
    pub async fn read(mut self, max: usize) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        while let Some(frame) = self.body.frame().await {
            let frame = frame.ok()?;
            let Some(data) = frame.data_ref() else { continue };
            if data.len() > max - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(data);
        }
        Some(bytes)
    }
}

pub struct Web(Https);

impl Web {
    /// `environment`: the server's, for the proxy and the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        Self(Https::new(environment))
    }

    pub async fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<Answer, Unreachable> {
        self.exchange(method, url, headers, body).await.ok_or(Unreachable)
    }

    /// Why it failed is not kept: what an error says may hold the address, and with it a key.
    // ponytail: a handshake for each call; keep connections when it is felt
    async fn exchange(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Option<Answer> {
        let url = Url::parse(url).ok()?;
        let secure = match url.scheme() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let host = url.host_str()?.trim_matches(['[', ']']).to_owned();
        let port = url.port_or_known_default()?;
        let mut request =
            hyper::Request::builder().method(method).uri(&url[Position::BeforePath..Position::AfterQuery]).header(HOST, &url[Position::BeforeHost..Position::AfterPort]);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Full::new(Bytes::from(body))).ok()?;
        // a proxy is for what leaves this computer: http goes straight, it is only ever signed in to on this computer
        let pipe = match secure {
            true => self.0.secure(&host, self.0.reach(&host, port).await.ok()?).await.ok()?,
            false => Box::new(TcpStream::connect((host.as_str(), port)).await.ok()?),
        };
        let (mut sender, connection) = http1::handshake(TokioIo::new(pipe)).await.ok()?;
        let connection = Connection(spawn_local(connection).abort_handle());
        let response = sender.send_request(request).await.ok()?;
        let (parts, incoming) = response.into_parts();
        Some(Answer { status: parts.status.as_u16(), headers: parts.headers, body: Body { incoming, _connection: connection } })
    }
}
