//! A tool with its own sign-in, on this computer, for the tests: registration, PKCE, one-use refresh tokens, revocation.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::spawn_local;
use url::Url;

use crate::web::http::Body;
use crate::web::http::reply;

#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// "POST /token"
    pub path: String,
    pub auth: String,
    pub body: String,
}

/// How the service behaves; all false and None is a service in order.
#[derive(Default)]
pub struct Behaviour {
    pub unknown_app: bool,
    pub open: bool,
    pub no_sign_in: bool,
    pub issuer: Option<String>,
    pub resource: Option<String>,
    pub authorize: Option<String>,
    pub page: bool,
    pub blocked: bool,
    /// lets anyone say hello
    pub free: bool,
    pub refuses_renewal: bool,
    pub down: bool,
    /// answers 503 to the hello that carries the second access token
    pub away_after_renewal: bool,
    /// the answer of /mcp never ends
    pub endless: bool,
    /// /mcp answers JSON-RPC, with sessions of its own
    pub rpc: bool,
    pub events: bool,
}

#[derive(Default)]
pub struct Service {
    pub origin: String,
    pub url: String,
    pub how: RefCell<Behaviour>,
    pub seen: RefCell<Vec<Seen>>,
    pub valid: RefCell<HashSet<String>>,
    pub refreshes: RefCell<HashSet<String>>,
    pub revoked: RefCell<Vec<String>>,
    pub greetings_away: Cell<u32>,
    /// the JSON-RPC sessions opened, and those still known
    pub sessions: Cell<u32>,
    pub live: RefCell<HashSet<String>>,
    /// the endless answers still being read
    pub streaming: Rc<Cell<u32>>,
    challenges: RefCell<HashMap<String, String>>,
    count: Cell<u32>,
    redirect: String,
}

/// Counts an endless answer out once nobody reads it any more.
struct Read(Rc<Cell<u32>>);

impl Drop for Read {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

fn answer(status: u16, body: Value) -> Response<Body> {
    reply::json(StatusCode::from_u16(status).expect("a status"), &body)
}

fn typed(status: u16, kind: &str, body: &'static str) -> Response<Body> {
    let mut response = reply::with_body(StatusCode::from_u16(status).expect("a status"), reply::whole(body));
    response.headers_mut().insert("content-type", kind.parse().expect("a header"));
    response
}

impl Service {
    pub async fn start(redirect: &str) -> Rc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let origin = format!("http://{}", listener.local_addr().expect("its address"));
        let service = Rc::new(Self { url: format!("{origin}/mcp"), origin, redirect: redirect.to_owned(), ..Self::default() });
        let served = service.clone();
        spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let service = served.clone();
                spawn_local(async move {
                    let answer = service_fn(move |request| {
                        let service = service.clone();
                        async move { Ok::<_, Infallible>(service.answer(request).await) }
                    });
                    let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), answer).await;
                });
            }
        });
        service
    }

    pub fn set(&self, change: impl FnOnce(&mut Behaviour)) {
        change(&mut self.how.borrow_mut());
    }

    /// The user says yes in the browser: the service sends it back with a code. Gives (state, code).
    pub fn approve(&self, link: &str) -> (String, String) {
        let link = Url::parse(link).expect("a link");
        let query = |name: &str| link.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).unwrap_or_default();
        let code = format!("code-{}", self.challenges.borrow().len());
        self.challenges.borrow_mut().insert(code.clone(), query("code_challenge"));
        (query("state"), code)
    }

    pub fn last(&self) -> Seen {
        self.seen.borrow().last().cloned().unwrap_or_default()
    }

    pub fn asked(&self, path: &str) -> Vec<Seen> {
        self.seen.borrow().iter().filter(|seen| seen.path == path).cloned().collect()
    }

    fn grant(&self) -> Value {
        self.count.set(self.count.get() + 1);
        let (access, refresh) = (format!("access-{}", self.count.get()), format!("refresh-{}", self.count.get()));
        self.valid.borrow_mut().insert(access.clone());
        self.refreshes.borrow_mut().insert(refresh.clone());
        json!({ "access_token": access, "refresh_token": refresh, "expires_in": 3600 })
    }

    fn rpc(&self, body: &str, session: &str, events: bool) -> Response<Body> {
        let message: Value = serde_json::from_str(body).unwrap_or_default();
        let method = message["method"].as_str().unwrap_or_default();
        if method != "initialize" && !self.live.borrow().contains(session) {
            return answer(404, json!({}));
        }
        if message.get("id").is_none() {
            return reply::empty(StatusCode::ACCEPTED);
        }
        let params = &message["params"];
        let result = match (method, params["name"].as_str().unwrap_or_default()) {
            ("initialize", _) => json!({ "protocolVersion": "2025-06-18" }),
            ("tools/list", _) if params.get("cursor").is_some() => json!({ "tools": [{ "name": "b" }] }),
            ("tools/list", _) => json!({ "tools": [{ "name": "a", "inputSchema": { "properties": { "n": {} } } }], "nextCursor": "more" }),
            (_, "no") => json!({ "isError": true, "content": [{ "type": "text", "text": "not allowed" }] }),
            (_, "text") => json!({ "content": [{ "type": "text", "text": "{\"in\":\"text\"}" }] }),
            (_, "words") => json!({ "content": [{ "type": "text", "text": "done" }] }),
            _ => json!({ "structuredContent": { "got": params["arguments"] } }),
        };
        let reply_to = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }).to_string();
        let (kind, text) = match events {
            true => ("text/event-stream", format!("event: message\ndata: {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}}\n\ndata: {reply_to}\n\n")),
            false => ("application/json", reply_to),
        };
        let mut response = reply::with_body(StatusCode::OK, reply::whole(text));
        response.headers_mut().insert("content-type", kind.parse().expect("a header"));
        if method == "initialize" {
            self.sessions.set(self.sessions.get() + 1);
            let session = format!("s{}", self.sessions.get());
            response.headers_mut().insert("mcp-session-id", session.parse().expect("a header"));
            self.live.borrow_mut().insert(session);
        }
        response
    }

    async fn answer(&self, request: Request<Incoming>) -> Response<Body> {
        let (parts, body) = request.into_parts();
        let body = String::from_utf8(body.collect().await.map(|body| body.to_bytes().to_vec()).unwrap_or_default()).unwrap_or_default();
        let path = parts.uri.path().to_owned();
        let auth = parts.headers.get("authorization").and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
        self.seen.borrow_mut().push(Seen { path: format!("{} {path}", parts.method), auth: auth.clone(), body: body.clone() });
        let how = self.how.borrow();
        if how.down && !path.starts_with("/.well-known") {
            return answer(503, json!({}));
        }
        let origin = &self.origin;
        let form = || url::form_urlencoded::parse(body.as_bytes()).into_owned().collect::<HashMap<String, String>>();
        match path.as_str() {
            "/.well-known/oauth-protected-resource/mcp" if !how.no_sign_in => {
                let resource = how.resource.clone().unwrap_or_else(|| format!("{origin}/mcp"));
                answer(200, json!({ "resource": resource, "authorization_servers": [origin], "scopes_supported": ["read", "write"] }))
            }
            "/.well-known/oauth-authorization-server" if !how.no_sign_in => answer(
                200,
                json!({
                    "issuer": how.issuer.clone().unwrap_or_else(|| origin.clone()),
                    "authorization_endpoint": how.authorize.clone().unwrap_or_else(|| format!("{origin}/authorize")),
                    "token_endpoint": format!("{origin}/token"), "registration_endpoint": format!("{origin}/register"),
                    "revocation_endpoint": format!("{origin}/revoke"), "code_challenge_methods_supported": ["S256"],
                    "token_endpoint_auth_methods_supported": ["none"],
                }),
            ),
            "/register" if how.unknown_app => answer(403, json!("Forbidden")),
            "/register" => answer(201, json!({ "client_id": "client-1", "token_endpoint_auth_method": "none" })),
            "/token" => {
                let form = form();
                let given = |name: &str| form.get(name).cloned().unwrap_or_default();
                if how.blocked {
                    return typed(403, "text/html", "<h1>Blocked</h1>");
                }
                if given("grant_type") == "refresh_token" {
                    return match !how.refuses_renewal && self.refreshes.borrow_mut().remove(&given("refresh_token")) {
                        true => answer(200, self.grant()),
                        false => answer(400, json!({ "error": "invalid_grant" })),
                    };
                }
                let proof = URL_SAFE_NO_PAD.encode(digest(&SHA256, given("code_verifier").as_bytes()));
                match self.challenges.borrow().get(&given("code")) == Some(&proof) && given("redirect_uri") == self.redirect {
                    true => answer(200, self.grant()),
                    false => answer(400, json!({ "error": "invalid_grant" })),
                }
            }
            "/revoke" => {
                self.revoked.borrow_mut().push(form().get("token").cloned().unwrap_or_default());
                answer(200, json!({}))
            }
            // the end of a session a hello opened, told in the background: no answer to read
            "/mcp" if parts.method == hyper::Method::DELETE => reply::empty(StatusCode::OK),
            "/mcp" => {
                if how.page {
                    return typed(200, "text/html", "<script>1</script>");
                }
                let hello = body.contains("initialize");
                if how.away_after_renewal && hello && auth == "Bearer access-2" {
                    self.greetings_away.set(self.greetings_away.get() + 1);
                    return answer(503, json!({}));
                }
                if !how.open && !(how.free && hello) && !self.valid.borrow().contains(auth.trim_start_matches("Bearer ")) {
                    let mut refusal = answer(401, json!({}));
                    let challenge = format!("Bearer resource_metadata=\"{origin}/.well-known/oauth-protected-resource/mcp\"");
                    refusal.headers_mut().insert("www-authenticate", challenge.parse().expect("a header"));
                    return refusal;
                }
                if how.rpc {
                    let session = parts.headers.get("mcp-session-id").and_then(|value| value.to_str().ok()).unwrap_or_default();
                    return self.rpc(&body, session, how.events);
                }
                let events = futures_util::stream::iter(["data: one\n\n", "data: two\n\n"].map(|event| Ok(Bytes::from(event))));
                let body = if how.endless {
                    self.streaming.set(self.streaming.get() + 1);
                    let read = Read(self.streaming.clone());
                    reply::stream(events.chain(futures_util::stream::pending()).map(move |event| {
                        let _held = &read;
                        event
                    }))
                } else {
                    reply::stream(events)
                };
                let mut response = reply::with_body(StatusCode::OK, body);
                for (name, value) in [("content-type", "text/event-stream"), ("mcp-session-id", "up-1"), ("x-internal", "no")] {
                    response.headers_mut().insert(name, value.parse().expect("a header"));
                }
                response
            }
            _ => reply::empty(StatusCode::NOT_FOUND),
        }
    }
}
