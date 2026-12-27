//! What a session reaches a connected tool by (server/tool-relay.ts): /relay/<session>/<connection>/<key>, given to
//! every agent as an MCP server like any other. A request is passed on to the tool with the connection's token, the answer
//! passed back as it comes (Streamable HTTP, events included). The agent sees neither the token nor the tool's sign-in: a
//! refusal is told to it in words, or it would try to sign in by itself, to Snowkite.
//! With it, one request to a connected tool (server/tool-reach.ts), shared with Snowkite's own calls (calls.rs).

use std::future::Future;
use std::time::Duration;

use hyper::header::{HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use shared::types::Secret;
use tokio::time::timeout;

use super::connections::Connections;
use super::http::{Answer, Unreachable};
use crate::i18n::st;
use crate::web::http::Body;
use crate::web::http::reply;

/// The largest request passed on (a file a tool takes, in base64).
pub const MAX_RELAYED_BODY: usize = 16 * 1024 * 1024;
/// How long a tool has to begin its answer, as Node's fetch gave it.
const HEAD_WITHIN: Duration = Duration::from_secs(300);
const METHODS: [&str; 3] = ["POST", "GET", "DELETE"];
const PASSED: [&str; 3] = ["accept", "content-type", "last-event-id"];
const RETURNED: [&str; 3] = ["content-type", "cache-control", "retry-after"];
/// What MCP answers in; anything else (a page) keeps its status and loses its body: this address is Snowkite's own.
const ANSWERS: [&str; 2] = ["application/json", "text/event-stream"];
const SAFE: [(&str, &str); 2] = [("x-content-type-options", "nosniff"), ("content-security-policy", "sandbox; default-src 'none'")];
/// What a client reads as an error of the server's own (JSON-RPC).
const SIGNED_OUT: i64 = -32001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreached {
    SignedOut,
    Unreachable,
}

/// What the tool answered `send`, or why it was not reached: the connection's token, renewed once when the tool refuses
/// it, and the connection told lost when it refuses that one too.
pub async fn reach<F, Fut>(connections: &Connections, connection: &str, send: F) -> Result<Answer, Unreached>
where
    F: Fn(Option<Secret>) -> Fut,
    Fut: Future<Output = Result<Answer, Unreachable>>,
{
    let text = |token: &Option<Secret>| token.as_ref().map(|token| token.expose().to_owned());
    let held = connections.token_of(connection, None).await.ok_or(Unreached::SignedOut)?;
    let mut answer = send(held.clone()).await.map_err(|_| Unreached::Unreachable)?;
    if answer.status == 401 {
        let challenge = answer.header("www-authenticate").to_owned();
        let before = text(&held).unwrap_or_default();
        let again = connections.token_of(connection, Some(&before)).await;
        // the service did not renew it, but did not refuse either: it may next time
        if again.as_ref().is_some_and(|again| text(again) == text(&held)) {
            return Err(Unreached::Unreachable);
        }
        if let Some(again) = &again {
            answer = send(again.clone()).await.map_err(|_| Unreached::Unreachable)?;
        }
        if again.is_none() || answer.status == 401 {
            connections.lost(connection, text(again.as_ref().unwrap_or(&held)).as_deref(), Some(&challenge));
            return Err(Unreached::SignedOut);
        }
    }
    // a tool that moved: its token does not follow it
    if (300..400).contains(&answer.status) {
        return Err(Unreached::Unreachable);
    }
    Ok(answer)
}

/// A request of a session's agent, its body read.
#[derive(Debug, Clone)]
pub struct RelayedRequest {
    pub method: String,
    /// names in lower case
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

fn passed(name: &str, fixed: &[&str]) -> bool {
    fixed.contains(&name) || name.starts_with("mcp-")
}

/// A refusal in words, as the answer to the call that met it.
fn refuse(request: &RelayedRequest, message: &str) -> Response<Body> {
    if request.method != "POST" {
        return reply::empty(if request.method == "GET" { StatusCode::METHOD_NOT_ALLOWED } else { StatusCode::OK });
    }
    let call: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let Some(id) = call.get("id") else { return reply::empty(StatusCode::ACCEPTED) };
    let mut response = reply::json(StatusCode::OK, &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": SIGNED_OUT, "message": message } }));
    response.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
    response
}

pub async fn relay(connections: &Connections, connection: &str, request: RelayedRequest) -> Response<Body> {
    let Some(url) = connections.url_of(connection) else { return reply::empty(StatusCode::NOT_FOUND) };
    if !METHODS.contains(&request.method.as_str()) {
        return reply::empty(StatusCode::METHOD_NOT_ALLOWED);
    }
    let name = connections.name_of(connection).unwrap_or_default();
    let web = connections.web();
    let send = |token: Option<Secret>| {
        let (web, url, request) = (web.clone(), url.clone(), request.clone());
        async move {
            let bearer = token.map(|token| format!("Bearer {}", token.expose()));
            let mut headers: Vec<(&str, &str)> = request.headers.iter().filter(|(name, _)| passed(name, &PASSED)).map(|(name, value)| (name.as_str(), value.as_str())).collect();
            headers.extend(bearer.as_deref().map(|bearer| ("authorization", bearer)));
            let body = if request.method == "POST" { request.body.clone() } else { Vec::new() };
            timeout(HEAD_WITHIN, web.send(&request.method, &url, &headers, body)).await.unwrap_or(Err(Unreachable))
        }
    };
    let answer = match reach(connections, connection, send).await {
        Ok(answer) => answer,
        Err(Unreached::SignedOut) => return refuse(&request, &(st().tools.signed_out)(&name)),
        Err(Unreached::Unreachable) => return refuse(&request, &(st().tools.unreachable)(&name)),
    };
    let kind = answer.header("content-type").split(';').next().unwrap_or_default().trim().to_lowercase();
    let readable = ANSWERS.contains(&kind.as_str());
    let status = StatusCode::from_u16(answer.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let returned: Vec<(HeaderName, HeaderValue)> = answer
        .headers
        .iter()
        .filter(|(name, _)| passed(name.as_str(), &RETURNED) && (readable || name.as_str() != "content-type"))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let mut response = match readable {
        true => reply::with_body(status, Box::pin(answer.body)),
        false => reply::empty(status),
    };
    for (name, value) in returned {
        response.headers_mut().insert(name, value);
    }
    for (name, value) in SAFE {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use http_body_util::BodyExt;
    use shared::types::ToolStatus;
    use tokio::task::spawn_local;

    use super::*;
    use crate::tools::connections::tests::{REDIRECT, connected, local, until, world};
    use crate::tools::fake::Service;

    fn call() -> RelayedRequest {
        let headers = [("content-type", "application/json"), ("cookie", "c=1"), ("authorization", "Bearer mine"), ("mcp-session-id", "up-1")];
        let headers = headers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        RelayedRequest { method: "POST".to_owned(), headers, body: br#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#.to_vec() }
    }

    async fn text(response: Response<Body>) -> String {
        String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
    }

    fn header<'a>(response: &'a Response<Body>, name: &str) -> Option<&'a str> {
        response.headers().get(name).map(|value| value.to_str().unwrap())
    }

    #[tokio::test]
    async fn adds_the_token_passes_the_events_back_and_nothing_else_of_either_side() {
        local(async {
            let (tool, all, id) = connected().await;
            let answer = relay(&all.connections, &id, call()).await;
            assert_eq!(header(&answer, "mcp-session-id"), Some("up-1"));
            assert_eq!(header(&answer, "x-internal"), None);
            assert_eq!(header(&answer, "content-security-policy"), Some("sandbox; default-src 'none'"));
            assert_eq!(text(answer).await, "data: one\n\ndata: two\n\n");
            assert_eq!(tool.last().auth, "Bearer access-1");
        })
        .await;
    }

    #[tokio::test]
    async fn never_passes_a_page_on() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.page = true);
            let answer = relay(&all.connections, &id, call()).await;
            assert_eq!((header(&answer, "content-type"), header(&answer, "x-content-type-options")), (None, Some("nosniff")));
            assert_eq!(text(answer).await, "");
        })
        .await;
    }

    #[tokio::test]
    async fn signs_in_to_a_server_that_says_hello_to_anyone_but_wants_a_sign_in_to_be_used() {
        local(async {
            let (tool, all) = (Service::start(REDIRECT).await, world(None));
            tool.set(|how| how.free = true);
            let id = all.connections.add(crate::tools::connections::Ask::Server { name: "mine", url: &tool.url }).unwrap();
            until(|| all.status() == Some(ToolStatus::Connected)).await;
            assert!(text(relay(&all.connections, &id, call()).await).await.contains("-32001"));
            assert_eq!(all.status(), Some(ToolStatus::SignedOut));
            let (again, asked) = (all.connections.clone(), id.clone());
            spawn_local(async move { again.login(&asked).await });
            until(|| !all.opened.borrow().is_empty()).await;
        })
        .await;
    }

    #[tokio::test]
    async fn renews_a_token_refused_early_and_tries_again() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.valid.borrow_mut().clear();
            assert!(text(relay(&all.connections, &id, call()).await).await.contains("two"));
            assert_eq!(tool.last().auth, "Bearer access-2");
        })
        .await;
    }

    #[tokio::test]
    async fn tells_the_agent_in_words_never_by_a_sign_in_it_would_try_itself() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.valid.borrow_mut().clear();
            tool.set(|how| how.refuses_renewal = true);
            let answer = relay(&all.connections, &id, call()).await;
            assert_eq!(answer.status(), StatusCode::OK);
            assert_eq!(header(&answer, "www-authenticate"), None);
            let said: serde_json::Value = serde_json::from_str(&text(answer).await).unwrap();
            assert_eq!(said, serde_json::json!({ "jsonrpc": "2.0", "id": 7, "error": { "code": -32001, "message": (st().tools.signed_out)("mine") } }));
            assert_eq!(all.status(), Some(ToolStatus::SignedOut));
            let get = RelayedRequest { method: "GET".to_owned(), headers: Vec::new(), body: Vec::new() };
            assert_eq!(relay(&all.connections, &id, get).await.status(), StatusCode::METHOD_NOT_ALLOWED);
        })
        .await;
    }

    #[tokio::test]
    async fn says_a_tool_that_does_not_answer_does_not_and_refuses_what_it_does_not_pass_on() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("connections.json");
            // a port nothing listens on
            let gone = serde_json::json!({ "version": 1, "connections": [{ "id": "a".repeat(16), "name": "mine", "tool": null, "url": "http://127.0.0.1:1/mcp", "label": "", "access": null, "open": true }] });
            std::fs::write(&file, gone.to_string()).unwrap();
            let all = world(Some(&file));
            let id = "a".repeat(16);
            assert!(text(relay(&all.connections, &id, call()).await).await.contains(&(st().tools.unreachable)("mine")));
            let put = RelayedRequest { method: "PUT".to_owned(), ..call() };
            assert_eq!(relay(&all.connections, &id, put).await.status(), StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(relay(&all.connections, "0000000000000000", call()).await.status(), StatusCode::NOT_FOUND);
        })
        .await;
    }

    #[tokio::test]
    async fn leaves_the_tool_once_the_session_stops_reading() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.endless = true);
            let mut answer = relay(&all.connections, &id, call()).await;
            assert!(answer.body_mut().frame().await.is_some(), "the first event comes while the answer goes on");
            assert_eq!(tool.streaming.get(), 1);
            drop(answer);
            for _ in 0..200 {
                if tool.streaming.get() == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(tool.streaming.get(), 0, "the connection to the tool is still open");
        })
        .await;
    }
}
