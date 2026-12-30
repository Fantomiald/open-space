//! The server driven from outside, over real connections, with fakes behind its addresses.

mod agents;
mod app;
mod panics;
mod phone;
mod sockets;

use std::cell::RefCell;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{LocalSet, spawn_local};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue};

use super::{Door, Options, Server};
use crate::files::guard::paths::testing::{link, put};
use crate::web::security::loopback_policy;

pub const SECRET: &str = "test-secret";
pub const COOKIE: (&str, &str) = ("Cookie", "poste_session=test-secret");

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

async fn listen() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

/// A server on free ports, its folders in a temporary one.
pub struct Site {
    pub folder: tempfile::TempDir,
    pub port: u16,
    pub hooks_port: u16,
    pub mods_port: u16,
}

/// `prepare`: fills the folders and gives the server its parts.
pub async fn site(prepare: impl FnOnce(&mut Options, &Path, [u16; 3])) -> Site {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    let [main, hooks, mods] = [listen().await, listen().await, listen().await];
    let ports = [main.1, hooks.1, mods.1];
    let policy = Rc::new(RefCell::new(loopback_policy(&[main.1], Secret::from(SECRET.to_owned()))));
    let mut options = Options::new(policy, base.join("dist"), base.join("sounds"), base.join("attachments"), base.join("uploads"), base.join("wallpapers"));
    put(base.join("dist/index.html"), "<!doctype html><title>shell</title>");
    prepare(&mut options, base, ports);
    let server = Server::new(options);
    for ((listener, _), door) in [main, hooks, mods].into_iter().zip([Door::Main, Door::Hooks, Door::Mods]) {
        spawn_local(server.clone().serve(listener, door));
    }
    Site { folder, port: ports[0], hooks_port: ports[1], mods_port: ports[2] }
}

impl Site {
    pub fn base(&self) -> PathBuf {
        self.folder.path().to_owned()
    }

    pub async fn get(&self, target: &str) -> Answer {
        send(self.port, "GET", target, &[], b"").await
    }

    pub async fn get_with(&self, target: &str, headers: &[(&str, &str)]) -> Answer {
        send(self.port, "GET", target, headers, b"").await
    }

    pub async fn post(&self, target: &str, headers: &[(&str, &str)], body: impl AsRef<[u8]>) -> Answer {
        send(self.port, "POST", target, headers, body.as_ref()).await
    }

    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

pub struct Answer {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map_or("", |(_, value)| value)
    }

    pub fn all(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str()).collect()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }
}

fn unchunked(mut rest: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    while let Some(end) = rest.windows(2).position(|two| two == b"\r\n") {
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..end]).unwrap().trim(), 16).unwrap();
        if size == 0 {
            break;
        }
        body.extend_from_slice(&rest[end + 2..end + 2 + size]);
        rest = &rest[end + 4 + size..];
    }
    body
}

pub fn parse(data: &[u8]) -> Answer {
    let end = data.windows(4).position(|four| four == b"\r\n\r\n").unwrap_or_else(|| panic!("no answer: {:?}", String::from_utf8_lossy(data)));
    let head = String::from_utf8_lossy(&data[..end]);
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap()[9..12].parse().unwrap();
    let headers: Vec<(String, String)> = lines.map(|line| line.split_once(':').unwrap()).map(|(name, value)| (name.to_owned(), value.trim().to_owned())).collect();
    let body = &data[end + 4..];
    let chunked = headers.iter().any(|(name, value)| name.eq_ignore_ascii_case("transfer-encoding") && value == "chunked");
    let body = if chunked { unchunked(body) } else { body.to_vec() };
    Answer { status, headers, body }
}

/// The request as written: the target reaches the server untouched, and a Host or Content-Length given replaces the
/// default (a Content-Length without a body declares it and sends nothing).
pub fn request(port: u16, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let given = |name: &str| headers.iter().any(|(key, _)| key.eq_ignore_ascii_case(name));
    let mut head = format!("{method} {target} HTTP/1.1\r\nConnection: close\r\n");
    if !given("host") {
        head.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    if !given("content-length") && (method == "POST" || !body.is_empty()) {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    [head.as_bytes(), body].concat()
}

pub async fn send(port: u16, method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    raw(port, &request(port, method, target, headers, body)).await
}

/// What the server answers to these bytes, the connection closed by it.
pub async fn raw(port: u16, request: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let (mut read, mut write) = stream.split();
    // the server may answer before it has read all of a body it refuses
    let sending = async {
        let _ = write.write_all(request).await;
    };
    let receiving = async {
        let mut data = Vec::new();
        let _ = read.read_to_end(&mut data).await;
        data
    };
    let (_, data) = tokio::time::timeout(std::time::Duration::from_secs(20), futures_util::future::join(sending, receiving)).await.expect("an answer");
    parse(&data)
}

pub type Socket = tokio_tungstenite::WebSocketStream<TcpStream>;

/// A WebSocket asked for; the status of the refusal when it is not let in.
pub async fn open_socket(port: u16, path: &str, headers: &[(&str, &str)]) -> Result<Socket, u16> {
    let mut request = format!("ws://127.0.0.1:{port}{path}").into_client_request().unwrap();
    for (name, value) in headers {
        request.headers_mut().insert(HeaderName::from_bytes(name.to_ascii_lowercase().as_bytes()).unwrap(), HeaderValue::from_str(value).unwrap());
    }
    let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((socket, _)) => Ok(socket),
        Err(tokio_tungstenite::tungstenite::Error::Http(answer)) => Err(answer.status().as_u16()),
        Err(error) => panic!("{error}"),
    }
}

/// Waits for what happens just after an answer, never long.
pub async fn until(done: impl Fn() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("it never happened");
}
