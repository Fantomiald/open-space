//! Snowkite's own calls to a connected tool (server/tool-calls.ts), as an MCP client (Streamable HTTP): what the mods show
//! of it and the name of a connection go through here, with the connection the user already made, so no key is pasted.
//! A session with the tool is opened at the first call and kept for the next ones; the tool ending it opens another.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared::types::Secret;
use tokio::time::timeout;

use super::connections::Connections;
use super::http::{Answer, Unreachable};
use super::relay::{Unreached, reach};
use super::sign_in::{CLIENT_NAME, PROTOCOL};
use crate::base::json::{self, Json, as_array, as_json, as_string};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ANSWER: usize = 8 * 1024 * 1024;
const MAX_PAGES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    SignedOut,
    Unreachable,
    /// the tool answered no, `message` in its words
    Refused,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallError {
    pub reason: Reason,
    pub message: String,
}

fn failed(reason: Reason) -> ToolCallError {
    ToolCallError { reason, message: String::new() }
}

impl From<Unreached> for ToolCallError {
    fn from(why: Unreached) -> Self {
        failed(if why == Unreached::SignedOut { Reason::SignedOut } else { Reason::Unreachable })
    }
}

#[derive(Default)]
struct Session {
    id: RefCell<Option<String>>,
    protocol: RefCell<String>,
    /// each tool with the arguments it takes, in the order listed
    tools: RefCell<Vec<(String, Vec<String>)>>,
}

type Opening = Shared<LocalBoxFuture<'static, Result<Rc<Session>, ToolCallError>>>;

/// The tool no longer knows the session.
struct Ended;

#[derive(Clone)]
pub struct ToolCalls(Rc<Calls>);

struct Calls {
    connections: Rc<Connections>,
    sessions: RefCell<HashMap<String, Opening>>,
    count: Cell<u64>,
}

impl ToolCalls {
    pub fn new(connections: Rc<Connections>) -> Self {
        Self(Rc::new(Calls { connections, sessions: RefCell::default(), count: Cell::default() }))
    }

    /// The names of what the tool lets this connection do.
    pub async fn names(&self, connection: &str) -> Result<Vec<String>, ToolCallError> {
        let session = self.session(connection).await?;
        let names = session.tools.borrow().iter().map(|(name, _)| name.clone()).collect();
        Ok(names)
    }

    /// Whether the tool's `name` takes this argument: what a service adds to its tools is used only once it is there.
    pub async fn takes(&self, connection: &str, name: &str, argument: &str) -> Result<bool, ToolCallError> {
        let session = self.session(connection).await?;
        let takes = session.tools.borrow().iter().any(|(own, inputs)| own == name && inputs.iter().any(|input| input == argument));
        Ok(takes)
    }

    /// What the tool's `name` gives, as JSON. `prose`: words instead of JSON are nothing to say, not a refusal.
    pub async fn call(&self, connection: &str, name: &str, args: Value, prose: bool) -> Result<Value, ToolCallError> {
        let params = json!({ "name": name, "arguments": args });
        let opened = self.opening(connection);
        let session = opened.clone().await?;
        let result = match self.0.ask(connection, "tools/call", params.clone(), &session).await? {
            Ok(result) => result,
            Err(Ended) => {
                if self.0.sessions.borrow().get(connection).is_some_and(|current| current.ptr_eq(&opened)) {
                    self.forget(connection);
                }
                let session = self.session(connection).await?;
                self.0.ask(connection, "tools/call", params, &session).await?.map_err(|Ended| failed(Reason::Unreachable))?
            }
        };
        let text: Vec<&str> = as_array(&result["content"]).iter().filter(|part| part["type"] == "text").map(|part| as_string(&part["text"], "")).collect();
        let text = text.join("\n");
        if result["isError"] == true {
            return Err(ToolCallError { reason: Reason::Refused, message: text });
        }
        if result["structuredContent"].is_object() {
            return Ok(result["structuredContent"].clone());
        }
        match json::parse(&text) {
            Some(Value::Array(items)) => Ok(json!({ "items": items })),
            Some(Value::Object(said)) => Ok(said.into()),
            Some(_) => Ok(Value::Object(Json::new())),
            None if prose => Ok(Value::Object(Json::new())),
            None => Err(failed(Reason::Refused)),
        }
    }

    /// The user signed in again, or signed out: what the tool allows may have changed.
    pub fn forget(&self, connection: &str) {
        self.0.sessions.borrow_mut().remove(connection);
    }

    fn opening(&self, connection: &str) -> Opening {
        if let Some(known) = self.0.sessions.borrow().get(connection) {
            return known.clone();
        }
        let (calls, asked) = (self.0.clone(), connection.to_owned());
        let opening = async move {
            let opened = calls.open(&asked).await;
            // a failed opening is not kept
            if opened.is_err() {
                calls.sessions.borrow_mut().remove(&asked);
            }
            opened
        };
        let opening = opening.boxed_local().shared();
        self.0.sessions.borrow_mut().insert(connection.to_owned(), opening.clone());
        opening
    }

    async fn session(&self, connection: &str) -> Result<Rc<Session>, ToolCallError> {
        self.opening(connection).await
    }
}

impl Calls {
    async fn open(&self, connection: &str) -> Result<Rc<Session>, ToolCallError> {
        let session = Rc::new(Session::default());
        PROTOCOL.clone_into(&mut session.protocol.borrow_mut());
        let params = json!({ "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": CLIENT_NAME, "version": "1" } });
        let hello = self.ask(connection, "initialize", params, &session).await?.map_err(|Ended| failed(Reason::Unreachable))?;
        if let Some(protocol) = hello["protocolVersion"].as_str().filter(|protocol| !protocol.is_empty()) {
            protocol.clone_into(&mut session.protocol.borrow_mut());
        }
        self.post(connection, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &session).await?;
        let mut cursor = String::new();
        for _ in 0..MAX_PAGES {
            let params = if cursor.is_empty() { json!({}) } else { json!({ "cursor": cursor }) };
            let found = self.ask(connection, "tools/list", params, &session).await?.map_err(|Ended| failed(Reason::Unreachable))?;
            for tool in as_array(&found["tools"]).iter().filter(|tool| tool.is_object()) {
                let inputs = as_json(&tool["inputSchema"]["properties"]).keys().cloned().collect();
                session.tools.borrow_mut().push((as_string(&tool["name"], "").to_owned(), inputs));
            }
            as_string(&found["nextCursor"], "").clone_into(&mut cursor);
            if cursor.is_empty() {
                break;
            }
        }
        Ok(session)
    }

    async fn post(&self, connection: &str, message: &Value, session: &Session) -> Result<Answer, ToolCallError> {
        let url = self.connections.url_of(connection).ok_or_else(|| failed(Reason::SignedOut))?;
        let body = json::stringify(message).into_bytes();
        let protocol = (message["method"] != "initialize").then(|| session.protocol.borrow().clone());
        let id = session.id.borrow().clone();
        let web = self.connections.web();
        let send = |token: Option<Secret>| {
            let (web, url, body, protocol, id) = (web.clone(), url.clone(), body.clone(), protocol.clone(), id.clone());
            let opening = self.connections.headers_of(connection, token.as_ref());
            async move {
                let mut headers = vec![("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
                headers.extend(opening.iter().map(|(name, value)| (name.as_str(), value.as_str())));
                headers.extend(protocol.as_deref().map(|protocol| ("mcp-protocol-version", protocol)));
                headers.extend(id.as_deref().map(|id| ("mcp-session-id", id)));
                timeout(TIMEOUT, web.send("POST", &url, &headers, body)).await.unwrap_or(Err(Unreachable))
            }
        };
        Ok(reach(&self.connections, connection, send).await?)
    }

    /// The result of one request.
    async fn ask(&self, connection: &str, method: &str, params: Value, session: &Session) -> Result<Result<Value, Ended>, ToolCallError> {
        self.count.set(self.count.get() + 1);
        let id = self.count.get();
        let answer = self.post(connection, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }), session).await?;
        if answer.status == 404 && session.id.borrow().is_some() {
            return Ok(Err(Ended));
        }
        if !answer.ok() {
            return Err(failed(Reason::Unreachable));
        }
        if method == "initialize" {
            *session.id.borrow_mut() = Some(answer.header("mcp-session-id").to_owned()).filter(|id| !id.is_empty());
        }
        let reply = timeout(TIMEOUT, reply_to(id, answer)).await.ok().flatten().ok_or_else(|| failed(Reason::Unreachable))?;
        if reply["error"].is_object() {
            return Err(ToolCallError { reason: Reason::Refused, message: as_string(&reply["error"]["message"], "").to_owned() });
        }
        Ok(Ok(reply["result"].clone()))
    }
}

/// The answer to the request `id`: the body itself, or one of its events. No more is read once it came.
async fn reply_to(id: u64, mut answer: Answer) -> Option<Value> {
    let events = answer.header("content-type").to_lowercase().starts_with("text/event-stream");
    let mut held: Vec<u8> = Vec::new();
    let mut size = 0;
    loop {
        let frame = answer.body.frame().await;
        let done = frame.is_none();
        if let Some(frame) = frame
            && let Some(data) = frame.ok()?.data_ref()
        {
            size += data.len();
            held.extend_from_slice(data);
        }
        if size > MAX_ANSWER {
            return None;
        }
        if events {
            // whole lines alone are read as text: a frame may end inside a letter, a line's end never does
            let whole = if done { held.len() } else { held.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1) };
            let mut text = String::from_utf8_lossy(&held[..whole]).replace("\r\n", "\n");
            if done {
                text.push_str("\n\n");
            }
            let mut blocks: Vec<&str> = text.split("\n\n").collect();
            let rest = [blocks.pop().unwrap_or_default().as_bytes(), &held[whole..]].concat();
            for block in blocks {
                let data: Vec<&str> = block.split('\n').filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect();
                if let Some(found) = json::parse(&data.join("\n")).filter(|found| found["id"] == id) {
                    return Some(found);
                }
            }
            held = rest;
        }
        if done {
            return match events {
                true => None,
                false => json::parse(&String::from_utf8_lossy(&held)),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::task::spawn_local;

    use super::*;
    use crate::base::environment::Environment;
    use crate::tools::connections::tests::{connected, local};
    use crate::tools::http::Web;

    /// a frame that ends in the middle of an accented letter, or of a line's end, changes nothing of what is read
    #[tokio::test]
    async fn keeps_a_letter_cut_between_two_frames() {
        local(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());
            spawn_local(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let _ = socket.read(&mut [0; 4096]).await;
                socket.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n").await.unwrap();
                let event = "data: {\"id\":1,\"result\":\"Jérôme\"}\r\n\r\n".as_bytes();
                // inside "é" (C3 A9), then between the two bytes of the first end of line
                let letter = event.iter().position(|byte| *byte == 0xC3).unwrap() + 1;
                let line = event.iter().position(|byte| *byte == b'\r').unwrap() + 1;
                for part in [&event[..letter], &event[letter..line], &event[line..]] {
                    socket.write_all(format!("{:x}\r\n", part.len()).as_bytes()).await.unwrap();
                    socket.write_all(part).await.unwrap();
                    socket.write_all(b"\r\n").await.unwrap();
                    socket.flush().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                socket.write_all(b"0\r\n\r\n").await.unwrap();
            });
            let answer = Web::new(&Environment::new()).send("GET", &url, &[], Vec::new()).await.unwrap();
            assert_eq!(reply_to(1, answer).await.unwrap()["result"], "Jérôme");
        })
        .await;
    }

    #[tokio::test]
    async fn opens_one_session_for_them_all_whether_the_answers_are_json_or_events() {
        for events in [false, true] {
            local(async {
                let (tool, all, id) = connected().await;
                tool.set(|how| (how.rpc, how.events) = (true, events));
                let calls = ToolCalls::new(all.connections.clone());
                let (first, second) = tokio::join!(calls.call(&id, "x", json!({ "n": 1 }), false), calls.call(&id, "text", json!({}), false));
                assert_eq!((first, second), (Ok(json!({ "got": { "n": 1 } })), Ok(json!({ "in": "text" }))));
                assert_eq!(calls.names(&id).await, Ok(vec!["a".to_owned(), "b".to_owned()]));
                assert_eq!(calls.takes(&id, "a", "n").await, Ok(true));
                assert_eq!(calls.takes(&id, "b", "n").await, Ok(false));
                assert_eq!(tool.sessions.get(), 1, "one session for them all");
            })
            .await;
        }
    }

    #[tokio::test]
    async fn opens_another_when_the_tool_ended_it() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.rpc = true);
            let calls = ToolCalls::new(all.connections.clone());
            calls.call(&id, "x", json!({}), false).await.unwrap();
            tool.live.borrow_mut().clear();
            assert_eq!(calls.call(&id, "x", json!({ "n": 2 }), false).await, Ok(json!({ "got": { "n": 2 } })));
            assert_eq!(tool.sessions.get(), 2);
        })
        .await;
    }

    #[tokio::test]
    async fn renews_a_refused_token_once_then_says_the_connection_is_lost() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.rpc = true);
            let calls = ToolCalls::new(all.connections.clone());
            tool.valid.borrow_mut().clear();
            assert_eq!(calls.call(&id, "x", json!({}), false).await, Ok(json!({ "got": {} })));
            tool.valid.borrow_mut().clear();
            tool.set(|how| how.refuses_renewal = true);
            let lost = calls.call(&id, "x", json!({}), false).await.unwrap_err();
            assert_eq!(lost.reason, Reason::SignedOut);
        })
        .await;
    }

    #[tokio::test]
    async fn gives_the_tools_own_words_when_it_refuses() {
        local(async {
            let (tool, all, id) = connected().await;
            tool.set(|how| how.rpc = true);
            let calls = ToolCalls::new(all.connections.clone());
            let refused = calls.call(&id, "no", json!({}), false).await.unwrap_err();
            assert_eq!((refused.reason, refused.message.as_str()), (Reason::Refused, "not allowed"));
            assert_eq!(calls.call("0000000000000000", "x", json!({}), false).await.unwrap_err().reason, Reason::SignedOut);
            assert_eq!(calls.call(&id, "words", json!({}), false).await.unwrap_err().reason, Reason::Refused);
            assert_eq!(calls.call(&id, "words", json!({}), true).await, Ok(json!({})));
        })
        .await;
    }
}
