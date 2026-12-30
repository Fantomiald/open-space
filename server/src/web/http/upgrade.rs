//! The WebSockets: the page's (/ws), and those a session's Playwright reaches a browser by, through Snowkite.

use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use hyper::header::{CONNECTION, HeaderMap, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_PROTOCOL, SEC_WEBSOCKET_VERSION, UPGRADE};
use hyper::upgrade::Upgraded;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use shared::accounts::browser::browser_id;
use shared::lists::js::is_id;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use super::agents::tester;
use super::sides::ClientSocket;
use super::{Body, Call, Connection, Server, closing, reply, socket};
use crate::web::security::{Principal, check_upgrade, client_address, host_allowed, secrets_match};

/// Room for a message with its pictures, shrunk by the page before they are sent.
const PAGE_MESSAGE: usize = 32_000_000;
/// An owner's Playwright and its Chrome: CDP messages, a page's picture among them.
const RELAY_MESSAGE: usize = 64_000_000;
const COMMAND_MESSAGE: usize = 16_000_000;

/// Whether a request asks for another protocol.
pub(super) fn asked(headers: &HeaderMap) -> bool {
    let upgrading = headers.get_all(CONNECTION).iter().any(|value| value.to_str().is_ok_and(|value| value.split(',').any(|token| token.trim().eq_ignore_ascii_case("upgrade"))));
    upgrading && headers.contains_key(UPGRADE)
}

pub(super) fn refused(status: StatusCode) -> Response<Body> {
    closing(reply::empty(status))
}

/// The answer that opens the WebSocket, then `then` with it; or why the handshake is none.
pub(super) fn accept(call: &Call, size: usize, then: impl AsyncFnOnce(WebSocketStream<TokioIo<Upgraded>>) + 'static) -> Response<Body> {
    accept_over(call, size, |connection| connection, then)
}

/// `accept`, the WebSocket opened over what `over` makes of the connection.
fn accept_over<S>(call: &Call, size: usize, over: impl FnOnce(TokioIo<Upgraded>) -> S + 'static, then: impl AsyncFnOnce(WebSocketStream<S>) + 'static) -> Response<Body>
where
    S: AsyncRead + AsyncWrite + Unpin + 'static,
{
    if call.method() != "GET" {
        return refused(StatusCode::METHOD_NOT_ALLOWED);
    }
    if !call.header(UPGRADE).is_some_and(|wanted| wanted.eq_ignore_ascii_case("websocket")) {
        return refused(StatusCode::BAD_REQUEST);
    }
    // 16 bytes in base64
    let key = call
        .header(SEC_WEBSOCKET_KEY)
        .filter(|key| key.strip_suffix("==").is_some_and(|key| key.len() == 22 && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')));
    let Some(key) = key else { return refused(StatusCode::BAD_REQUEST) };
    if !matches!(call.header(SEC_WEBSOCKET_VERSION).as_deref(), Some("13" | "8")) {
        let mut response = refused(StatusCode::BAD_REQUEST);
        reply::set(&mut response, SEC_WEBSOCKET_VERSION, "13, 8");
        return response;
    }
    let upgrading = hyper::upgrade::on(Request::from_parts(call.parts.clone(), ()));
    tokio::task::spawn_local(async move {
        let Ok(upgraded) = upgrading.await else { return };
        let config = WebSocketConfig::default().max_message_size(Some(size)).max_frame_size(Some(size));
        then(WebSocketStream::from_raw_socket(over(TokioIo::new(upgraded)), Role::Server, Some(config)).await).await;
    });
    let mut response = reply::headers(
        reply::empty(StatusCode::SWITCHING_PROTOCOLS),
        &[(UPGRADE, "websocket"), (CONNECTION, "Upgrade"), (SEC_WEBSOCKET_ACCEPT, &derive_accept_key(key.as_bytes()))],
    );
    // the first of the protocols asked for, as the old server picks it
    if let Some(protocols) = call.header(SEC_WEBSOCKET_PROTOCOL) {
        reply::set(&mut response, SEC_WEBSOCKET_PROTOCOL, protocols.split(',').next().unwrap_or_default().trim());
    }
    response
}

/// /browser/<session>/<kind>/<key>[/lane/<n>]/devtools: its session, key and lane.
fn relay_address<'a>(path: &'a str, kind: &str) -> Option<(&'a str, &'a str, u32)> {
    let parts: Vec<&str> = path.strip_prefix("/browser/")?.split('/').collect();
    let (session, asked, key, lane) = match parts[..] {
        [session, asked, key, "devtools"] => (session, asked, key, 0),
        [session, asked, key, "lane", lane, "devtools"] => (session, asked, key, tester(lane)?),
        _ => return None,
    };
    (asked == kind && is_id(session, 100) && !key.is_empty()).then_some((session, key, lane))
}

/// The browser a relay reaches, launched if needed, then what relays the client to it.
type Relay = (LocalBoxFuture<'static, Result<String, String>>, Box<dyn FnOnce(ClientSocket, String)>);

impl Server {
    /// The relay an address is for: a known session and its key, no page behind it (no Origin). The shared browser's
    /// (an owner's Playwright, which sees its own tabs only) or the session's own (which sees the agent's mouse).
    fn relay(&self, call: &Call) -> Option<Relay> {
        let browser = self.options.browser.clone()?;
        let path = call.url.as_ref()?.path();
        if call.has_origin() || !self.policy(|policy| host_allowed(policy, &call.parts.headers)) {
            return None;
        }
        if let (Some(shared), Some((session, key, lane))) = (browser.shared(), relay_address(path, "shared"))
            && browser.known(session)
            && secrets_match(shared.key(session).expose(), Some(key))
        {
            let owner = browser_id(session, lane);
            let socket = shared.socket(session.to_owned(), lane);
            return Some((socket, Box::new(move |client, upstream| shared.connect(client, upstream, &owner))));
        }
        let (session, key, lane) = relay_address(path, "cdp")?;
        if !browser.known(session) || !secrets_match(browser.key(session).expose(), Some(key)) {
            return None;
        }
        let session = session.to_owned();
        let socket = browser.socket(session.clone(), lane);
        Some((socket, Box::new(move |client, upstream| browser.connect(client, upstream, &session, lane))))
    }

    /// Who opens one of the page's WebSockets: the app's own page, or a device that proves itself.
    pub(super) fn upgrading(&self, call: &Call) -> Option<Principal> {
        let device_of = |cookie: &str, via| self.options.devices.as_ref()?.authenticate(cookie, via);
        let caller = self.policy(|policy| check_upgrade(policy, &call.parts.headers, &device_of)).ok();
        // a device's cookie is not enough: the nonce it was just given, signed by the key its browser keeps
        caller.filter(|caller| match caller {
            Principal::Master => true,
            Principal::Device { device_id } => self.options.devices.as_ref().is_some_and(|devices| devices.proof_valid(device_id, call.query("proof").as_deref())),
        })
    }

    pub(super) fn upgrade(self: &Rc<Self>, call: &mut Call) -> Response<Body> {
        if let Some((launching, connect)) = self.relay(call) {
            let log = self.options.log.clone();
            return accept(call, RELAY_MESSAGE, async move |mut client| match launching.await {
                Ok(upstream) => connect(client, upstream),
                Err(error) => {
                    log("cannot reach the browser", Some(&error));
                    let _ = client.close(None).await;
                }
            });
        }
        if let Some((secrets, session, _)) = self.secrets_door(call).filter(|(.., action)| action == "run" && self.policy(|policy| host_allowed(policy, &call.parts.headers))) {
            return accept(call, COMMAND_MESSAGE, async move |client| secrets.run(session, client).await);
        }
        if let Some(answer) = self.simulator_live(call) {
            return answer;
        }
        let caller = call.url.as_ref().filter(|url| url.path() == "/ws").and_then(|_| self.upgrading(call));
        let Some(caller) = caller else { return refused(StatusCode::FORBIDDEN) };
        let address = self.policy(|policy| client_address(policy, &call.parts.headers, Some(call.ends.client.ip())));
        let server = self.clone();
        accept_over(call, PAGE_MESSAGE, socket::Metered::new, async move |page| {
            let (client, incoming) = socket::open(page);
            (server.options.on_connection)(Connection { client, incoming, caller, address });
        })
    }
}
