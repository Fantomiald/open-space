//! The connection to the push services (`fetch` in server/src/devices/push/): one HTTPS POST on a connection of its own, to the
//! allowlist and nowhere else, no redirect followed, through the proxy Node would take (NODE_USE_ENV_PROXY).

use std::{io, pin::pin};

use base64::{Engine, engine::general_purpose::STANDARD};
use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Full};
use hyper::{client::conn::http1, header};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::{TlsConnector, rustls::pki_types::ServerName};
use url::{Position, Url};

use super::{
    Pipe, tls,
    web::{PushWire, WebAnswer, WebRequest, push_endpoint},
};
use crate::base::{environment::Environment, net};

const PORT: u16 = 443;
/// What is read of a refusal's reason.
const MAX_ANSWER: usize = 2000;

/// The proxy to reach `host` through, as Node's `NODE_USE_ENV_PROXY` picks it; None to go straight there.
pub(super) fn proxy_of(environment: &Environment, host: &str) -> Option<String> {
    let value = |name: &str| environment.get(&name.to_lowercase()).or_else(|| environment.get(name)).filter(|value| !value.is_empty());
    if environment.get("NODE_USE_ENV_PROXY").map(String::as_str) != Some("1") {
        return None;
    }
    let around = value("NO_PROXY").is_some_and(|list| list.split([',', ' ']).any(|entry| goes_around(entry, host)));
    // as `fetch` of Node: without one for https, the one of http
    (!around).then(|| value("HTTPS_PROXY").or_else(|| value("HTTP_PROXY")).cloned()).flatten()
}

/// Whether an entry of NO_PROXY covers `host`: `*`, its name or a domain above it, on its port when one is given.
fn goes_around(entry: &str, host: &str) -> bool {
    if entry == "*" {
        return true;
    }
    let (name, port) = entry.rsplit_once(':').and_then(|(name, port)| Some((name, Some(port.parse::<u16>().ok()?)))).unwrap_or((entry, None));
    let name = name.trim_start_matches('*').trim_start_matches('.').to_ascii_lowercase();
    port.is_none_or(|port| port == PORT) && (host == name || host.ends_with(&format!(".{name}")))
}

/// A user name or a password of the proxy's address, its `%xx` read.
fn decoded(part: &str) -> String {
    let form = format!("k={}", part.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(form.as_bytes()).next().map(|(_, value)| value.into_owned()).unwrap_or_default()
}

/// The push services over the network.
pub struct Https {
    tls: TlsConnector,
    environment: Environment,
}

impl Https {
    /// `environment`: the server's, for the proxy and the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        Self { tls: tls(environment, &[]), environment: environment.clone() }
    }

    pub(crate) async fn secure(&self, host: &str, pipe: Pipe) -> io::Result<Pipe> {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| io::Error::other("not a host name"))?;
        Ok(Box::new(self.tls.connect(name, pipe).await?))
    }

    /// A stream to `host`, TLS not begun: straight, or a tunnel the proxy opens.
    pub(crate) async fn reach(&self, host: &str, port: u16) -> io::Result<Pipe> {
        let Some(proxy) = proxy_of(&self.environment, host) else {
            return Ok(Box::new(net::connect(host, port).await?));
        };
        // never around a proxy that was asked for, even one that cannot be read
        let unreadable = || io::Error::other("the address of the proxy (HTTPS_PROXY or HTTP_PROXY) is not an http or https one");
        let url = Url::parse(&proxy).ok().filter(|url| matches!(url.scheme(), "http" | "https")).ok_or_else(unreadable)?;
        let proxy_host = url.host_str().ok_or_else(unreadable)?.trim_matches(['[', ']']);
        let proxy_port = url.port_or_known_default().ok_or_else(unreadable)?;
        let mut pipe: Pipe = Box::new(net::connect(proxy_host, proxy_port).await?);
        if url.scheme() == "https" {
            pipe = self.secure(proxy_host, pipe).await?;
        }
        let mut ask = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
        if !url.username().is_empty() || url.password().is_some() {
            let credentials = format!("{}:{}", decoded(url.username()), decoded(url.password().unwrap_or_default()));
            ask += &format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode(credentials));
        }
        ask += "\r\n";
        pipe.write_all(ask.as_bytes()).await?;
        pipe.flush().await?;
        // byte by byte: what follows the head belongs to TLS
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 8192 {
                return Err(io::Error::other("the proxy answered too long a head"));
            }
            head.push(pipe.read_u8().await?);
        }
        let status = String::from_utf8_lossy(&head);
        let status = status.lines().next().unwrap_or_default();
        if status.split(' ').nth(1) != Some("200") {
            return Err(io::Error::other(format!("the proxy refused: {status}")));
        }
        Ok(pipe)
    }

    /// The connection is closed with the call: one given up (`send_push` waits 10 s) leaves nothing behind.
    async fn exchange(&self, message: WebRequest) -> Result<WebAnswer, String> {
        let url = push_endpoint(message.url.as_str()).ok_or_else(|| "not a push service".to_owned())?;
        let host = url.host_str().unwrap_or_default().to_owned();
        let mut builder = hyper::Request::post(&url[Position::BeforePath..Position::AfterQuery]).header(header::HOST, &host);
        for (name, value) in &message.headers {
            builder = builder.header(*name, value);
        }
        // what hyper says of a request it refuses does not quote it
        let request = builder.body(Full::new(Bytes::from(message.body))).map_err(|error| error.to_string())?;
        let cannot = |error: io::Error| format!("cannot reach {host}: {error}");
        let pipe = self.reach(&host, PORT).await.map_err(cannot)?;
        let pipe = self.secure(&host, pipe).await.map_err(cannot)?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(pipe)).await.map_err(|error| error.to_string())?;
        let answered = async {
            let response = sender.send_request(request).await.map_err(|error| error.to_string())?;
            let status = response.status().as_u16();
            let mut said = Vec::new();
            // only a 403 is read for why
            if status == 403 {
                let mut body = response.into_body();
                while said.len() < MAX_ANSWER {
                    let Some(Ok(frame)) = body.frame().await else { break };
                    said.extend_from_slice(frame.data_ref().map_or(&[], |data| data));
                }
            }
            Ok::<_, String>(WebAnswer { status, body: String::from_utf8_lossy(&said).into_owned() })
        };
        // the connection is driven here, not on a task of its own, so that it ends with this call
        let mut answered = pin!(answered);
        let mut connection = pin!(connection);
        let mut closed = false;
        loop {
            tokio::select! {
                biased;
                answer = &mut answered => return answer,
                _ = &mut connection, if !closed => closed = true,
            }
        }
    }
}

impl PushWire for Https {
    fn post(&self, request: WebRequest) -> LocalBoxFuture<'_, Result<WebAnswer, String>> {
        Box::pin(self.exchange(request))
    }
}
