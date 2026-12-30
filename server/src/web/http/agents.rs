//! What services, sessions and agents reach: webhooks, the MCP servers, a session's browser and its keys.

use std::cell::Cell;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_util::StreamExt;
use hyper::body::{Frame, SizeHint};
use hyper::header::{ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HOST, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS};
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use shared::accounts::tools::is_connection_id;
use shared::automation::triggers::MAX_HOOK_BODY;
use shared::lists::js::is_id;
use shared::types::Secret;

use super::sides::{Caller, HookOutcome, Mcp, McpReply, Pictures, Secrets};
use super::{Body, Call, Handled, Server, closing, reply};
use crate::base::json;
use crate::browser::session::{BOUNDARY, TESTERS};
use crate::i18n::st;
use crate::tools::connections::SignInAnswer;
use crate::tools::relay::{MAX_RELAYED_BODY, RelayedRequest};
use crate::web::security::{HostKind, Principal, secrets_match};

/// The largest message an MCP server takes.
const MAX_MCP_BODY: usize = 256 * 1024;
/// An os-secret request: a few names and a short text, or one key, url-encoded.
const MAX_SECRETS_FORM: usize = 128 * 1024;
const MAX_HIDDEN_TEXTS: usize = 64_000_000;
/// The page a sign-in's browser ends on: words of ours alone, nothing it was given.
const SIGNED_IN_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const SIGNED_IN_HEAD: &str = concat!(
    "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Snowkite</title>",
    "<style>:root{color-scheme:dark}body{margin:0;min-height:100vh;display:grid;place-content:center;gap:8px;padding:24px;text-align:center;background:#0c0d11;color:#eceef4;font:15px/1.5 system-ui,-apple-system,sans-serif}h1{margin:0;font-size:22px;letter-spacing:-.02em}p{margin:0;color:#9a9fae}</style>",
);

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

const DELIVERY_HEADERS: [&str; 8] =
    ["x-github-delivery", "x-gitea-delivery", "x-forgejo-delivery", "x-atlassian-webhook-identifier", "linear-delivery", "x-shopify-webhook-id", "webhook-id", "idempotency-key"];
const MAX_DELIVERY: usize = 200;

pub(super) fn delivery_of(header: impl Fn(&str) -> Option<String>) -> Option<String> {
    let named = |name: &&str| Some(format!("{name}:{}", header(name).filter(|id| (1..=MAX_DELIVERY).contains(&id.len()))?));
    DELIVERY_HEADERS.iter().find_map(named)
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
        let delivery = delivery_of(|name| call.header(name));
        let body = call.read_text(MAX_HOOK_BODY).await?;
        Ok(match hooks.run(id, Secret::from(token), body, delivery).await {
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

    /// /relay/<session>/<connection>/<key>: a tool, for a session (tools/relay.rs), let in like /mcp/: by its key,
    /// never from a page nor from a phone.
    pub(super) async fn tool(&self, call: &mut Call) -> Handled {
        let mut segments = call.segments("/relay/");
        let [session, connection, key] = [(); 3].map(|()| segments.next().unwrap_or_default().to_owned());
        let more = segments.next().is_some();
        drop(segments);
        let navigates = call.header("sec-fetch-mode").as_deref() == Some("navigate");
        let Some(tools) = self.options.tools.clone().filter(|_| !more && !call.has_origin() && !navigates && self.host_kind(call) == Some(HostKind::Local)) else {
            return not_found();
        };
        let allowed =
            is_id(&session, 100) && is_connection_id(&connection) && secrets_match(tools.key(&session, &connection).expose(), Some(&key)) && tools.known(&session, &connection);
        if !allowed {
            return not_found();
        }
        // refused on what it declares, before any of it is waited for
        if call.declared().is_some_and(|length| length > MAX_RELAYED_BODY as u64) {
            return Ok(closing(reply::empty(StatusCode::PAYLOAD_TOO_LARGE)));
        }
        let body = call.read(MAX_RELAYED_BODY).await?;
        let headers = call.parts.headers.iter().filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))).collect();
        let request = RelayedRequest { method: call.method().to_owned(), headers, body };
        Ok(tools.relay(session, connection, request).await)
    }

    /// GET /relay/callback: the browser back from a tool's sign-in, from another site, so without our cookie: the state
    /// it brings, made for this one sign-in, is what lets it in (tools/connections.rs). It only ever gets a line of text.
    pub(super) fn signed_in(&self, call: &Call) -> Response<Body> {
        let Some(tools) = self.options.tools.clone().filter(|_| call.method() == "GET" && self.host_kind(call) == Some(HostKind::Local)) else {
            return reply::empty(StatusCode::NOT_FOUND);
        };
        let [state, code, issuer] = ["state", "code", "iss"].map(|name| call.query(name));
        let outcome = tools.answer(state.as_deref().unwrap_or_default(), code.as_deref(), issuer.as_deref());
        let back = &st().tools.back;
        let (status, words) = match outcome {
            SignInAnswer::Done => (StatusCode::OK, &back.done),
            SignInAnswer::Refused => (StatusCode::BAD_REQUEST, &back.refused),
            SignInAnswer::Unknown => (StatusCode::BAD_REQUEST, &back.unknown),
        };
        let page = format!("{SIGNED_IN_HEAD}<h1>{}</h1><p>{}</p>", words.title, words.text);
        reply::headers(
            reply::with_body(status, reply::whole(page)),
            &[(CONTENT_TYPE, "text/html; charset=utf-8"), (CACHE_CONTROL, "no-store"), (REFERRER_POLICY, "no-referrer"), (CONTENT_SECURITY_POLICY, SIGNED_IN_CSP)],
        )
    }

    /// /computer/<session>/view: the picture of the app the session's agent uses, to a page holding the session cookie.
    /// /computer/<session>/icon?app=<bundle id>: the icon of the app it is in or asks for, to the same pages.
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
        if key == "icon" && call.method() == "GET" {
            match self.principal(call) {
                None => return Ok(reply::empty(StatusCode::UNAUTHORIZED)),
                // the Mac's apps stay at the Mac: a linked computer does not learn which one it is
                Some(caller) if self.is_computer(&caller) => return not_found(),
                Some(_) => {}
            }
            let Some(icon) = computer.icon(session, call.query("app").unwrap_or_default()).await else { return Ok(reply::empty(StatusCode::NOT_FOUND)) };
            let headers = [(CONTENT_TYPE, "image/png"), (CACHE_CONTROL, "private, max-age=3600"), (X_CONTENT_TYPE_OPTIONS, "nosniff")];
            return Ok(reply::headers(reply::text(StatusCode::OK, icon), &headers));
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
    /// Snowkite's own, so that each owner sees its own tabs only.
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
        if call.has_origin() || self.host_kind(call) != Some(HostKind::Local) || !secrets_match(expected.expose(), Some(&key)) {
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

    pub(super) fn secrets_door(&self, call: &Call) -> Option<(Rc<dyn Secrets>, String, String)> {
        let parts: Vec<&str> = call.url.as_ref()?.path().strip_prefix("/secrets/")?.split('/').collect();
        let [session, key, action] = parts[..] else { return None };
        let secrets = self.options.secrets.clone()?;
        let opens = !call.has_origin()
            && self.host_kind(call) == Some(HostKind::Local)
            && is_id(session, 100)
            && secrets.known(session)
            && secrets_match(secrets.key(session).expose(), Some(key));
        opens.then(|| (secrets, session.to_owned(), action.to_owned()))
    }

    /// POST /secrets/<session>/<key>/<action>, a form: what the session's os-secret asks for. No cookie: the key, in the
    /// session's environment only, lets it in; never a page's request (no Origin).
    pub(super) async fn secrets(&self, call: &mut Call) -> Handled {
        let Some((secrets, session, action)) = self.secrets_door(call).filter(|_| call.method() == "POST") else {
            return not_found();
        };
        let form = call.read_text(if action == "hide" { MAX_HIDDEN_TEXTS } else { MAX_SECRETS_FORM }).await?;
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
