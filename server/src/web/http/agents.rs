//! What services, sessions and agents reach: webhooks, the MCP servers, a session's browser and its keys.

use std::cell::Cell;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::StreamExt;
use hyper::body::{Frame, SizeHint};
use hyper::header::{ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE, HOST, X_CONTENT_TYPE_OPTIONS};
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use shared::automation::triggers::MAX_HOOK_BODY;
use shared::lists::js::is_id;
use shared::types::Secret;

use super::sides::{Caller, HookOutcome, Mcp, McpReply, Pictures};
use super::{Body, Call, Handled, Server, reply};
use crate::base::json;
use crate::browser::session::{BOUNDARY, TESTERS};
use crate::web::security::{HostKind, Principal, secrets_match};

/// The largest message an MCP server takes.
const MAX_MCP_BODY: usize = 256 * 1024;
/// An os-secret request: a few names and a short text, or one key, url-encoded.
const MAX_SECRETS_FORM: usize = 128 * 1024;

fn not_found() -> Handled {
    Ok(reply::empty(StatusCode::NOT_FOUND))
}

fn post_only() -> Handled {
    Ok(reply::headers(reply::empty(StatusCode::METHOD_NOT_ALLOWED), &[(ALLOW, "POST")]))
}

/// Who an MCP address is for, when its key matches: /<session>/<key>, /external/<key> or /messenger/<bot>/<key>.
fn mcp_caller(mcp: &dyn Mcp, parts: &[&str]) -> Option<Caller> {
    let matches = |key: Secret, given: &str| secrets_match(key.expose(), Some(given));
    match *parts {
        ["messenger", bot, key] => matches(mcp.messenger(bot)?, key).then(|| Caller::Messenger(bot.to_owned())),
        ["external", key] => matches(mcp.external()?, key).then_some(Caller::External),
        ["messenger" | "external", ..] => None,
        [session, key] => (is_id(session, 100) && mcp.known(session) && matches(mcp.key(session), key)).then(|| Caller::Session(session.to_owned())),
        _ => None,
    }
}

/// Calls `sent` once the whole of a body has been handed to the connection.
struct Told {
    body: Body,
    sent: Cell<Option<Box<dyn FnOnce()>>>,
    all: bool,
}

impl hyper::body::Body for Told {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        let next = self.body.as_mut().poll_frame(context);
        let ended = match &next {
            Poll::Ready(None) => true,
            Poll::Ready(Some(Ok(_))) => self.body.is_end_stream(),
            _ => false,
        };
        self.all |= ended;
        next
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        if let Some(sent) = self.sent.take().filter(|_| self.all) {
            // once the connection has written what it was just handed
            tokio::task::spawn_local(async move { sent() });
        }
    }
}

fn event(data: &Value) -> Bytes {
    Bytes::from(format!("event: message\ndata: {}\n\n", json::stringify(data)))
}

/// The answer of an MCP server to one message.
fn mcp_answer(answer: McpReply) -> Handled {
    let status = StatusCode::from_u16(answer.status).map_err(io::Error::other)?;
    let Some(value) = answer.json else { return Ok(reply::empty(status)) };
    let mut response = match answer.notification {
        None => {
            let mut response = reply::json(status, &value);
            reply::set(&mut response, CONTENT_TYPE, "application/json");
            response
        }
        // something to tell the agent before the answer: both as the events of a stream (MCP's Streamable HTTP)
        Some(notification) => {
            let ready = answer.ready;
            let rest = futures_util::stream::once(async move {
                if let Some(ready) = ready {
                    ready.await;
                }
                Ok(event(&value))
            });
            let events = futures_util::stream::iter([Ok(event(&notification))]).chain(rest);
            reply::headers(reply::with_body(status, reply::stream(events)), &[(CONTENT_TYPE, "text/event-stream"), (CACHE_CONTROL, "no-store")])
        }
    };
    if let Some(sent) = answer.sent {
        let body = std::mem::replace(response.body_mut(), reply::whole(Bytes::new()));
        *response.body_mut() = Box::pin(Told { body, sent: Cell::new(Some(sent)), all: false });
    }
    Ok(response)
}

/// A browser's picture, as a page's `<img>` plays it.
fn pictures(pictures: Pictures) -> Response<Body> {
    let kind = format!("multipart/x-mixed-replace; boundary={BOUNDARY}");
    let response = reply::with_body(StatusCode::OK, reply::stream(pictures.map(Ok)));
    reply::headers(response, &[(CONTENT_TYPE, &kind), (CACHE_CONTROL, "no-store"), (X_CONTENT_TYPE_OPTIONS, "nosniff")])
}

impl Server {
    /// POST /hooks/<trigger>/<token>: a webhook starting a trigger's run. The only request let in without the cookie nor
    /// our Host: a service (Jira) reaches it through a tunnel the user runs, which may pass its own public name as Host.
    /// The DNS-rebinding guard the Host check is for protects what a page could read or drive; here a caller learns
    /// nothing (202 or 404, no data back) and does nothing without the trigger's long random token, compared in constant
    /// time. A browser's request (it carries an Origin) is refused, the body is bounded and handed to the session as
    /// data, never as instructions.
    pub(super) async fn hook(&self, call: &mut Call) -> Handled {
        let mut segments = call.segments("/hooks/");
        let (id, token) = (segments.next().unwrap_or_default().to_owned(), segments.next().unwrap_or_default().to_owned());
        let more = segments.next().is_some();
        drop(segments);
        let shaped = (8..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()) && token.len() >= 32 && is_id(&token, 100);
        let Some(hooks) = self.options.hooks.clone().filter(|_| call.method() == "POST" && !more && !call.has_origin() && shaped) else {
            return not_found();
        };
        if call.declared().is_some_and(|declared| declared > MAX_HOOK_BODY as u64) {
            return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let body = call.read_text(MAX_HOOK_BODY).await?;
        Ok(match hooks.run(id, Secret::from(token), body).await {
            HookOutcome::Unknown => reply::empty(StatusCode::NOT_FOUND),
            // a launch choice that fits nothing: the caller is told why, and nothing started
            HookOutcome::Refused(why) => reply::json(StatusCode::BAD_REQUEST, &json!({ "error": why })),
            HookOutcome::Run(outcome) => reply::json(StatusCode::ACCEPTED, &json!({ "outcome": outcome })),
        })
    }

    /// POST /mcp/<session>/<key>, /mcp/external/<key> or /mcp/messenger/<bot>/<key>: the open-space MCP server. No
    /// cookie: the key, in the session's --mcp-config, given to the user's program or to a messenger's agent, lets it in;
    /// never a page's request (no Origin), never under the phone's names (a key read on the computer does not open it
    /// from the tailnet).
    pub(super) async fn mcp(&self, call: &mut Call) -> Handled {
        let Some(mcp) = self.options.mcp.clone().filter(|_| !call.has_origin() && self.host_kind(call) == Some(HostKind::Local)) else {
            return not_found();
        };
        let Some(caller) = mcp_caller(&*mcp, &call.segments("/mcp/").collect::<Vec<_>>()) else { return not_found() };
        // no stream opened by a GET, no session to end: a POST per message
        if call.method() != "POST" {
            return post_only();
        }
        let body = call.read_text(MAX_MCP_BODY).await?;
        mcp_answer(mcp.handle(caller, body).await)
    }

    /// /computer/<session>/view: the picture of the app the session's agent uses, to a page holding the session cookie.
    /// /computer/<session>/<key>: the MCP server `computer` of that session, let in as the other one.
    pub(super) async fn computer(&self, call: &mut Call) -> Handled {
        let mut segments = call.segments("/computer/");
        let (session, key) = (segments.next().unwrap_or_default().to_owned(), segments.next().unwrap_or_default().to_owned());
        let more = segments.next().is_some();
        drop(segments);
        let Some(computer) = self.options.computer.clone().filter(|_| !more && is_id(&session, 100)) else { return not_found() };
        if key == "view" && call.method() == "GET" {
            let device = match self.principal(call) {
                None => return Ok(reply::empty(StatusCode::UNAUTHORIZED)),
                Some(caller) if self.is_computer(&caller) => return not_found(),
                Some(Principal::Device { device_id }) => Some(device_id),
                Some(Principal::Master) => None,
            };
            return Ok(computer.watch(&session, device.as_deref()).map_or_else(|| reply::empty(StatusCode::NOT_FOUND), pictures));
        }
        let allowed = !call.has_origin() && self.host_kind(call) == Some(HostKind::Local) && secrets_match(computer.key(&session).expose(), Some(&key)) && computer.on(&session);
        if !allowed {
            return not_found();
        }
        if call.method() != "POST" {
            return post_only();
        }
        let body = call.read_text(MAX_MCP_BODY).await?;
        let answer = computer.handle(session, body).await;
        let status = StatusCode::from_u16(answer.status).map_err(io::Error::other)?;
        Ok(answer.json.map_or_else(|| reply::empty(status), |value| reply::json(status, &value)))
    }

    /// /browser/<session>/view?lane=n: the picture of a session's browser (lane: see `browser_id`), to a page holding the
    /// session cookie.
    /// /browser/<session>/cdp/<key>[/lane/<n>]/json/version/: asked by the session's Playwright before it connects (no
    /// cookie: the key, given in its --mcp-config, is what lets it in), /lane/<n> by its nth tester's. Launches the browser.
    /// /browser/<session>/shared/<key>[/lane/<n>]/json/version/: the same for the shared browser, whose WebSocket is then
    /// Atrium's own, so that each owner sees its own tabs only.
    pub(super) async fn browser(&self, call: &Call) -> Handled {
        let mut segments = call.segments("/browser/");
        let mut next = || segments.next().unwrap_or_default().to_owned();
        let (session, kind, key) = (next(), next(), next());
        let asked: Vec<&str> = segments.filter(|segment| !segment.is_empty()).collect();
        let Some(browser) = self.options.browser.clone().filter(|browser| call.method() == "GET" && is_id(&session, 100) && browser.known(&session)) else {
            return not_found();
        };
        if kind == "view" && key.is_empty() {
            if !self.authorised(call) {
                return Ok(reply::empty(StatusCode::UNAUTHORIZED));
            }
            let lane = call.query("lane").and_then(|lane| lane.parse().ok()).filter(|lane| *lane < 100).unwrap_or(0);
            return Ok(pictures(browser.watch(session, lane).await.map_err(io::Error::other)?));
        }
        // the lanes of testers that exist only: the view of the shared browser is a lane too, never reached with this key
        let Some(lane) = version_lane(&asked) else { return not_found() };
        let shared = (kind == "shared").then(|| browser.shared()).flatten();
        let expected = match &shared {
            Some(shared) => shared.key(&session),
            None if kind == "cdp" => browser.key(&session),
            None => return not_found(),
        };
        if call.has_origin() || !secrets_match(expected.expose(), Some(&key)) {
            return not_found();
        }
        let version = match shared {
            Some(shared) => shared.version(session.clone(), lane).await,
            None => browser.version(session.clone(), lane).await,
        };
        let mut version = version.map_err(io::Error::other)?.as_object().cloned().unwrap_or_default();
        let lane = if lane == 0 { String::new() } else { format!("/lane/{lane}") };
        let host = call.header(HOST).unwrap_or_default();
        version.insert("webSocketDebuggerUrl".to_owned(), format!("ws://{host}/browser/{session}/{kind}/{key}{lane}/devtools").into());
        Ok(reply::json(StatusCode::OK, &Value::Object(version)))
    }

    /// POST /secrets/<session>/<key>/<action>, a form: what the session's os-secret asks for. No cookie: the key, in the
    /// session's environment only, lets it in; never a page's request (no Origin).
    pub(super) async fn secrets(&self, call: &mut Call) -> Handled {
        let mut segments = call.segments("/secrets/");
        let mut next = || segments.next().unwrap_or_default().to_owned();
        let (session, key, action) = (next(), next(), next());
        let more = segments.next().is_some();
        drop(segments);
        let Some(secrets) = self.options.secrets.clone().filter(|secrets| {
            call.method() == "POST" && !more && !call.has_origin() && is_id(&session, 100) && secrets.known(&session) && secrets_match(secrets.key(&session).expose(), Some(&key))
        }) else {
            return not_found();
        };
        let form = call.read_text(MAX_SECRETS_FORM).await?;
        let answer = secrets.answer(session, action, form).await;
        let status = StatusCode::from_u16(answer.status).map_err(io::Error::other)?;
        let length = answer.text.expose().len().to_string();
        let response = reply::text(status, answer.text.expose().to_owned());
        Ok(reply::headers(response, &[(CONTENT_TYPE, "text/plain; charset=utf-8"), (CONTENT_LENGTH, &length), (CACHE_CONTROL, "no-store")]))
    }
}

/// "json/version", or "lane/<n>/json/version" for a tester that exists: its lane.
fn version_lane(asked: &[&str]) -> Option<u32> {
    match asked {
        ["json", "version"] => Some(0),
        ["lane", lane, "json", "version"] => tester(lane),
        _ => None,
    }
}

/// The number of a tester's lane, as an address writes it.
pub(super) fn tester(lane: &str) -> Option<u32> {
    lane.parse().ok().filter(|number| (1..=TESTERS).contains(number) && !lane.starts_with(['0', '+']))
}
