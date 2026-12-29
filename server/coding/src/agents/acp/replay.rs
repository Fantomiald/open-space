//! A recorded agent (server/fixtures/acp-*.jsonl) played back to a connection: what it says in its order, each of its
//! answers to the request of the client it answers.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};
use tokio::task::yield_now;

use super::transport::{Transport, exited};
use crate::base;

/// What the client told the recorded agent.
#[derive(Clone, Default)]
pub struct Played {
    /// its requests and notifications
    pub sent: Rc<RefCell<Vec<Value>>>,
    /// its answers to the agent's requests
    pub answers: Rc<RefCell<Vec<Value>>>,
    done: Rc<Cell<bool>>,
}

impl Played {
    /// Waits until the whole recording was played; false when the client did not say what it recorded.
    pub async fn whole(&self) -> bool {
        for _ in 0..2000 {
            if self.done.get() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    }

    pub fn methods(&self) -> Vec<String> {
        self.sent.borrow().iter().filter_map(|message| message["method"].as_str().map(str::to_owned)).collect()
    }

    /// The parameters of the first message of this method the client sent.
    pub fn params(&self, method: &str) -> Value {
        self.sent.borrow().iter().find(|message| message["method"] == method).map_or(Value::Null, |message| message["params"].clone())
    }
}

/// The lines of a fixture, `rewrite` changing each before it is read (a path the test puts somewhere else).
pub fn recorded(fixture: &str, rewrite: impl Fn(&str) -> String) -> Vec<Value> {
    let text = std::fs::read_to_string(base::fixture(fixture)).expect("the fixture");
    text.trim().lines().map(|line| serde_json::from_str(&rewrite(line)).expect("a line of JSON")).collect()
}

pub fn replay(fixture: &str) -> (Transport, Played) {
    play(recorded(fixture, str::to_owned))
}

/// Must run inside a `LocalSet`.
pub fn play(recording: Vec<Value>) -> (Transport, Played) {
    let (client, agent) = tokio::io::duplex(1 << 16);
    let (reader, writer) = tokio::io::split(client);
    let (heard, mut said) = tokio::io::split(agent);
    let (say, mut to_say) = mpsc::unbounded_channel::<Value>();
    let (hear, mut inbox) = mpsc::unbounded_channel::<Value>();
    let played = Played::default();

    tokio::task::spawn_local(async move {
        while let Some(message) = to_say.recv().await {
            if said.write_all(format!("{message}\n").as_bytes()).await.is_err() {
                return;
            }
        }
    });
    tokio::task::spawn_local({
        let (played, say) = (played.clone(), say.clone());
        async move {
            let mut lines = BufReader::new(heard).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let message: Value = serde_json::from_str(&line).expect("the client writes JSON lines");
                // the fixtures were recorded before the bridge read the usage: it is refused here, the way an agent without it would
                if message["method"] == "quota/status" && message.get("id").is_some() {
                    let _ = say.send(json!({ "jsonrpc": "2.0", "id": message["id"], "error": { "code": -32601, "message": "no quota in this recording" } }));
                    continue;
                }
                if message.get("method").is_some() {
                    played.sent.borrow_mut().push(message.clone());
                }
                let _ = hear.send(message);
            }
        }
    });
    tokio::task::spawn_local({
        let played = played.clone();
        async move {
            let mut ids = HashMap::new();
            for line in recording {
                let message = &line["msg"];
                if line["dir"] == "in" {
                    let mut message = message.clone();
                    if message.get("method").is_none() && message.get("id").is_some() {
                        message["id"] = ids.get(&message["id"].to_string()).cloned().unwrap_or(Value::Null);
                    }
                    let _ = say.send(message);
                    yield_now().await;
                    continue;
                }
                if message.get("method").is_none() {
                    loop {
                        let Some(answer) = inbox.recv().await else { return };
                        if answer.get("method").is_none() {
                            played.answers.borrow_mut().push(answer);
                            break;
                        }
                    }
                    continue;
                }
                let notification = message.get("id").is_none();
                let request = loop {
                    let Some(request) = inbox.recv().await else { return };
                    let wanted = if notification {
                        request["method"] == message["method"] && request.get("id").is_none()
                    } else {
                        request.get("id").is_some() && request.get("method").is_some()
                    };
                    if wanted {
                        break request;
                    }
                };
                if notification {
                    continue;
                }
                if request["method"] != message["method"] {
                    let why = format!("replay expected {}, got {}", message["method"], request["method"]);
                    let _ = say.send(json!({ "jsonrpc": "2.0", "id": request["id"], "error": { "code": -32603, "message": why } }));
                    return;
                }
                ids.insert(message["id"].to_string(), request["id"].clone());
            }
            played.done.set(true);
            // the agent stays: what it was told later is still read
            std::future::pending::<()>().await;
        }
    });

    let (kill, killed) = oneshot::channel::<()>();
    let kill = RefCell::new(Some(kill));
    let transport = Transport {
        pid: None,
        reader: Box::new(reader),
        writer: Box::new(writer),
        exited: exited(async {
            match killed.await {
                Ok(()) => "killed".to_owned(),
                // the transport was dropped without being killed
                Err(_) => std::future::pending().await,
            }
        }),
        kill: Rc::new(move || {
            if let Some(kill) = kill.borrow_mut().take() {
                let _ = kill.send(());
            }
        }),
    };
    (transport, played)
}
