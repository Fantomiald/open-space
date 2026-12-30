//! The HTTP and WebSocket server.
//!
//! The web side of the bridge: serves the compiled UI, the /pair link that authorises a browser of this computer, the
//! /link page and endpoints that link a phone, and upgrades /ws to a WebSocket. Every request goes through the Host
//! check; the WebSocket also needs the Origin and a cookie good under that Host ([`principal_of`]), and a device's its
//! proof.
//!
//! What answers behind an address (MCP, devices, browser, computer, secrets…) is a trait of [`sides`], given in
//! [`Options`].

mod agents;
mod link;
pub mod mobile_updates;
mod mods;
mod pages;
pub mod reply;
pub mod served;
pub mod sides;
mod simulators;
pub mod socket;
#[cfg(test)]
mod tests;
mod upgrade;

use std::cell::RefCell;
use std::convert::Infallible;
use std::io::{self, Write as _};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body as _, Incoming};
use hyper::header::{CONNECTION, CONTENT_LENGTH, HOST};
use hyper::http::request::Parts;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use shared::accounts::mods::PHONE_MODS_PORT;
use shared::accounts::proof::PROOF_PATH;
use shared::types::DevicePermissions;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::spawn_local;
use url::Url;

use crate::devices::linked::answers::Held;
use crate::dictation::Dictates;
use crate::messengers::telegram::voice::Transcriber;
use crate::web::security::{AccessPolicy, HostKind, Principal, host_allowed, host_kind, origin_allowed, parse_request_url, phone_mods_host, principal_of};
use sides::{Browsers, Computer, Devices, Hooks, MachineCaller, MachineFiles, Mcp, Mods, Secrets, Simulators, Tools};

pub(crate) use crate::base::net::decode_uri_component;

pub use socket::{Client, Connection};

/// What answers with a file or a stream that may last: cut when its device is unlinked.
const HELD_PATHS: [&str; 5] = ["/browser/", "/machines/", "/files/", "/uploads/", "/attachments/"];

/// The body of every answer.
pub type Body = Pin<Box<dyn hyper::body::Body<Data = Bytes, Error = io::Error>>>;

/// What failed, and why.
pub type Log = Rc<dyn Fn(&str, Option<&str>)>;

/// A session's file: its id, the path from its folder, and whether the one asking is kept out of Snowkite's own files.
pub type SessionFile = Box<dyn Fn(&str, &str, bool) -> Option<PathBuf>>;

/// The limits of the old server's HTTP: the size of a request's head, the time it takes to arrive, then its body.
const MAX_HEAD: usize = 16 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(60);
const BODY_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Options {
    /// shared with whoever opens and closes the phone's address
    pub policy: Rc<RefCell<AccessPolicy>>,
    pub dist_dir: PathBuf,
    /// sounds made at startup, served under /sounds/ in dev mode too
    pub sounds_dir: PathBuf,
    /// pictures sent with messages, served under /attachments/ to paired browsers only
    pub attachments_dir: PathBuf,
    /// files of any kind the user sends with a message, received on POST /upload
    pub uploads_dir: PathBuf,
    /// the user's pictures behind Snowkite, received on POST /wallpapers
    pub wallpapers_dir: PathBuf,
    /// dev mode: the UI is served by Vite, the server only answers /ws
    pub dev: bool,
    pub dev_port: u16,
    /// a WebSocket let in: who it is (a browser of this computer, or a device) and where it comes from
    pub on_connection: Box<dyn Fn(Connection)>,
    pub log: Log,
    pub devices: Option<Rc<dyn Devices>>,
    pub session_file: Option<SessionFile>,
    pub machine_files: Option<Rc<dyn MachineFiles>>,
    /// what Settings > Devices lets the phones do now: a device reads /files/ only with `files` or `full`
    pub device_permissions: Option<Box<dyn Fn() -> DevicePermissions>>,
    pub transcribe: Option<Transcriber>,
    /// what is dictated, heard on this computer (POST /transcribe with raw speech, /dictation/)
    pub dictation: Option<Rc<dyn Dictates>>,
    /// the updates of the mobile app ([`mobile_updates`]): served without a cookie, under this computer's own names only,
    /// as expo-updates makes its own requests
    pub mobile_updates_dir: Option<PathBuf>,
    pub mods: Option<Rc<dyn Mods>>,
    pub secrets: Option<Rc<dyn Secrets>>,
    pub hooks: Option<Rc<dyn Hooks>>,
    pub mcp: Option<Rc<dyn Mcp>>,
    pub tools: Option<Rc<dyn Tools>>,
    pub computer: Option<Rc<dyn Computer>>,
    pub simulators: Option<Rc<dyn Simulators>>,
    pub browser: Option<Rc<dyn Browsers>>,
    pub of_this_user: Box<dyn Fn(SocketAddr, SocketAddr) -> bool>,
    /// whether the server has begun to stop: asked for `/`, which the desktop app probes, it then says so
    pub stopping: Box<dyn Fn() -> bool>,
}

impl Options {
    /// The folders and the access rules; every part that answers is still to be given.
    pub fn new(policy: Rc<RefCell<AccessPolicy>>, dist_dir: PathBuf, sounds_dir: PathBuf, attachments_dir: PathBuf, uploads_dir: PathBuf, wallpapers_dir: PathBuf) -> Self {
        Self {
            policy,
            dist_dir,
            sounds_dir,
            attachments_dir,
            uploads_dir,
            wallpapers_dir,
            dev: false,
            dev_port: 5174,
            on_connection: Box::new(|_| {}),
            log: Rc::new(|_, _| {}),
            devices: None,
            session_file: None,
            machine_files: None,
            device_permissions: None,
            transcribe: None,
            dictation: None,
            mobile_updates_dir: None,
            mods: None,
            secrets: None,
            hooks: None,
            mcp: None,
            tools: None,
            computer: None,
            simulators: None,
            browser: None,
            of_this_user: Box::new(|_, _| true),
            stopping: Box::new(|| false),
        }
    }
}

/// Each of the three ports has its own door.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// the app, its API and the WebSocket
    Main,
    /// the webhooks alone, for a tunnel to point at: a service reaches the triggers without reaching the rest
    Hooks,
    /// the mods alone, each under a name of its own
    Mods,
}

#[derive(Clone, Copy)]
struct Ends {
    client: SocketAddr,
    server: SocketAddr,
    stranger: bool,
}

/// One request.
struct Call {
    parts: Parts,
    /// the address as written
    target: String,
    /// None when it is no plain address
    url: Option<Url>,
    ends: Ends,
    body: Option<Incoming>,
}

/// Why a request stops before its answer: it is answered already, or it failed.
enum Stop {
    Answered(Response<Body>),
    Failed(io::Error),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

type Handled = Result<Response<Body>, Stop>;

/// An answer that closes the connection: what the client was still sending is not read.
fn closing(mut response: Response<Body>) -> Response<Body> {
    reply::set(&mut response, CONNECTION, "close");
    response
}

impl Call {
    fn header(&self, name: impl hyper::header::AsHeaderName) -> Option<String> {
        self.parts.headers.get(name).map(|value| value.as_bytes().iter().map(|&byte| char::from(byte)).collect())
    }

    /// The address, on the routes that are only reached with one.
    fn url(&self) -> &Url {
        self.url.as_ref().expect("a route is chosen by its address")
    }

    fn query(&self, name: &str) -> Option<String> {
        self.url().query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
    }

    /// The segments of the address after `prefix`, the missing ones empty.
    fn segments(&self, prefix: &str) -> impl Iterator<Item = &str> {
        self.url().path().get(prefix.len()..).unwrap_or_default().split('/')
    }

    fn method(&self) -> &str {
        self.parts.method.as_str()
    }

    fn has_origin(&self) -> bool {
        self.parts.headers.contains_key(hyper::header::ORIGIN)
    }

    /// The length the request declares, None without one.
    fn declared(&self) -> Option<u64> {
        self.header(CONTENT_LENGTH)?.parse().ok()
    }

    /// The whole body; past `max`, or too slow to arrive, it is answered at once and no more is read.
    async fn read(&mut self, max: usize) -> Result<Vec<u8>, Stop> {
        let Some(mut body) = self.body.take() else { return Ok(Vec::new()) };
        let reading = async {
            let mut bytes = Vec::new();
            while let Some(frame) = body.frame().await {
                let frame = frame.map_err(io::Error::other)?;
                let Some(data) = frame.data_ref() else { continue };
                if data.len() > max - bytes.len() {
                    return Err(Stop::Answered(closing(reply::empty(StatusCode::PAYLOAD_TOO_LARGE))));
                }
                bytes.extend_from_slice(data);
            }
            Ok(bytes)
        };
        tokio::time::timeout(BODY_TIMEOUT, reading).await.unwrap_or_else(|_| Err(Stop::Answered(closing(reply::empty(StatusCode::REQUEST_TIMEOUT)))))
    }

    /// The same as text.
    async fn read_text(&mut self, max: usize) -> Result<String, Stop> {
        Ok(String::from_utf8_lossy(&self.read(max).await?).into_owned())
    }
}

/// A request's address as the log keeps it (Settings > Logs, the console): its first segment alone. What follows may be
/// a key (/mcp/<session>/<key>, /secrets, /browser, /mods, /hooks) and the query a secret (/pair?secret=).
pub fn logged_path(target: &str) -> String {
    let mut units = 0;
    let end = target.strip_prefix('/').map_or(0, |rest| {
        let segment = rest.find(|c: char| {
            units += c.len_utf16();
            units > 60 || "/?#".contains(c)
        });
        1 + segment.unwrap_or(rest.len())
    });
    let first = &target[..end];
    if target.len() > first.len() { format!("{first}/…") } else { first.to_owned() }
}

/// A panic says where it happened, never what it carried: a key may be in it, and the error output is a log.
pub fn quiet_panics() {
    std::panic::set_hook(Box::new(|panic| {
        let place = panic.location().map_or_else(String::new, |place| format!(" at {}:{}", place.file(), place.line()));
        // not eprintln!, which panics once the pipe behind stderr is gone
        let _ = writeln!(io::stderr(), "  !  panicked{place}");
    }));
}

pub struct Server {
    options: Options,
}

impl Server {
    pub fn new(options: Options) -> Rc<Self> {
        // for the whole program, once it serves; a test keeps what its own panics say
        if !cfg!(test) {
            quiet_panics();
        }
        Rc::new(Self { options })
    }

    /// Answers what reaches `listener` through that door, until the future is dropped. Lives in a `LocalSet`.
    pub async fn serve(self: Rc<Self>, listener: TcpListener, door: Door) {
        loop {
            match listener.accept().await {
                Ok((stream, client)) => {
                    let Ok(server) = stream.local_addr() else { continue };
                    drop(spawn_local(self.clone().connection(stream, Ends { client, server, stranger: !(self.options.of_this_user)(client, server) }, door)));
                }
                // out of file descriptors: the next one may work once some are closed
                Err(error) => {
                    self.log("cannot accept a connection", Some(&error.to_string()));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    async fn connection(self: Rc<Self>, stream: TcpStream, ends: Ends, door: Door) {
        let _ = stream.set_nodelay(true);
        let service = service_fn(move |request| {
            let server = self.clone();
            async move { Ok::<_, Infallible>(server.answer(door, ends, request).await) }
        });
        let mut http = http1::Builder::new();
        http.timer(TokioTimer::new()).header_read_timeout(HEAD_TIMEOUT).max_buf_size(MAX_HEAD);
        // a malformed request or a reset socket is that client's trouble alone
        let _ = http.serve_connection(TokioIo::new(stream), service).with_upgrades().await;
    }

    /// The answer to one request. It runs in a task of its own: a client that leaves does not cut short what it asked for.
    async fn answer(self: Rc<Self>, door: Door, ends: Ends, request: Request<Incoming>) -> Response<Body> {
        let (parts, body) = request.into_parts();
        let target = parts.uri.to_string();
        let failed = match door {
            Door::Main => format!("request failed: {} {}", parts.method, logged_path(&target)),
            Door::Hooks => "webhook failed".to_owned(),
            Door::Mods => format!("mod request failed: {}", logged_path(&target)),
        };
        let url = parse_request_url(Some(&target));
        let mut call = Call { parts, target, url, ends, body: Some(body) };
        let server = self.clone();
        let closes = call.header(CONNECTION).is_some_and(|value| value.split(',').any(|token| token.trim().eq_ignore_ascii_case("close")));
        let handled = spawn_local(async move {
            let handled = server.route(door, &mut call).await;
            // what was not read is read and dropped, so that the client gets its answer and the connection goes on; a
            // connection that ends with this answer has nothing to wait for
            if let Some(mut body) = call.body.take().filter(|body| !closes && !body.is_end_stream()) {
                spawn_local(async move { tokio::time::timeout(BODY_TIMEOUT, async { while body.frame().await.is_some_and(|frame| frame.is_ok()) {} }).await });
            }
            handled
        });
        let error = match handled.await {
            Ok(Ok(response) | Err(Stop::Answered(response))) => return response,
            Ok(Err(Stop::Failed(error))) => error.to_string(),
            // a handler that panicked: what it carried may be a key
            Err(_) => "its handler panicked".to_owned(),
        };
        self.log(&failed, Some(&error));
        reply::empty(StatusCode::INTERNAL_SERVER_ERROR)
    }

    fn refuses(&self, door: Door, call: &Call) -> bool {
        let hook = call.url.as_ref().is_some_and(|url| url.path().starts_with("/hooks/"));
        call.ends.stranger
            && match door {
                Door::Hooks => false,
                Door::Main => !hook && self.host_kind(call) == Some(HostKind::Local),
                Door::Mods => {
                    let host = call.header(HOST).unwrap_or_default().to_ascii_lowercase();
                    self.policy(|policy| phone_mods_host(policy, &host, PHONE_MODS_PORT).is_none())
                }
            }
    }

    async fn route(self: &Rc<Self>, door: Door, call: &mut Call) -> Handled {
        if self.refuses(door, call) {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        match door {
            Door::Mods => self.serve_mod(call).await,
            Door::Hooks if call.url.as_ref().is_some_and(|url| url.path().starts_with("/hooks/")) => self.hook(call).await,
            Door::Hooks => Ok(reply::empty(StatusCode::NOT_FOUND)),
            Door::Main if upgrade::asked(&call.parts.headers) => Ok(self.upgrade(call)),
            Door::Main if (self.options.stopping)() && call.url.as_ref().is_some_and(|url| url.path() == "/") => Ok(reply::empty(StatusCode::SERVICE_UNAVAILABLE)),
            Door::Main => {
                // taken before the answer is worked out: a device unlinked meanwhile gets none of it
                let held = self.hold(call);
                let answer = self.main(call).await?;
                Ok(match held {
                    Some(held) => answer.map(|body| held.wrap(body)),
                    None => answer,
                })
            }
        }
    }

    fn hold(&self, call: &Call) -> Option<Held> {
        let path = call.url.as_ref()?.path();
        if !HELD_PATHS.iter().any(|prefix| path.starts_with(prefix)) {
            return None;
        }
        let Principal::Device { device_id } = self.principal(call)? else { return None };
        self.options.devices.as_ref()?.hold(&device_id)
    }

    async fn main(&self, call: &mut Call) -> Handled {
        let path = call.url.as_ref().map(|url| url.path().to_owned());
        // a webhook comes through the user's tunnel, under another Host (see hook)
        if path.as_ref().is_some_and(|path| path.starts_with("/hooks/")) {
            return self.hook(call).await;
        }
        if !self.policy(|policy| host_allowed(policy, &call.parts.headers)) {
            return Ok(reply::text(StatusCode::FORBIDDEN, "Forbidden host."));
        }
        let Some(path) = path else { return Ok(reply::text(StatusCode::BAD_REQUEST, "Bad request.")) };
        // by the address as written: one that climbs out of a machine is refused there, never resolved to a path of ours
        if call.target.starts_with("/machines/") {
            return Ok(self.machine(call).await);
        }
        let under = |prefix: &str| path.starts_with(prefix);
        match path.as_str() {
            _ if under("/mcp/") => self.mcp(call).await,
            "/relay/callback" => Ok(self.signed_in(call)),
            _ if under("/relay/") => self.tool(call).await,
            "/pair" => Ok(self.pair(call)),
            PROOF_PATH => Ok(self.proof(call)),
            _ if under("/mobile-updates/") => self.mobile_update(call).await,
            "/link" | "/link/computer" | "/link/claim" | "/link/tailscale" => self.link(call).await,
            _ if under("/device/") => self.link(call).await,
            "/upload" => self.upload(call).await,
            _ if under("/dictation/") => Ok(self.dictation(call).await),
            "/transcribe" => self.transcribe(call).await,
            _ if under("/attachments/") => self.attachment(call).await,
            _ if under("/uploads/") => self.uploaded(call).await,
            "/wallpapers" => self.add_wallpaper(call).await,
            _ if under("/wallpapers/") => self.wallpaper(call).await,
            _ if under("/files/") => self.session_file(call).await,
            _ if under("/pages/") => self.published_page(call).await,
            _ if under("/browser/") => self.browser(call).await,
            _ if under("/computer/") => self.computer(call).await,
            "/simulator-app" => self.simulator_app(call).await,
            _ if under("/simulator/") => self.simulator(call).await,
            _ if under("/secrets/") => self.secrets(call).await,
            _ if under("/sounds/") => self.sound(call).await,
            _ => self.dist(call).await,
        }
    }

    fn log(&self, message: &str, error: Option<&str>) {
        (self.options.log)(message, error);
    }

    fn policy<T>(&self, ask: impl FnOnce(&AccessPolicy) -> T) -> T {
        ask(&self.options.policy.borrow())
    }

    /// A browser of this computer with the master cookie, or a linked device under the phone's name.
    fn principal(&self, call: &Call) -> Option<Principal> {
        let device_of = |cookie: &str, via| self.options.devices.as_ref()?.authenticate(cookie, via);
        self.policy(|policy| principal_of(policy, &call.parts.headers, &device_of))
    }

    fn authorised(&self, call: &Call) -> bool {
        self.principal(call).is_some()
    }

    fn origin_allowed(&self, call: &Call) -> bool {
        self.policy(|policy| origin_allowed(policy, &call.parts.headers))
    }

    fn host_kind(&self, call: &Call) -> Option<HostKind> {
        self.policy(|policy| host_kind(policy, &call.parts.headers))
    }

    fn is_computer(&self, caller: &Principal) -> bool {
        matches!(caller, Principal::Device { device_id } if self.options.devices.as_ref().is_some_and(|devices| devices.computer(device_id)))
    }

    fn permissions(&self) -> Option<DevicePermissions> {
        self.options.device_permissions.as_ref().map(|permissions| permissions())
    }

    /// A session's files: a linked computer reads them; a phone only while the desktop lets phones read them or gave them
    /// full access (asked again on each request).
    fn may_read_files(&self, caller: &Principal) -> bool {
        matches!(caller, Principal::Master) || self.is_computer(caller) || self.permissions().is_some_and(|permissions| permissions.files || permissions.full)
    }

    /// The files of a linked machine, under this computer's rules: a linked computer reaches none (no chains).
    async fn machine(&self, call: &mut Call) -> Response<Body> {
        let Some(caller) = self.principal(call) else { return reply::empty(StatusCode::UNAUTHORIZED) };
        let Some(machines) = self.options.machine_files.clone().filter(|_| !self.is_computer(&caller)) else { return reply::empty(StatusCode::NOT_FOUND) };
        let may = MachineCaller { files: self.may_read_files(&caller), own_page: self.origin_allowed(call) };
        let Some(body) = call.body.take() else { return reply::empty(StatusCode::NOT_FOUND) };
        machines.serve(Request::from_parts(call.parts.clone(), body), call.url().clone(), may).await
    }
}
