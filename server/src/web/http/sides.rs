//! What answers behind the server's addresses: each part of Snowkite hands the server one of these, and a test a fake.

use crate::devices::linked::answers;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;

use bytes::Bytes;
use futures_util::Stream;
use futures_util::future::LocalBoxFuture;
use hyper::body::Incoming;
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use serde_json::Value;
use shared::types::{DeviceKind, DeviceVia, Secret, TriggerRunOutcome};
use tokio_tungstenite::WebSocketStream;
use url::Url;

use super::Body;
use crate::keys::secrets::SecretsReply;
use crate::tools::connections::SignInAnswer;
use crate::tools::relay::RelayedRequest;

/// A WebSocket the server upgraded and hands over, to be relayed.
pub type ClientSocket = WebSocketStream<TokioIo<Upgraded>>;

/// The parts of a `multipart/x-mixed-replace` picture stream; dropping it stops watching.
pub type Pictures = Pin<Box<dyn Stream<Item = Bytes>>>;

/// A request on the open offer: what became of it.
#[derive(Debug)]
pub enum LinkOutcome {
    Requested {
        request_id: String,
    },
    /// the offer is gone, and the desktop told
    Cancelled,
    Refused,
    /// no offer open: the request counted for nothing
    Closed,
}

/// A phone asking for its cookie.
#[derive(Debug)]
pub enum ClaimOutcome {
    Pending,
    Linked {
        cookie: Secret,
    },
    Refused,
    Expired,
    Cancelled,
    Full,
    /// it asks too often
    Busy,
}

/// The linked devices: their cookies and proofs, and the pairing. A body is handed over as sent, for them to check.
pub trait Devices {
    /// the device a device cookie's value is good for, if it was linked the way the request came
    fn authenticate(&self, cookie: &str, via: DeviceVia) -> Option<String>;
    fn challenge(&self, device_id: &str) -> String;
    fn proof_valid(&self, device_id: &str, proof: Option<&str>) -> bool;
    /// whether that device is another computer, not a phone: asked before the phones' permissions
    fn computer(&self, device_id: &str) -> bool;
    /// what an answer under way to that device is cut with, once it is unlinked
    fn hold(&self, _device_id: &str) -> Option<answers::Held> {
        None
    }
    /// whether an offer for that kind of device is open through that access: without one, its path answers 404 at once
    fn offer_open(&self, via: DeviceVia, kind: DeviceKind) -> bool;
    /// a request on the open offer; a body that is not one (`Null` when it was no JSON) is counted as a wrong try
    fn link(&self, body: Value, via: DeviceVia, kind: DeviceKind) -> LocalBoxFuture<'static, LinkOutcome>;
    /// None: the body is not a claim
    fn claim(&self, body: &Value, via: DeviceVia) -> Option<ClaimOutcome>;
    /// whether `tailscale serve` names the computer's own Tailscale account while the user trusts it
    fn trusted(&self, login: &str) -> bool;
    /// None: the body is not a name and a key
    fn link_trusted(&self, body: &Value, via: DeviceVia) -> Option<ClaimOutcome>;
    /// "Refuse" on a notification: denies that request if it still waits and is a permission (never allows anything)
    fn deny(&self, device_id: &str, session_id: &str, request_id: &str, address: &str) -> bool;
    /// "Allow" on the native app: allows that request, once, if it still waits, is a permission and asks for no keys
    fn allow(&self, device_id: &str, session_id: &str, request_id: &str, address: &str) -> bool;
    /// the device's service worker got a new subscription, or `Null`: false when it is neither
    fn resubscribe(&self, device_id: &str, subscription: &Value) -> bool;
}

/// What who asks for a file of a machine may do here: read a session's files, send a file from Snowkite's own page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MachineCaller {
    pub files: bool,
    pub own_page: bool,
}

/// `/machines/<id>/…`: the files of a linked machine, for a caller let in here. The request is theirs from then on.
pub trait MachineFiles {
    fn serve(&self, request: hyper::Request<Incoming>, url: Url, may: MachineCaller) -> LocalBoxFuture<'static, hyper::Response<Body>>;
}

/// The user's mods, served on a port of their own.
pub trait Mods {
    /// the folder the kit every mod loads is served from
    fn kit_dir(&self) -> PathBuf;
    fn port(&self) -> u16;
    fn key(&self, id: &str) -> Secret;
    /// a file of that mod's folder, its page for ""
    fn file(&self, id: &str, relative: &str) -> Option<PathBuf>;
}

/// What a session's `os-secret` asks for.
pub trait Secrets {
    fn key(&self, session_id: &str) -> Secret;
    fn known(&self, session_id: &str) -> bool;
    fn answer(&self, session_id: String, action: String, form: String) -> LocalBoxFuture<'static, SecretsReply>;
}

#[derive(Debug)]
pub enum HookOutcome {
    Run(TriggerRunOutcome),
    Unknown,
    /// a launch choice that fits nothing: why, and nothing started
    Refused(String),
}

/// The triggers' webhooks: fires the trigger whose id and token match, with the body as data.
pub trait Hooks {
    fn run(&self, id: String, token: Secret, body: String) -> LocalBoxFuture<'static, HookOutcome>;
}

/// Who calls the open-space MCP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    Session(String),
    External,
    Messenger(String),
}

/// A JSON-RPC answer, and what the HTTP side does around it.
pub struct McpReply {
    pub status: u16,
    pub json: Option<Value>,
    /// sent first: the answer then goes as an event stream
    pub notification: Option<Value>,
    /// what the answer waits for, once the notification is sent
    pub ready: Option<LocalBoxFuture<'static, ()>>,
    /// called once the answer is sent
    pub sent: Option<Box<dyn FnOnce()>>,
}

pub trait Mcp {
    fn key(&self, session_id: &str) -> Secret;
    fn known(&self, session_id: &str) -> bool;
    /// the external program's key, None while that access is off
    fn external(&self) -> Option<Secret>;
    /// a messenger's agent's key, None for an unknown bot
    fn messenger(&self, bot_id: &str) -> Option<Secret>;
    fn handle(&self, caller: Caller, body: String) -> LocalBoxFuture<'static, McpReply>;
}

/// The tools Snowkite is signed in to, for the sessions: /relay/<session>/<connection>/<key> and the sign-ins' way back.
pub trait Tools {
    fn key(&self, session_id: &str, connection: &str) -> Secret;
    /// whether the session may reach the connection now: its tool not turned off since for its account or agent
    fn known(&self, session_id: &str, connection: &str) -> bool;
    fn relay(&self, connection: String, request: RelayedRequest) -> LocalBoxFuture<'static, hyper::Response<Body>>;
    /// the browser came back from a sign-in
    fn answer(&self, state: &str, code: Option<&str>, issuer: Option<&str>) -> SignInAnswer;
}

/// The iOS simulators: their live picture, the last film of one, and the files of an app dropped on one.
pub trait Simulators {
    /// the live screen as pictures, with their content type; None without a live device. `device_id`: the phone that
    /// watches, cut off once unlinked.
    fn watch(&self, session_id: String, device_id: Option<String>) -> LocalBoxFuture<'static, Result<Option<(String, Pictures)>, String>>;
    /// the same as a video over a WebSocket, until the device leaves or the page does
    fn stream(&self, session_id: String, device_id: Option<String>, socket: ClientSocket, quality: Option<String>) -> LocalBoxFuture<'static, ()>;
    /// its screen now, as a PNG
    fn capture(&self, session_id: String) -> LocalBoxFuture<'static, Option<Vec<u8>>>;
    fn film(&self, session_id: &str) -> Option<PathBuf>;
    /// keeps a file of a dropped app; false when it is refused
    fn drop_app(&self, upload: String, name: String, bytes: Vec<u8>) -> LocalBoxFuture<'static, std::io::Result<bool>>;
}

/// The apps of the Mac, for the sessions that have them on.
pub trait Computer {
    fn key(&self, session_id: &str) -> Secret;
    /// whether the session has them on: its address does not exist otherwise
    fn on(&self, session_id: &str) -> bool;
    fn handle(&self, session_id: String, body: String) -> LocalBoxFuture<'static, McpReply>;
    /// the picture of the app the session's agent uses (boundary "frame"); None when the session has none
    fn watch(&self, session_id: &str, device_id: Option<&str>) -> Option<Pictures>;
    /// the PNG icon of an app the session shows or was agreed to, None for any other
    fn icon(&self, session_id: String, bundle_id: String) -> LocalBoxFuture<'static, Option<Bytes>>;
}

/// The sessions' browsers. `lane`: the session's own (0) or one of its testers'.
pub trait Browsers {
    fn key(&self, session_id: &str) -> Secret;
    fn known(&self, session_id: &str) -> bool;
    fn watch(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<Pictures, String>>;
    /// the browser's `/json/version`, launching it if needed
    fn version(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<Value, String>>;
    /// the browser's own WebSocket, launched if needed
    fn socket(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<String, String>>;
    fn connect(&self, client: ClientSocket, upstream_url: String, session_id: &str, lane: u32);
    /// the browser shared by every session, None where there is none
    fn shared(&self) -> Option<Rc<dyn SharedBrowser>>;
}

/// The shared Chrome, which each owner reaches through Snowkite to see its own tabs only.
pub trait SharedBrowser {
    /// a key of its own, given to the sessions that get the shared browser only (never to a restricted one)
    fn key(&self, session_id: &str) -> Secret;
    fn version(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<Value, String>>;
    fn socket(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<String, String>>;
    fn connect(&self, client: ClientSocket, upstream_url: String, owner: &str);
}
