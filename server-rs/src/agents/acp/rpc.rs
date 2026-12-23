//! JSON-RPC 2.0 over the agent's stdin and stdout, one message a line, as the SDK of the old server spoke it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{AbortHandle, spawn_local, yield_now};

use crate::base::{json, text};

/// The longest line an agent may write: past it, something is wrong with it, and its memory is not ours to fill.
const MAX_LINE: usize = 32 * 1024 * 1024;

pub(super) const PARSE_ERROR: i64 = -32700;
pub(super) const INVALID_REQUEST: i64 = -32600;
pub(super) const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const INVALID_PARAMS: i64 = -32602;

/// Why a request to an agent has no answer.
#[derive(Debug, Clone, PartialEq)]
pub enum AcpError {
    /// the agent answered with an error
    Agent { code: i64, message: String, data: Value },
    /// it asks the user to sign in
    SignedOut,
    /// the agent is gone, or its connection: why
    Gone(String),
}

impl fmt::Display for AcpError {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            AcpError::Agent { message, .. } => out.write_str(message),
            AcpError::SignedOut => out.write_str("signed out"),
            AcpError::Gone(why) => out.write_str(why),
        }
    }
}

impl std::error::Error for AcpError {}

/// How a request of the agent is answered.
pub(super) enum Reply {
    Now(Result<Value, AcpError>),
    /// once the user said
    Later(LocalBoxFuture<'static, Value>),
}

/// What the agent asks and tells. Both are called in the order the lines came, before the next one is read.
pub(super) trait Incoming {
    fn request(&self, method: &str, params: Value) -> Reply;
    fn notification(&self, method: &str, params: Value);
}

type Pending = Box<dyn FnOnce(Result<Value, AcpError>)>;

pub(super) struct Rpc {
    /// None once closed
    lines: RefCell<Option<mpsc::UnboundedSender<String>>>,
    pending: RefCell<BTreeMap<u64, Pending>>,
    next_id: Cell<u64>,
    /// why the connection is closed, once it is
    closed: RefCell<Option<String>>,
    reader: RefCell<Option<AbortHandle>>,
}

impl Rpc {
    /// Must run inside a `LocalSet`.
    pub fn connect(reader: Box<dyn AsyncRead + Unpin>, mut writer: Box<dyn AsyncWrite + Unpin>, incoming: Rc<dyn Incoming>) -> Rc<Rpc> {
        let (lines, mut queued) = mpsc::unbounded_channel::<String>();
        let rpc = Rc::new(Rpc { lines: RefCell::new(Some(lines)), pending: RefCell::default(), next_id: Cell::new(0), closed: RefCell::new(None), reader: RefCell::new(None) });
        let writing = rpc.clone();
        spawn_local(async move {
            while let Some(line) = queued.recv().await {
                if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                    return writing.close();
                }
            }
            // the writer is dropped here: the agent reads the end of its input
        });
        let reading = rpc.clone();
        let task = spawn_local(async move {
            let mut reader = BufReader::new(reader);
            let mut line = Vec::new();
            let why = loop {
                match read_line(&mut reader, &mut line).await {
                    Ok(true) => reading.receive(&line, &incoming),
                    Ok(false) => break None,
                    Err(error) => break Some(error.to_string()),
                }
                if reading.closed.borrow().is_some() {
                    return;
                }
                line.clear();
                // what one message set in motion goes on before the next is read
                yield_now().await;
            };
            reading.shut(why);
        });
        *rpc.reader.borrow_mut() = Some(task.abort_handle());
        rpc
    }

    /// Sends a request now. `then` runs on its answer before the next message is read, so that what it sets is there for
    /// what follows; it is dropped, and the receiver told, when the connection closes first.
    pub fn request<T: 'static>(&self, method: &str, params: Value, then: impl FnOnce(Result<Value, AcpError>) -> T + 'static) -> oneshot::Receiver<T> {
        let (told, answer) = oneshot::channel();
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        if self.closed.borrow().is_none() {
            let pending: Pending = Box::new(move |result| {
                let _ = told.send(then(result));
            });
            self.pending.borrow_mut().insert(id, pending);
            self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        }
        answer
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    pub fn closed_reason(&self) -> String {
        self.closed.borrow().clone().unwrap_or_else(|| "ACP connection closed".to_owned())
    }

    /// Nothing more is read nor sent, and what waits is told.
    pub fn close(&self) {
        self.shut(None);
    }

    fn shut(&self, why: Option<String>) {
        if self.closed.borrow().is_some() {
            return;
        }
        *self.closed.borrow_mut() = Some(why.unwrap_or_else(|| "ACP connection closed".to_owned()));
        self.lines.borrow_mut().take();
        if let Some(reader) = self.reader.borrow_mut().take() {
            reader.abort();
        }
        let pending = std::mem::take(&mut *self.pending.borrow_mut());
        drop(pending);
    }

    fn send(&self, message: &Value) {
        if let Some(lines) = self.lines.borrow().as_ref() {
            let _ = lines.send(format!("{}\n", json::stringify(message)));
        }
    }

    fn respond(&self, id: &Value, result: Result<Value, AcpError>) {
        let mut answer = json!({ "jsonrpc": "2.0", "id": id });
        match result {
            Ok(result) => answer["result"] = result,
            Err(AcpError::Agent { code, message, data }) => {
                answer["error"] = json!({ "code": code, "message": message });
                if !data.is_null() {
                    answer["error"]["data"] = data;
                }
            }
            Err(error) => answer["error"] = json!({ "code": -32603, "message": error.to_string() }),
        }
        self.send(&answer);
    }

    /// An error about a line whose request cannot be told.
    fn refuse(&self, code: i64, message: &str) {
        self.respond(&Value::Null, Err(AcpError::Agent { code, message: message.to_owned(), data: Value::Null }));
    }

    fn receive(self: &Rc<Self>, line: &[u8], incoming: &Rc<dyn Incoming>) {
        let line = String::from_utf8_lossy(line);
        let line = text::trim(&line);
        if line.is_empty() {
            return;
        }
        let mut message = match json::parse(line) {
            None => return self.refuse(PARSE_ERROR, "Parse error"),
            Some(Value::Object(message)) => message,
            // ACP does not use JSON-RPC batches
            Some(Value::Array(_)) => return self.refuse(INVALID_REQUEST, "Invalid request: JSON-RPC batches are not supported"),
            Some(_) => return self.refuse(INVALID_REQUEST, "Invalid request"),
        };
        let versioned = message.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
        let params = message.remove("params").unwrap_or(Value::Null);
        let id = message.get("id").cloned();
        match message.get("method").and_then(Value::as_str) {
            Some(method) if versioned => match id {
                None => incoming.notification(method, params),
                Some(id @ (Value::Null | Value::String(_) | Value::Number(_))) => match incoming.request(method, params) {
                    Reply::Now(result) => self.respond(&id, result),
                    Reply::Later(result) => {
                        let rpc = self.clone();
                        spawn_local(async move { rpc.respond(&id, Ok(result.await)) });
                    }
                },
                Some(_) => self.refuse(INVALID_REQUEST, "Invalid request"),
            },
            // an answer, even a broken one, is never answered
            None if !message.contains_key("method") && ["id", "result", "error"].iter().any(|key| message.contains_key(*key)) => {
                let waiting = id.as_ref().and_then(Value::as_u64).and_then(|id| self.pending.borrow_mut().remove(&id));
                if let Some(then) = waiting {
                    then(answer(versioned, message));
                }
            }
            _ => self.refuse(INVALID_REQUEST, "Invalid request"),
        }
    }
}

/// What the answer to a request of ours says.
fn answer(versioned: bool, mut message: json::Json) -> Result<Value, AcpError> {
    let (result, error) = (message.remove("result"), message.remove("error"));
    let said = error.as_ref().and_then(|error| Some((error.get("code")?.as_i64()?, error.get("message")?.as_str()?)));
    match (versioned, result, said) {
        (true, Some(result), None) if error.is_none() => Ok(result),
        (true, None, Some((code, text))) => {
            Err(AcpError::Agent { code, message: text.to_owned(), data: error.as_ref().and_then(|error| error.get("data")).cloned().unwrap_or_default() })
        }
        _ => Err(AcpError::Agent { code: INVALID_REQUEST, message: "Invalid request".to_owned(), data: Value::Null }),
    }
}

/// The next line into `line`, without its end; false once there is none left.
async fn read_line(reader: &mut (impl AsyncBufRead + Unpin), line: &mut Vec<u8>) -> io::Result<bool> {
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(!line.is_empty());
        }
        let end = available.iter().position(|&byte| byte == b'\n');
        let taken = end.unwrap_or(available.len());
        if line.len() + taken > MAX_LINE {
            return Err(io::Error::other(format!("Incoming ACP data exceeds the configured {MAX_LINE} byte limit")));
        }
        line.extend_from_slice(&available[..taken]);
        reader.consume(taken + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(true);
        }
    }
}
