//! The servers run by a command, for every agent: Snowkite starts the command itself, one for each session, and answers at
//! the relay's address (Streamable HTTP) for it. No agent is handed the command's keys, nor sees them in a config.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt};
use http_body_util::StreamBody;
use hyper::body::Frame;
use hyper::header::HeaderValue;
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use shared::types::Secret;
use tokio::io::{AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, mpsc};
use tokio::task::spawn_local;
use tokio::time::{Instant, timeout};

use super::relay::{RelayedRequest, refuse};
use crate::agents::acp::transport::{Exited, spawn_transport};
use crate::agents::session::added::{find_program, on_node, unshimmed};
use crate::agents::specs::agents::AgentLaunch;
use crate::base::environment::Environment;
use crate::base::json;
use crate::base::lines::Lines;
use crate::i18n::st;
use crate::web::http::{Body, reply};

/// A command has this long to say hello: `npx` may have to fetch it first.
const HELLO_WITHIN: Duration = Duration::from_secs(120);
/// How long why it ended is waited for.
const WHY_WITHIN: Duration = Duration::from_secs(1);
/// One nobody asked anything for this long is stopped; the next call starts it again.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// What a client reads as an error of the server's own (JSON-RPC).
const UNANSWERED: i64 = -32001;
const PROTOCOL: &str = "2025-06-18";

/// What runs a server.
#[derive(Clone)]
pub struct LocalLaunch {
    pub program: String,
    pub args: Vec<String>,
    /// the variables of its own, kept with the keys
    pub variables: Vec<(String, Secret)>,
    pub base: Environment,
    pub node: Option<String>,
    pub cwd: PathBuf,
}

/// The program is not on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NotFound;

struct Running {
    writer: Mutex<Box<dyn AsyncWrite + Unpin>>,
    /// the answers waited for, by the id of the call; what the server says by itself goes with the last one asked
    waiting: RefCell<Vec<(String, mpsc::UnboundedSender<Value>)>>,
    exited: Exited,
    gone: Cell<bool>,
    kill: Rc<dyn Fn()>,
    used: Cell<Instant>,
}

impl Drop for Running {
    fn drop(&mut self) {
        (self.kill)();
    }
}

fn id_of(message: &Value) -> Option<String> {
    message.get("id").filter(|id| !id.is_null()).map(json::stringify)
}

impl Running {
    fn start(launch: &LocalLaunch) -> Result<Rc<Self>, NotFound> {
        let file = find_program(&launch.program, &launch.base).ok_or(NotFound)?;
        let mut env = launch.base.clone();
        env.extend(launch.variables.iter().map(|(name, value)| (name.clone(), value.expose().to_owned())));
        let masked = launch.variables.iter().map(|(_, value)| value.clone()).collect();
        let started = AgentLaunch { file: file.to_string_lossy().into_owned(), args: launch.args.clone(), env, masked };
        let started = on_node(unshimmed(started, cfg!(windows)), launch.node.as_deref());
        let transport = spawn_transport(&started.file, &started.args, &launch.cwd, &started.env, &started.masked);
        let running = Rc::new(Self {
            writer: Mutex::new(transport.writer),
            waiting: RefCell::default(),
            exited: transport.exited,
            gone: Cell::new(false),
            kill: transport.kill,
            used: Cell::new(Instant::now()),
        });
        let (reads, mut lines) = (Rc::downgrade(&running), Lines::new(BufReader::new(transport.reader)));
        spawn_local(async move {
            while let Ok(Some(line)) = lines.next().await {
                let Some(running) = reads.upgrade() else { return };
                if let Some(message) = json::parse(&line).filter(Value::is_object) {
                    running.hear(message);
                }
            }
            if let Some(running) = reads.upgrade() {
                running.gone.set(true);
                running.waiting.borrow_mut().clear();
            }
        });
        Ok(running)
    }

    fn hear(&self, message: Value) {
        let mut waiting = self.waiting.borrow_mut();
        let answer = message.get("method").is_none();
        let to = if answer { id_of(&message).and_then(|id| waiting.iter().position(|(asked, _)| *asked == id)) } else { waiting.len().checked_sub(1) };
        let Some(at) = to else { return };
        let _ = waiting[at].1.send(message);
        if answer {
            waiting.remove(at);
        }
    }

    async fn write(&self, message: &Value) -> bool {
        self.used.set(Instant::now());
        let line = format!("{}\n", json::stringify(message));
        let mut writer = self.writer.lock().await;
        writer.write_all(line.as_bytes()).await.is_ok() && writer.flush().await.is_ok()
    }

    /// Asks, and gives what comes until the answer, the answer included; it ends early when the command does.
    async fn ask(&self, message: &Value) -> mpsc::UnboundedReceiver<Value> {
        let (told, heard) = mpsc::unbounded_channel();
        if let Some(id) = id_of(message).filter(|_| !self.gone.get()) {
            self.waiting.borrow_mut().push((id.clone(), told));
            if !self.write(message).await {
                self.waiting.borrow_mut().retain(|(asked, _)| *asked != id);
            }
        }
        heard
    }

    /// Whether the server answered `hello`.
    async fn greet(&self, hello: &Value) -> bool {
        let answered = async {
            let mut heard = self.ask(hello).await;
            while let Some(message) = heard.recv().await {
                if message.get("method").is_none() {
                    return message.get("result").is_some();
                }
            }
            false
        };
        timeout(HELLO_WITHIN, answered).await.unwrap_or(false)
    }

    fn idle(&self) -> bool {
        self.waiting.borrow().is_empty() && self.used.get().elapsed() >= IDLE
    }
}

fn hello() -> Value {
    let client = json!({ "name": "Snowkite", "version": "1" });
    json!({ "jsonrpc": "2.0", "id": "snowkite-hello", "method": "initialize", "params": { "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": client } })
}

/// Starts a command once to hear it answer. Err: why it did not, its variables masked.
pub async fn try_out(launch: &LocalLaunch) -> Result<(), String> {
    let running = Running::start(launch).map_err(|NotFound| (st().tools.no_program)(&launch.program))?;
    if running.greet(&hello()).await {
        return Ok(());
    }
    Err((st().tools.no_hello)(&timeout(WHY_WITHIN, running.exited.clone()).await.unwrap_or_default()))
}

#[derive(Default)]
struct Place {
    running: Option<Rc<Running>>,
    /// how the agent said hello: said again when the command has to be started again under it
    hello: Option<Value>,
}

type Places = HashMap<(String, String), Rc<Mutex<Place>>>;

/// The commands under way, by session and connection.
#[derive(Default)]
pub struct Locals {
    places: RefCell<Places>,
}

/// What comes until the answer, which is an error in words when the command ended without one. The command is held
/// meanwhile: it is not stopped while an answer is read.
fn answered(running: Rc<Running>, heard: mpsc::UnboundedReceiver<Value>, id: Value, silent: String) -> impl Stream<Item = Value> {
    futures_util::stream::unfold((running, heard, false), move |(running, mut heard, done)| {
        let nothing = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": UNANSWERED, "message": silent } });
        async move {
            if done {
                return None;
            }
            let message = heard.recv().await.unwrap_or(nothing);
            let done = message.get("method").is_none();
            Some((message, (running, heard, done)))
        }
    })
}

fn events(messages: impl Stream<Item = Value> + 'static) -> Response<Body> {
    let frames = messages.map(|message| Ok::<_, std::io::Error>(Frame::data(Bytes::from(format!("event: message\ndata: {}\n\n", json::stringify(&message))))));
    let mut response = reply::with_body(StatusCode::OK, Box::pin(StreamBody::new(frames)));
    response.headers_mut().insert("content-type", HeaderValue::from_static("text/event-stream"));
    response.headers_mut().insert("cache-control", HeaderValue::from_static("no-store"));
    response
}

impl Locals {
    fn place(&self, session: &str, connection: &str) -> Rc<Mutex<Place>> {
        self.places.borrow_mut().entry((session.to_owned(), connection.to_owned())).or_default().clone()
    }

    pub async fn relay(&self, session: &str, connection: &str, name: &str, launch: &LocalLaunch, request: RelayedRequest) -> Response<Body> {
        match request.method.as_str() {
            "POST" => {}
            "DELETE" => {
                self.places.borrow_mut().remove(&(session.to_owned(), connection.to_owned()));
                return reply::empty(StatusCode::OK);
            }
            _ => return reply::empty(StatusCode::METHOD_NOT_ALLOWED),
        }
        let Some(message) = serde_json::from_slice::<Value>(&request.body).ok().filter(Value::is_object) else { return reply::empty(StatusCode::BAD_REQUEST) };
        let place = self.place(session, connection);
        let running = {
            let mut place = place.lock().await;
            let greets = message["method"] == "initialize";
            if greets {
                *place = Place { running: None, hello: Some(message.clone()) };
            }
            let there = place.running.clone().filter(|running| !running.gone.get());
            if let Some(running) = there {
                running
            } else {
                let Ok(running) = Running::start(launch) else { return refuse(&request, &(st().tools.no_program)(&launch.program)) };
                if !greets {
                    // stopped since: the agent does not know, and goes on as before
                    let hello = place.hello.clone().unwrap_or_else(hello);
                    if !running.greet(&hello).await || !running.write(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await {
                        return refuse(&request, &(st().tools.unreachable)(name));
                    }
                }
                place.running = Some(running.clone());
                running
            }
        };
        if message.get("method").is_none() || id_of(&message).is_none() {
            let written = running.write(&message).await;
            return reply::empty(if written { StatusCode::ACCEPTED } else { StatusCode::BAD_GATEWAY });
        }
        let heard = running.ask(&message).await;
        events(answered(running, heard, message["id"].clone(), (st().tools.unreachable)(name)))
    }

    /// Stops those nobody used for a while, and those `kept` says no to.
    pub fn sweep(&self, kept: impl Fn(&str, &str) -> bool) {
        self.places.borrow_mut().retain(|(session, connection), place| {
            if !kept(session, connection) {
                return false;
            }
            if let Ok(mut place) = place.try_lock()
                && place.running.as_ref().is_some_and(|running| running.idle())
            {
                place.running = None;
            }
            true
        });
    }

    pub fn stop(&self) {
        self.places.borrow_mut().clear();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use http_body_util::BodyExt;

    use super::*;
    use crate::base::environment;
    use crate::tools::connections::tests::local;

    /// A server that notifies, says how long its key is, and ends when told to.
    const SERVER: &str = r"
        const say = (message) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...message }) + '\n');
        let greeted = false;
        require('readline').createInterface({ input: process.stdin }).on('line', (line) => {
            const { id, method } = JSON.parse(line);
            if (method === 'initialize') { greeted = true; say({ id, result: { serverInfo: { name: 'fake' } } }); }
            if (method === 'tools/list') { say({ method: 'notifications/progress' }); say({ id, result: { greeted, key: process.env.API_KEY.length, pid: process.pid } }); }
            if (method === 'leave') process.exit(1);
        });
    ";

    fn launch(script: &str) -> LocalLaunch {
        LocalLaunch {
            program: "node".to_owned(),
            args: vec!["-e".to_owned(), script.to_owned()],
            variables: vec![("API_KEY".to_owned(), Secret::from("made-up".to_owned()))],
            base: environment::current(),
            node: None,
            cwd: std::env::temp_dir(),
        }
    }

    async fn ask(locals: &Locals, method: &str) -> (StatusCode, Vec<Value>) {
        let mut message = json!({ "jsonrpc": "2.0", "method": method });
        if !method.starts_with("notifications/") {
            message["id"] = json!(7);
        }
        let request = RelayedRequest { method: "POST".to_owned(), headers: Vec::new(), body: message.to_string().into_bytes() };
        let answer = locals.relay("s1", "c1", "mine", &launch(SERVER), request).await;
        let status = answer.status();
        let text = String::from_utf8(answer.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        (status, text.lines().filter_map(|line| json::parse(line.strip_prefix("data: ")?)).collect())
    }

    #[tokio::test]
    async fn answers_for_a_command_and_starts_it_again_under_the_agent() {
        local(async {
            let locals = Locals::default();
            assert_eq!(ask(&locals, "initialize").await.1[0]["result"]["serverInfo"]["name"], "fake");
            assert_eq!(ask(&locals, "notifications/initialized").await, (StatusCode::ACCEPTED, Vec::new()));
            let (_, said) = ask(&locals, "tools/list").await;
            assert_eq!((&said[0]["method"], &said[1]["id"], &said[1]["result"]["key"]), (&json!("notifications/progress"), &json!(7), &json!(7)));
            let (_, left) = ask(&locals, "leave").await;
            assert_eq!(left[0]["error"]["message"], (st().tools.unreachable)("mine"));
            let (_, again) = ask(&locals, "tools/list").await;
            assert_eq!(again[1]["result"]["greeted"], true, "greeted again without the agent");
            assert_ne!(again[1]["result"]["pid"], said[1]["result"]["pid"]);
            locals.sweep(|_, _| false);
            assert!(locals.places.borrow().is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn says_why_a_command_does_not_answer_without_its_keys() {
        local(async {
            assert_eq!(try_out(&launch(SERVER)).await, Ok(()));
            let why = try_out(&launch("process.stderr.write('bad key ' + process.env.API_KEY); process.exit(3)")).await.unwrap_err();
            assert!(why.contains("bad key ***") && !why.contains("made-up"), "{why}");
            let missing = LocalLaunch { program: "no-such-program-here".to_owned(), ..launch("") };
            assert_eq!(try_out(&missing).await, Err((st().tools.no_program)("no-such-program-here")));
        })
        .await;
    }
}
