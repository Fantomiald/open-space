//! The connection to Apple (server/apns.ts, `http2Transport`): one HTTP/2 connection per host, opened on the first send
//! and kept, as Apple asks. A request that fails or times out ends its connection (one that died while the Mac slept
//! answers nothing): the next opens anew. One on which Apple says it leaves (GOAWAY) takes nothing new, and is left to
//! finish what it has. Straight to Apple, as Node's http2 goes: it takes no proxy from the
//! environment.

use std::{cell::RefCell, collections::HashMap, io, rc::Rc, time::Duration};

use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use tokio::{net::TcpStream, sync::OnceCell, task::AbortHandle, task::spawn_local};
use tokio_rustls::rustls::pki_types::ServerName;

use super::{
    Pipe,
    apns::{APNS_PRODUCTION, APNS_SANDBOX, ApnsAnswer, ApnsRequest, ApnsWire},
    tls,
};
use crate::base::{environment::Environment, json};

const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Apple's reason for a refusal is a few dozen bytes.
const MAX_ANSWER: usize = 4096;

type Open = dyn Fn(&'static str) -> LocalBoxFuture<'static, io::Result<Pipe>>;
type Sender = h2::client::SendRequest<Bytes>;

/// A connection to one host, once it is open: what sends on it, and the task that drives it.
type Connection = Rc<OnceCell<(Sender, AbortHandle)>>;

pub struct Http2 {
    open: Box<Open>,
    timeout: Duration,
    connections: RefCell<HashMap<&'static str, Connection>>,
}

/// Why a request got no answer; `leaving`: because Apple said it leaves the connection (GOAWAY).
struct Failed {
    why: String,
    leaving: bool,
}

fn failed(error: impl std::fmt::Display) -> Failed {
    Failed { why: error.to_string(), leaving: false }
}

fn refused(error: h2::Error) -> Failed {
    Failed { leaving: error.is_go_away() && error.is_remote(), ..failed(error) }
}

impl Http2 {
    /// Apple over the network. `environment`: the server's, for the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        let tls = tls(environment, &[b"h2"]);
        let open = move |host: &'static str| -> LocalBoxFuture<'static, io::Result<Pipe>> {
            let tls = tls.clone();
            Box::pin(async move {
                let name = ServerName::try_from(host).map_err(|_| io::Error::other("not a host name"))?;
                let stream = tls.connect(name, TcpStream::connect((host, 443)).await?).await?;
                Ok(Box::new(stream) as Pipe)
            })
        };
        Self::opening(open, SEND_TIMEOUT)
    }

    /// With another way to reach a host, and another patience: for the tests.
    pub fn opening(open: impl Fn(&'static str) -> LocalBoxFuture<'static, io::Result<Pipe>> + 'static, timeout: Duration) -> Self {
        Self { open: Box::new(open), timeout, connections: RefCell::default() }
    }

    /// The connection kept to `host`, or a new one. Those who ask while it opens share it.
    fn connection(&self, host: &'static str) -> Connection {
        let mut connections = self.connections.borrow_mut();
        let kept = connections.entry(host).or_default();
        // closed by Apple, or broken: what drove it is over
        if kept.get().is_some_and(|(_, task)| task.is_finished()) {
            *kept = Connection::default();
        }
        kept.clone()
    }

    /// No new request goes on this connection.
    fn forget(&self, host: &'static str, connection: &Connection) {
        let mut connections = self.connections.borrow_mut();
        if connections.get(host).is_some_and(|kept| Rc::ptr_eq(kept, connection)) {
            connections.remove(host);
        }
    }

    /// Ends this connection, and what still waits on it.
    fn drop_connection(&self, host: &'static str, connection: &Connection) {
        self.forget(host, connection);
        if let Some((_, task)) = connection.get() {
            task.abort();
        }
    }

    async fn exchange(&self, connection: &Connection, host: &'static str, request: &ApnsRequest) -> Result<ApnsAnswer, Failed> {
        let (sender, _) = connection
            .get_or_try_init(|| async {
                let pipe = (self.open)(host).await.map_err(failed)?;
                let (sender, driven) = h2::client::handshake(pipe).await.map_err(failed)?;
                let task = spawn_local(async {
                    // its error reaches the requests that wait on it
                    let _ = driven.await;
                });
                Ok::<_, Failed>((sender, task.abort_handle()))
            })
            .await?;
        let mut sender = sender.clone().ready().await.map_err(refused)?;
        let mut head = hyper::Request::post(format!("https://{host}{}", request.path)).header("content-type", "application/json");
        for (name, value) in &request.headers {
            head = head.header(*name, value);
        }
        // what the builder says of a request it refuses does not quote it, so never a token
        let head = head.body(()).map_err(failed)?;
        let (answer, mut stream) = sender.send_request(head, false).map_err(refused)?;
        stream.send_data(Bytes::from(request.body.clone()), true).map_err(refused)?;
        let answer = answer.await.map_err(refused)?;
        let status = answer.status().as_u16();
        let mut body = answer.into_body();
        let mut said = Vec::new();
        while let Some(chunk) = body.data().await {
            let chunk = chunk.map_err(refused)?;
            let _ = body.flow_control().release_capacity(chunk.len());
            if said.len() < MAX_ANSWER {
                said.extend_from_slice(&chunk);
            }
        }
        let reason = json::parse(&String::from_utf8_lossy(&said)).and_then(|answer| answer.get("reason")?.as_str().map(str::to_owned));
        Ok(ApnsAnswer { status, reason })
    }
}

impl ApnsWire for Http2 {
    fn send(&self, host: &'static str, request: ApnsRequest) -> LocalBoxFuture<'_, Result<ApnsAnswer, String>> {
        Box::pin(async move {
            if host != APNS_PRODUCTION && host != APNS_SANDBOX {
                return Err("not an APNs host".to_owned());
            }
            let mut connection = self.connection(host);
            let exchanged = async {
                let mut again = true;
                loop {
                    match self.exchange(&connection, host, &request).await {
                        // what is in flight there goes on; this request, which Apple did not take, goes once on a new one
                        Err(Failed { leaving: true, .. }) if again => {
                            again = false;
                            self.forget(host, &connection);
                            connection = self.connection(host);
                        }
                        answered => return answered.map_err(|failed| failed.why),
                    }
                }
            };
            let answered = tokio::time::timeout(self.timeout, exchanged).await.unwrap_or_else(|_| Err("timeout".to_owned()));
            if answered.is_err() {
                self.drop_connection(host, &connection);
            }
            answered
        })
    }
}
