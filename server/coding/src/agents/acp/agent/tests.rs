use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use agent_client_protocol_schema::v1::{
    ContentBlock, CreateElicitationRequest, CreateElicitationResponse, McpServer, PermissionOptionKind, RequestPermissionRequest, RequestPermissionResponse, SessionUpdate,
    ToolCallUpdate, ToolKind,
};
use futures_util::future::{FutureExt, LocalBoxFuture};
use serde_json::{Value, json};
use shared::types::{Num, ToolOutput, WorkerLimit};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::task::LocalSet;
use tokio::time::timeout;

use super::*;
use crate::agents::acp::calls::{call_paths, inside_folder};
use crate::agents::acp::lines::{acp_mcp_servers, choose, input_of};
use crate::agents::acp::options::{option_choices, pick_mode};
use crate::agents::acp::pictures::PictureRef;
use crate::agents::acp::replay::{Played, play, recorded, replay};
use crate::agents::acp::rules::{AskedCall, allowed_by_rules};
use crate::agents::acp::transport::{Transport, exited, spawn_transport};
use crate::agents::specs::agents::Images;
use crate::base::environment;
use crate::files::guard::paths::real_path;

type Allow = Box<dyn Fn(&ToolCallUpdate) -> bool>;

/// What a session or a run hears from its agent, kept.
#[derive(Default)]
struct Host {
    events: RefCell<Vec<WorkerEvent>>,
    updates: RefCell<Vec<SessionUpdate>>,
    calls: RefCell<Vec<(String, bool)>>,
    partials: RefCell<Vec<String>>,
    quotas: RefCell<Vec<Vec<WorkerLimit>>>,
    /// none: it refuses, as a run with no policy would
    allow: Option<Allow>,
    /// a session: the user answers its permission requests with these, in order
    user: Option<RefCell<VecDeque<Value>>>,
    /// the permission requests put to the user, each with the call as known
    asked: RefCell<Vec<(RequestPermissionRequest, ToolCallUpdate)>>,
    /// a session: the answer to a question of the agent
    question: Option<Value>,
    questions: RefCell<Vec<CreateElicitationRequest>>,
}

impl Host {
    fn allowing(allow: impl Fn(&ToolCallUpdate) -> bool + 'static) -> Self {
        Host { allow: Some(Box::new(allow)), ..Host::default() }
    }

    fn acts(&self) -> Vec<(String, String)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::Act { tool, detail, .. } => Some((tool.clone(), detail.clone())),
                _ => None,
            })
            .collect()
    }

    fn dones(&self) -> Vec<(String, bool)> {
        self.events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::ActDone { id, ok, .. } => Some((id.clone(), *ok)),
                _ => None,
            })
            .collect()
    }

    fn says(&self) -> Vec<String> {
        self.events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::Say { text } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }
}

impl AcpHost for Host {
    fn activity(&self, event: WorkerEvent) {
        self.events.borrow_mut().push(event);
    }
    fn output(&self, text: &str) -> Option<ToolOutput> {
        (!text.trim().is_empty()).then(|| ToolOutput {
            lines: text.trim_end().split('\n').map(str::to_owned).collect(),
            total: Num(text.trim_end().split('\n').count() as f64),
            read: false,
            image: None,
            end: None,
            tests: None,
        })
    }
    fn allow(&self, call: &ToolCallUpdate) -> bool {
        self.allow.as_ref().is_some_and(|allow| allow(call))
    }
    fn asks_user(&self) -> bool {
        self.user.is_some()
    }
    fn permission(&self, request: RequestPermissionRequest, call: ToolCallUpdate) -> LocalBoxFuture<'static, RequestPermissionResponse> {
        self.asked.borrow_mut().push((request, call));
        let answer = self.user.as_ref().and_then(|user| user.borrow_mut().pop_front()).expect("an answer for each request");
        async { serde_json::from_value(answer).expect("a recorded answer") }.boxed_local()
    }
    fn call(&self, id: &str, call: &Call) {
        self.calls.borrow_mut().push((id.to_owned(), call.done));
    }
    fn partial(&self, text: &str) {
        self.partials.borrow_mut().push(text.to_owned());
    }
    fn update(&self, update: SessionUpdate) {
        self.updates.borrow_mut().push(update);
    }
    fn asks_questions(&self) -> bool {
        self.question.is_some()
    }
    fn elicitation(&self, request: CreateElicitationRequest) -> LocalBoxFuture<'static, CreateElicitationResponse> {
        self.questions.borrow_mut().push(request);
        let answer = self.question.clone().expect("an answer");
        async { serde_json::from_value(answer).expect("an answer to a question") }.boxed_local()
    }
    fn quota(&self, limits: Vec<WorkerLimit>) {
        self.quotas.borrow_mut().push(limits);
    }
}

const CLIENT: (&str, &str) = ("Snowkite", "test");

fn agent(transport: Transport, cwd: &str, host: &Rc<Host>) -> AcpAgent {
    drawing(transport, cwd, host, None)
}

/// An agent that makes pictures.
fn drawing(transport: Transport, cwd: &str, host: &Rc<Host>, images: Option<Images>) -> AcpAgent {
    let client = ClientInfo { name: CLIENT.0.to_owned(), version: CLIENT.1.to_owned() };
    AcpAgent::new(transport, AgentSetup { cwd: PathBuf::from(cwd), client, images, usage: None, host: host.clone() })
}

async fn run<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(timeout(Duration::from_secs(60), test)).await.expect("nothing waits for ever")
}

fn text(said: &str) -> Vec<ContentBlock> {
    vec![serde_json::from_value(json!({ "type": "text", "text": said })).unwrap()]
}

/// A run's policy for a task: it writes inside its folder only, and runs nothing that asks.
fn task_policy(cwd: &str) -> impl Fn(&ToolCallUpdate) -> bool + 'static {
    let cwd = PathBuf::from(cwd);
    move |call| {
        let paths = call_paths(&call.fields);
        call.fields.kind == Some(ToolKind::Edit) && !paths.is_empty() && paths.iter().all(|path| inside_folder(&cwd, path))
    }
}

/// a task maps tool calls to act and act_done, messages to say, and reports the files it changed
#[tokio::test]
async fn a_task_maps_tool_calls_to_act_and_act_done_messages_to_say() {
    run(async {
        let (transport, played) = replay("acp-codex-task.jsonl");
        let host = Rc::new(Host::allowing(task_policy("/work/task-dir")));
        let agent = agent(transport, "/work/task-dir", &host);
        let session = agent.open(OpenOptions::default()).await.unwrap();
        assert!(agent.set_mode(&session, "workspace-write").await.unwrap());
        assert_eq!(agent.prompt(text("Create a file named note.txt containing the word hi."), false).await.unwrap(), "end_turn");
        assert!(played.whole().await);
        assert_eq!(played.methods()[..5], ["initialize", "auth/status", "session/new", "session/set_config_option", "session/prompt"]);
        let mode = played.params("session/set_config_option");
        assert_eq!((&mode["configId"], &mode["value"]), (&json!("mode"), &json!("workspace-write")));
        let initialize = played.params("initialize");
        assert_eq!(
            initialize,
            json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false }, "clientInfo": { "name": "Snowkite", "version": "test" } })
        );
        let id = "exec-2701a01b-6296-4ea5-b35f-09960ed45990".to_owned();
        let events = host.events.borrow().clone();
        assert!(events.contains(&WorkerEvent::Act { id: id.clone(), tool: "Edit".into(), detail: "note.txt".into() }));
        assert!(events.contains(&WorkerEvent::ActDone { id, ok: true, output: None, pictures: vec![] }));
        assert_eq!((host.acts().len(), host.dones().len()), (1, 1));
        assert_eq!(host.says(), ["I’ll create `note.txt` with the requested content.", "Created `note.txt` containing “hi.”"]);
        assert_eq!(agent.report(), "Created `note.txt` containing “hi.”");
        assert_eq!(agent.files(), ["note.txt"]);
        assert_eq!(agent.denied(), 0);
        assert!(agent.cost().is_none(), "codex-acp sends usage_update without a cost");
        assert!(host.partials.borrow().iter().any(|partial| partial == "Created `note.txt` containing “hi.”"), "the message is told whole as it is written");
        agent.close();
    })
    .await;
}

/// lets go of a call once it ended: a long session does not keep every call it made
#[tokio::test]
async fn lets_go_of_a_call_once_it_ended() {
    run(async {
        let (transport, _) = replay("acp-codex-task.jsonl");
        let host = Rc::new(Host::allowing(|_| true));
        let agent = agent(transport, "/work/task-dir", &host);
        let session = agent.open(OpenOptions::default()).await.unwrap();
        agent.set_mode(&session, "workspace-write").await.unwrap();
        assert_eq!(agent.prompt(text("Create a file named note.txt containing the word hi."), false).await.unwrap(), "end_turn");
        let ids: Vec<String> = host.dones().into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, ["exec-2701a01b-6296-4ea5-b35f-09960ed45990"]);
        assert!(agent.call(&ids[0]).is_none());
        assert_eq!(agent.files(), ["note.txt"]);
        agent.close();
    })
    .await;
}

/// a task asking to write outside its folder is refused once, counted, and its call fails
#[tokio::test]
async fn a_task_asking_to_write_outside_its_folder_is_refused() {
    run(async {
        let (transport, played) = replay("acp-codex-task-outside.jsonl");
        let host = Rc::new(Host::allowing(task_policy("/work/task-dir")));
        let agent = agent(transport, "/work/task-dir", &host);
        let session = agent.open(OpenOptions::default()).await.unwrap();
        agent.set_mode(&session, "workspace-write").await.unwrap();
        agent.set_model(&session, "gpt-5.6-luna").await.unwrap();
        agent.prompt(text("write outside"), false).await.unwrap();
        assert!(played.whole().await);
        let results: Vec<Value> = played.answers.borrow().iter().map(|answer| answer["result"].clone()).collect();
        assert_eq!(results, [json!({ "outcome": { "outcome": "selected", "optionId": "cancel" } })]);
        assert_eq!(agent.denied(), 1);
        assert!(agent.files().is_empty());
        assert_eq!(host.dones().iter().map(|(_, ok)| *ok).collect::<Vec<_>>(), [false]);
        agent.close();
    })
    .await;
}

/// a review runs read-only and refuses an edit, then a command that needs more rights
#[tokio::test]
async fn a_review_runs_read_only_and_refuses_an_edit_then_a_command() {
    run(async {
        for (fixture, acts) in [("acp-codex-review.jsonl", vec!["Read", "Edit"]), ("acp-codex-review-shell.jsonl", vec!["Bash"])] {
            let (transport, played) = replay(fixture);
            let host = Rc::new(Host::allowing(|call| matches!(call.fields.kind, Some(ToolKind::Read | ToolKind::Search))));
            let agent = agent(transport, "/work/repo", &host);
            let session = agent.open(OpenOptions::default()).await.unwrap();
            agent.set_mode(&session, "read-only").await.unwrap();
            agent.prompt(text("review"), false).await.unwrap();
            assert!(played.whole().await, "{fixture}");
            assert_eq!(played.params("session/set_config_option")["value"], "read-only");
            let answers: Vec<Value> = played.answers.borrow().iter().map(|answer| answer["result"].clone()).collect();
            assert_eq!(answers, [json!({ "outcome": { "outcome": "selected", "optionId": "cancel" } })], "{fixture}");
            assert_eq!(host.acts().iter().map(|(tool, _)| tool.as_str()).collect::<Vec<_>>(), acts, "{fixture}");
            assert_eq!(agent.denied(), 1);
            if fixture.ends_with("shell.jsonl") {
                assert_eq!(host.acts(), [("Bash".to_owned(), "touch made.txt".to_owned())]);
            }
            agent.close();
        }
    })
    .await;
}

/// auth_required on session/new also reads as signed out
#[tokio::test]
async fn auth_required_on_session_new_also_reads_as_signed_out() {
    run(async {
        let (transport, _) = replay("acp-codex-signed-out.jsonl");
        let host = Rc::new(Host::default());
        assert_eq!(agent(transport, "/work/plain", &host).signed_in().await, Ok(SignIn::SignedOut));
        // an agent that says nothing of its sign-in, and refuses the session
        let (transport, _) = gone_after(vec![
            (json!({ "protocolVersion": 1, "agentCapabilities": {} }), None),
            (Value::Null, Some(json!({ "code": -32000, "message": "Authentication required" }))),
        ]);
        assert_eq!(agent(transport, "/work/plain", &host).open(OpenOptions::default()).await.map(|_| ()), Err(AcpError::SignedOut));
    })
    .await;
}

/// reads the sign-in of a ready agent
#[tokio::test]
async fn reads_the_sign_in_of_a_ready_agent() {
    run(async {
        let (transport, _) = replay("acp-codex-task.jsonl");
        assert_eq!(agent(transport, "/work/task-dir", &Rc::default()).signed_in().await, Ok(SignIn::Ready));
    })
    .await;
}

#[tokio::test]
async fn an_unauthenticated_agent_is_not_given_a_session() {
    run(async {
        let (transport, played) = replay("acp-codex-signed-out.jsonl");
        assert_eq!(agent(transport, "/work/plain", &Rc::default()).open(OpenOptions::default()).await.map(|_| ()), Err(AcpError::SignedOut));
        assert_eq!(played.methods(), ["initialize", "auth/status"]);
    })
    .await;
}

/// An agent answering each request in turn with these results or errors, then silent; with what it was told.
fn gone_after(answers: Vec<(Value, Option<Value>)>) -> (Transport, Played) {
    let recording = answers
        .into_iter()
        .enumerate()
        .flat_map(|(id, (result, error))| {
            let method = if id == 0 { "initialize" } else { "session/new" };
            let answer = match error {
                Some(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
                None => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            };
            [json!({ "dir": "out", "msg": { "jsonrpc": "2.0", "id": id, "method": method } }), json!({ "dir": "in", "msg": answer })]
        })
        .collect();
    play(recording)
}

/// A process that is gone, or one that never says anything.
fn silent(why: Option<&str>) -> (Transport, tokio::io::DuplexStream) {
    let (client, agent) = tokio::io::duplex(1024);
    let (reader, writer) = tokio::io::split(client);
    let why = why.map(str::to_owned);
    let exited = exited(async move {
        match why {
            Some(why) => why,
            None => std::future::pending().await,
        }
    });
    (Transport { reader: Box::new(reader), writer: Box::new(writer), exited, kill: Rc::new(|| {}), pid: None }, agent)
}

/// a process that exits ends the run with what it said
#[tokio::test]
async fn a_process_that_exits_ends_the_run_with_what_it_said() {
    run(async {
        let (transport, _agent) = silent(Some("codex not found"));
        assert_eq!(agent(transport, "/work", &Rc::default()).open(OpenOptions::default()).await.map(|_| ()), Err(AcpError::Gone("codex not found".into())));
    })
    .await;
}

/// a real agent process that dies at once ends the run with what it wrote
#[tokio::test]
async fn a_real_agent_process_that_dies_at_once_ends_the_run_with_what_it_wrote() {
    run(async {
        let args = ["-e".to_owned(), "process.stderr.write(\"not logged in\");process.exit(3)".to_owned()];
        let transport = spawn_transport("node", &args, Path::new("."), &environment::current(), &[]);
        assert_eq!(agent(transport, ".", &Rc::default()).open(OpenOptions::default()).await.map(|_| ()), Err(AcpError::Gone("not logged in".into())));
    })
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn says_why_even_when_a_program_the_agent_started_holds_its_stderr() {
    run(async {
        // it reads what it is asked, says why it cannot, and leaves a program of its own behind
        let args = ["-c".to_owned(), "read asked; echo 'no licence' >&2; sleep 30 >/dev/null & exit 2".to_owned()];
        let transport = spawn_transport("/bin/sh", &args, Path::new("."), &environment::current(), &[]);
        let agent = agent(transport, ".", &Rc::default());
        assert_eq!(agent.open(OpenOptions::default()).await.map(|_| ()), Err(AcpError::Gone("no licence".into())));
    })
    .await;
}

#[tokio::test]
async fn a_close_ends_what_waits_and_nothing_more_is_heard() {
    run(async {
        let (transport, mut told) = silent(None);
        let host = Rc::new(Host::default());
        let agent = Rc::new(agent(transport, "/work", &host));
        let opening = tokio::task::spawn_local({
            let agent = agent.clone();
            async move { agent.open(OpenOptions::default()).await.map(|_| ()) }
        });
        let mut said = [0; 8];
        told.read_exact(&mut said).await.unwrap();
        agent.close();
        let gone = timeout(Duration::from_secs(3), opening).await.expect("at once").unwrap();
        assert!(matches!(gone, Err(AcpError::Gone(_))), "{gone:?}");
        assert!(matches!(agent.open(OpenOptions::default()).await, Err(AcpError::Gone(_))), "nor is anything asked after");
    })
    .await;
}

/// Reads the next message the client wrote.
async fn next(lines: &mut tokio::io::Lines<BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>) -> Value {
    let line = timeout(Duration::from_secs(10), lines.next_line()).await.expect("the client speaks").unwrap().expect("a line");
    serde_json::from_str(&line).unwrap()
}

#[tokio::test]
async fn answers_what_is_no_message_and_what_it_cannot_do_and_goes_on() {
    run(async {
        let (transport, agent_side) = silent(None);
        let (heard, mut say) = tokio::io::split(agent_side);
        let mut heard = BufReader::new(heard).lines();
        let host = Rc::new(Host::default());
        let agent = Rc::new(agent(transport, "/work", &host));
        let opening = tokio::task::spawn_local({
            let agent = agent.clone();
            async move { agent.open(OpenOptions::default()).await }
        });
        let initialize = next(&mut heard).await;
        say.write_all(b"not json\n\n[1]\n3\n{\"id\":9}\n{\"jsonrpc\":\"1.0\",\"method\":\"x\"}\n").await.unwrap();
        for (code, message) in [(-32700, "Parse error"), (-32600, "Invalid request: JSON-RPC batches are not supported"), (-32600, "Invalid request"), (-32600, "Invalid request")] {
            let answer = next(&mut heard).await;
            assert_eq!((&answer["id"], &answer["error"]["code"], &answer["error"]["message"]), (&Value::Null, &json!(code), &json!(message)));
        }
        let lines = [
            json!({ "jsonrpc": "2.0", "id": "a", "method": "fs/write_text_file", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": "b", "method": "session/request_permission", "params": { "sessionId": 1 } }),
            json!({ "jsonrpc": "2.0", "id": "c", "method": "elicitation/create", "params": { "mode": "form", "sessionId": "s", "message": "?", "requestedSchema": { "type": "object", "properties": {} } } }),
            json!({ "jsonrpc": "2.0", "method": "_vendor/hello", "params": {} }),
            json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "other", "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "not ours" } } } }),
            json!({ "jsonrpc": "2.0", "id": 999, "result": {} }),
            json!({ "jsonrpc": "2.0", "id": initialize["id"], "result": { "protocolVersion": 1, "agentCapabilities": {}, "_meta": { "new": true } } }),
        ];
        for line in lines {
            say.write_all(format!("{line}\r\n").as_bytes()).await.unwrap();
        }
        let refused = next(&mut heard).await;
        assert_eq!(refused, json!({ "jsonrpc": "2.0", "id": "a", "error": { "code": -32601, "message": "\"Method not found\": fs/write_text_file", "data": { "method": "fs/write_text_file" } } }));
        assert_eq!(next(&mut heard).await["error"]["code"], -32602);
        assert_eq!(next(&mut heard).await["result"], json!({ "action": "decline" }));
        let new = next(&mut heard).await;
        assert_eq!(new["method"], "session/new");
        // its last words, with no end of line, then nothing more
        say.write_all(json!({ "jsonrpc": "2.0", "id": new["id"], "result": { "sessionId": "s1" } }).to_string().as_bytes()).await.unwrap();
        say.shutdown().await.unwrap();
        assert_eq!(opening.await.unwrap().unwrap().session_id, "s1");
        assert!(host.partials.borrow().is_empty());
        // the agent closed its side: what is asked now fails, with no wait for an answer
        assert_eq!(agent.prompt(text("x"), false).await, Err(AcpError::Gone("ACP connection closed".into())));
    })
    .await;
}

#[tokio::test]
async fn a_turn_the_agent_leaves_ends_its_message_and_its_calls() {
    run(async {
        for keep_open in [false, true] {
            let (transport, agent_side) = silent(None);
            let (heard, mut say) = tokio::io::split(agent_side);
            let mut heard = BufReader::new(heard).lines();
            let host = Rc::new(Host::default());
            let agent = Rc::new(agent(transport, "/work", &host));
            let turn = tokio::task::spawn_local({
                let agent = agent.clone();
                async move {
                    agent.open(OpenOptions::default()).await?;
                    agent.prompt(text("x"), keep_open).await
                }
            });
            let initialize = next(&mut heard).await;
            say.write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": initialize["id"], "result": { "protocolVersion": 1, "agentCapabilities": {} } })).as_bytes())
                .await
                .unwrap();
            let new = next(&mut heard).await;
            say.write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": new["id"], "result": { "sessionId": "s1" } })).as_bytes()).await.unwrap();
            next(&mut heard).await;
            let update = |update: Value| format!("{}\n", json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } }));
            say.write_all(update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "title": "ls", "kind": "execute", "rawInput": { "command": "ls" } })).as_bytes())
                .await
                .unwrap();
            say.write_all(update(json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "half a" } })).as_bytes()).await.unwrap();
            say.shutdown().await.unwrap();
            let gone = turn.await.unwrap();
            assert!(matches!(gone, Err(AcpError::Gone(_))), "{gone:?}");
            assert_eq!(host.says(), ["half a"]);
            assert_eq!(host.dones(), if keep_open { vec![] } else { vec![("c".to_owned(), false)] });
            agent.fail_open_calls();
            assert_eq!(host.dones(), [("c".to_owned(), false)], "failed once");
            assert!(agent.call("c").is_none());
        }
    })
    .await;
}

#[tokio::test]
async fn keeps_what_a_terminal_printed_and_a_late_update_is_no_new_call() {
    run(async {
        let (transport, agent_side) = silent(None);
        let (heard, mut say) = tokio::io::split(agent_side);
        let mut heard = BufReader::new(heard).lines();
        let host = Rc::new(Host::default());
        let agent = Rc::new(agent(transport, "/work", &host));
        let turn = tokio::task::spawn_local({
            let agent = agent.clone();
            async move {
                agent.open(OpenOptions::default()).await?;
                agent.prompt(text("x"), true).await
            }
        });
        let answer = |id: &Value, result: Value| format!("{}\n", json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        let initialize = next(&mut heard).await;
        say.write_all(answer(&initialize["id"], json!({ "protocolVersion": 1, "agentCapabilities": {} })).as_bytes()).await.unwrap();
        let new = next(&mut heard).await;
        say.write_all(answer(&new["id"], json!({ "sessionId": "s1" })).as_bytes()).await.unwrap();
        let prompt = next(&mut heard).await;
        let update = |update: Value| format!("{}\n", json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } }));
        // nothing but its folder: not told yet
        say.write_all(update(json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "title": "Run", "kind": "execute", "rawInput": { "cwd": "/work" } })).as_bytes())
            .await
            .unwrap();
        for piece in ["one\n", "two"] {
            say.write_all(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "_meta": { "terminal_output_delta": { "data": piece } } })).as_bytes())
                .await
                .unwrap();
        }
        say.write_all(
            update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "big", "title": "Big", "_meta": { "terminal_output_delta": { "data": "é".repeat(100_001) } } }))
                .as_bytes(),
        )
        .await
        .unwrap();
        say.write_all(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "big", "status": "completed" })).as_bytes()).await.unwrap();
        say.write_all(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "completed" })).as_bytes()).await.unwrap();
        say.write_all(update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "failed" })).as_bytes()).await.unwrap();
        say.write_all(answer(&prompt["id"], json!({ "stopReason": "end_turn", "usage": { "totalTokens": 3 } })).as_bytes()).await.unwrap();
        assert_eq!(turn.await.unwrap(), Ok("end_turn".to_owned()));
        assert_eq!(host.acts(), [("Big".to_owned(), "Big".to_owned()), ("Bash".to_owned(), "Run".to_owned())], "each told once, with what was known then");
        assert_eq!(host.dones(), [("big".to_owned(), true), ("c".to_owned(), true)]);
        let outputs: Vec<ToolOutput> = host
            .events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::ActDone { output, .. } => output.clone(),
                _ => None,
            })
            .collect();
        assert_eq!(outputs[0].lines[0].chars().count(), 100_000, "no more of a terminal is kept");
        assert_eq!(outputs[1].lines, ["one", "two"]);
        assert_eq!(host.calls.borrow().last(), Some(&("c".to_owned(), true)), "the late update is told as of an ended call");
        assert_eq!(agent.turn_usage(), Some(json!({ "totalTokens": 3 })));
        agent.close();
    })
    .await;
}

/// Its usage windows and the pictures it made reach the host, read from what it says.
#[tokio::test]
async fn tells_its_usage_windows_and_the_pictures_a_call_made() {
    run(async {
        let (transport, _) = replay("acp-codex-image.jsonl");
        let host = Rc::new(Host::default());
        let agent = drawing(transport, "/work/lab1", &host, Some(Images::Codex));
        let session = agent.open(OpenOptions::default()).await.unwrap();
        agent.set_mode(&session, "workspace-write").await.unwrap();
        agent.prompt(text("draw"), false).await.unwrap();
        assert!(host.quotas.borrow().iter().any(|limits| limits.iter().any(|limit| limit.window_minutes == Num(300.0))), "the five hour window");
        let pictures: Vec<PictureRef> = host
            .events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::ActDone { pictures, .. } => Some(pictures.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(matches!(pictures.as_slice(), [PictureRef::Data(_)]), "{pictures:?}");
        agent.close();
    })
    .await;
}

// What the fixtures hold, each played whole: what the client said is what was recorded, so what the adapters of today accept.

/// The requests of the client in a recording, driven through the connection again.
async fn play_whole(fixture: &str) {
    let recording = recorded(fixture, str::to_owned);
    let out: Vec<Value> = recording.iter().filter(|line| line["dir"] == "out").map(|line| line["msg"].clone()).collect();
    let answers: VecDeque<Value> = out.iter().filter(|message| message.get("method").is_none()).filter_map(|message| message.get("result").cloned()).collect();
    let (transport, played) = play(recording.clone());
    let first = |method: &str| out.iter().find(|message| message["method"] == method).map(|message| message["params"].clone());
    // a session's recording was made by a client that takes questions
    let asked_for = first("initialize").is_some_and(|params| params["clientCapabilities"]["elicitation"].is_object());
    let host = Rc::new(Host { user: Some(RefCell::new(answers)), question: asked_for.then(|| json!({ "action": "decline" })), ..Host::default() });
    let opening = first("session/load").or_else(|| first("session/new")).unwrap_or_else(|| panic!("{fixture} opens a session"));
    let agent = Rc::new(agent(transport, opening["cwd"].as_str().unwrap_or("/work"), &host));
    let checks_auth = first("auth/status").is_some();
    let signed_out = fixture == "acp-codex-signed-out.jsonl";
    let mut session = AcpSession::default();
    if signed_out {
        assert_eq!(agent.signed_in().await, Ok(SignIn::SignedOut));
    } else {
        let mcp_servers: Vec<McpServer> = serde_json::from_value(opening["mcpServers"].clone()).unwrap();
        let load = first("session/load").map(|params| params["sessionId"].as_str().unwrap().to_owned());
        let system_prompt = opening["systemPrompt"]["content"][0]["text"].as_str().map(str::to_owned);
        session = agent.open(OpenOptions { mcp_servers, load, fork: false, check_auth: checks_auth, system_prompt }).await.unwrap_or_else(|error| panic!("{fixture}: {error}"));
    }
    let mut opened = false;
    for (at, message) in out.iter().enumerate() {
        let params = &message["params"];
        match message["method"].as_str() {
            Some("session/new" | "session/load") if !opened => {
                if signed_out {
                    assert!(agent.ask("session/new", params.clone()).await.is_err());
                }
                opened = true;
            }
            // the recording asks to load another conversation on the same connection
            Some("session/load") => assert!(agent.ask("session/load", params.clone()).await.is_err(), "{fixture}"),
            Some("session/set_config_option") => {
                let (id, value) = (params["configId"].as_str().unwrap(), params["value"].as_str().unwrap());
                let set = match id {
                    "mode" => agent.set_mode(&session, value).await.unwrap(),
                    "model" => agent.set_model(&session, value).await.unwrap().is_some(),
                    _ => agent.set_option(&session, id, value).await.unwrap().is_some(),
                };
                assert!(set, "{fixture}: {id} {value}");
            }
            Some("session/prompt") => {
                let content: Vec<ContentBlock> = serde_json::from_value(params["prompt"].clone()).unwrap();
                let cancels = out.get(at + 1).is_some_and(|next| next["method"] == "session/cancel");
                let turn = agent.prompt(content, true);
                let turn = if cancels { tokio::join!(turn, async { agent.cancel() }).0 } else { turn.await };
                if let Err(error) = turn {
                    assert!(matches!(error, AcpError::Agent { .. }), "{fixture}: {error}");
                }
            }
            _ => {}
        }
    }
    assert!(played.whole().await, "{fixture} was not played to its end: {:?}", played.methods());
    let without_client = |message: &Value| {
        let mut params = message["params"].clone();
        if message["method"] == "initialize" {
            params.as_object_mut().unwrap().remove("clientInfo");
        }
        // the one recording of a conversation that cannot be loaded was made with other servers for its new session
        if message["method"] == "session/new" && first("session/load").is_some() {
            params.as_object_mut().unwrap().remove("mcpServers");
        }
        (message["method"].clone(), params)
    };
    let recorded_requests: Vec<_> = out.iter().filter(|message| message.get("method").is_some()).map(without_client).collect();
    let sent: Vec<_> = played.sent.borrow().iter().map(without_client).collect();
    assert_eq!(sent, recorded_requests, "{fixture}");
    // the answers: the same outcome, or the same refusal
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    let outcome = |message: &Value| (message["result"].clone(), message["error"]["code"].clone());
    let recorded_answers: Vec<_> = out.iter().filter(|message| message.get("method").is_none()).map(outcome).collect();
    assert_eq!(played.answers.borrow().iter().map(outcome).collect::<Vec<_>>(), recorded_answers, "{fixture}");
    agent.close();
}

#[tokio::test]
async fn replays_every_fixture_whole() {
    let mut fixtures: Vec<String> = fs::read_dir(crate::base::fixture(""))
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("acp-") && name.ends_with(".jsonl"))
        .collect();
    fixtures.sort();
    assert!(fixtures.len() >= 20, "{fixtures:?}");
    for fixture in fixtures {
        run(play_whole(&fixture)).await;
    }
}

// The connection against a real agent process: server/fixtures/fake-acp-agent.mjs.

fn fake(cwd: &Path, env: &[(&str, &str)]) -> Transport {
    let mut variables = environment::current();
    variables.extend(env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    let script = crate::base::fixture("fake-acp-agent.mjs").to_string_lossy().into_owned();
    spawn_transport("node", &[script], cwd, &variables, &[])
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    // not canonicalize(): Windows would give a \\?\ path, which the agent would not write back
    let path = real_path(folder.path()).unwrap();
    fs::write(path.join("notes.txt"), "one\n").unwrap();
    (folder, path)
}

/// A tiny stand-in for Snowkite's MCP server: a POST per JSON-RPC message, what it was asked kept.
async fn mcp_server() -> (String, Rc<RefCell<Vec<Value>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp/s1/key", listener.local_addr().unwrap());
    let asked: Rc<RefCell<Vec<Value>>> = Rc::default();
    let kept = asked.clone();
    tokio::task::spawn_local(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::task::spawn_local(async move {
                let mut reader = BufReader::new(&mut socket);
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).await.unwrap() == 0 {
                        return;
                    }
                    if let Some(said) = header.to_lowercase().strip_prefix("content-length:") {
                        length = said.trim().parse().unwrap();
                    }
                    if header == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).await.unwrap();
                let message: Value = serde_json::from_slice(&body).unwrap();
                let result = if message["method"] == "initialize" {
                    json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "open-space", "version": "test" } })
                } else {
                    json!({ "content": [{ "type": "text", "text": "pending: none" }] })
                };
                let answer = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }).to_string();
                kept.borrow_mut().push(message);
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
                socket.write_all(response.as_bytes()).await.unwrap();
            });
        }
    });
    (url, asked)
}

fn servers(url: &str) -> Vec<McpServer> {
    acp_mcp_servers(Some(&json!({ "mcpServers": { "open-space": { "url": url } } }).to_string()), &Default::default())
}

fn allows_once() -> Value {
    let option = serde_json::from_value(json!({ "optionId": "allow", "name": "", "kind": "allow_once" })).unwrap();
    serde_json::to_value(choose(&[option], &[PermissionOptionKind::AllowOnce])).unwrap()
}

/// a whole turn: thought, plan, a command asked and allowed, an edit with its diff, an MCP call allowed by the session's rules, its words, meter and commands
#[tokio::test]
async fn a_whole_turn_on_a_real_agent_process() {
    run(async {
        let (_kept, cwd) = folder();
        let (url, asked) = mcp_server().await;
        // the session's rules let set_pending through, its user allows the rest
        let host = Rc::new(Host { user: Some(RefCell::new([allows_once(), allows_once(), allows_once()].into())), ..Host::default() });
        let agent = agent(fake(&cwd, &[]), cwd.to_str().unwrap(), &host);
        let session = agent.open(OpenOptions { mcp_servers: servers(&url), check_auth: false, ..OpenOptions::default() }).await.unwrap();
        assert_eq!(agent.prompt(text("Please plan, run, edit and mcp."), true).await.unwrap(), "end_turn");
        {
            let requests = host.asked.borrow();
            let tools: Vec<String> = requests.iter().map(|(_, call)| agent.tool_name(&call.fields)).collect();
            assert_eq!(tools, ["Bash", "Edit", "mcp__open-space__set_pending"]);
            assert_eq!(input_of(&requests[0].1.fields, "Bash")["command"], "echo hello");
            let file = cwd.join("notes.txt").to_string_lossy().into_owned();
            assert_eq!(input_of(&requests[1].1.fields, "Edit"), json!({ "file_path": file, "old_string": "one\n", "new_string": "one\ntwo\n" }), "the diff comes with the request");
            assert!(allowed_by_rules(&["mcp__open-space__set_pending"], AskedCall { tool: &tools[2], ..AskedCall::default() }));
        }
        assert_eq!(fs::read_to_string(cwd.join("notes.txt")).unwrap(), "one\ntwo\n");
        let kinds: Vec<&str> = host
            .updates
            .borrow()
            .iter()
            .filter_map(|update| match update {
                SessionUpdate::AgentThoughtChunk(_) => Some("thought"),
                SessionUpdate::Plan(_) => Some("plan"),
                SessionUpdate::UsageUpdate(_) => Some("usage"),
                SessionUpdate::AvailableCommandsUpdate(_) => Some("commands"),
                _ => None,
            })
            .collect();
        // its thought, in its chunks, before its plan: the session bridge makes one line of them
        let place = |kind| kinds.iter().position(|each| *each == kind);
        assert!(place("thought") < place("plan") && place("thought").is_some(), "{kinds:?}");
        assert!(kinds.contains(&"usage") && kinds.contains(&"commands"), "{kinds:?}");
        assert_eq!(host.acts().iter().map(|(tool, _)| tool.as_str()).collect::<Vec<_>>(), ["Bash", "Edit", "mcp__open-space__set_pending"]);
        let asked: Vec<(Value, Value)> = asked.borrow().iter().map(|message| (message["method"].clone(), message["params"]["name"].clone())).collect();
        assert_eq!(asked, [(json!("initialize"), Value::Null), (json!("tools/call"), json!("set_pending"))], "it reached the server it was given");
        let printed: Vec<String> = host
            .events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                WorkerEvent::ActDone { ok: true, output: Some(output), .. } => Some(output.lines.join("\n")),
                _ => None,
            })
            .collect();
        assert!(printed.iter().any(|lines| lines.contains("pending: none")), "with the server's answer: {printed:?}");
        assert!(printed.iter().any(|lines| lines.contains("hello")), "the command's output: {printed:?}");
        assert_eq!(agent.files(), ["notes.txt"]);
        assert_eq!(agent.report(), "fake-small planned, ran echo hello, wrote notes.txt, called set_pending.");
        assert_eq!(agent.cost().map(|cost| cost.amount), Some(0.01));
        assert!(session.session_id.starts_with("fake-"));
        agent.shut().await;
        timeout(Duration::from_secs(10), agent.exited()).await.expect("the process ends");
    })
    .await;
}

/// offers its own options, takes those chosen at its start and at once, and keeps a choice through a change of model
#[tokio::test]
async fn offers_its_own_options_and_takes_those_chosen() {
    run(async {
        let (_kept, cwd) = folder();
        let host = Rc::new(Host::default());
        let agent = agent(fake(&cwd, &[]), cwd.to_str().unwrap(), &host);
        let mut session = agent.open(OpenOptions { check_auth: false, ..OpenOptions::default() }).await.unwrap();
        for (id, value) in [("reasoning", "high"), ("speed", "fast")] {
            session.config_options = agent.set_option(&session, id, value).await.unwrap().unwrap();
        }
        agent.prompt(text("Hello."), true).await.unwrap();
        assert_eq!(agent.report(), "fake-small high fast did nothing.", "set before its first turn");
        let offered = |options: &[Value], id: &str| option_choices(options).into_iter().find(|option| option.id == id).unwrap();
        assert_eq!(offered(&session.config_options, "reasoning").current, "high");
        assert_eq!(offered(&session.config_options, "web_search").current, "off");
        session.config_options = agent.set_option(&session, "web_search", "on").await.unwrap().unwrap();
        assert_eq!(offered(&session.config_options, "web_search").current, "on", "a boolean option, set as one");
        assert_eq!(agent.set_option(&session, "reasoning", "turbo").await.unwrap(), None, "a value it does not offer is not asked");
        assert_eq!(agent.set_option(&session, "nothing", "on").await.unwrap(), None);
        session.config_options = agent.set_model(&session, "fake-large").await.unwrap().unwrap();
        assert_eq!(offered(&session.config_options, "reasoning").current, "medium", "the new model put it back");
        assert_eq!(offered(&session.config_options, "reasoning").values.iter().map(|value| value.id.as_str()).collect::<Vec<_>>(), ["low", "medium", "high", "max"]);
        assert_eq!(agent.set_model(&session, "fake-huge").await.unwrap(), None);
        agent.shut().await;
    })
    .await;
}

/// takes a model at once, asks the user a question, and loads its conversation in a new process
#[tokio::test]
async fn takes_a_model_asks_a_question_and_loads_its_conversation() {
    run(async {
        let (_kept, cwd) = folder();
        let cwd = cwd.to_str().unwrap().to_owned();
        let host = Rc::new(Host { question: Some(json!({ "action": "accept", "content": { "color": "blue" } })), ..Host::default() });
        let first = agent(fake(Path::new(&cwd), &[]), &cwd, &host);
        let session = first.open(OpenOptions { check_auth: false, ..OpenOptions::default() }).await.unwrap();
        first.prompt(text("Hello."), true).await.unwrap();
        assert!(first.set_model(&session, "fake-large").await.unwrap().is_some());
        first.prompt(text("Please ask."), true).await.unwrap();
        assert_eq!(serde_json::to_value(&host.questions.borrow()[0]).unwrap()["message"], "Which color?");
        assert_eq!(first.report(), "fake-large heard blue.");
        first.shut().await;
        let second = agent(fake(Path::new(&cwd), &[]), &cwd, &host);
        let loaded = second.open(OpenOptions { load: Some(session.session_id.clone()), check_auth: false, ..OpenOptions::default() }).await.unwrap();
        assert_eq!((loaded.session_id, loaded.loaded), (session.session_id, true), "the same conversation, loaded");
        second.prompt(text("Hello again."), true).await.unwrap();
        second.shut().await;
    })
    .await;
}

#[tokio::test]
async fn a_real_agent_says_whether_it_takes_pictures_and_writes_nothing_in_plan_mode() {
    run(async {
        let (_kept, cwd) = folder();
        let agent = agent(fake(&cwd, &[("FAKE_ACP_IMAGES", "0")]), cwd.to_str().unwrap(), &Rc::default());
        let session = agent.open(OpenOptions { check_auth: false, ..OpenOptions::default() }).await.unwrap();
        assert!(!agent.takes_images());
        assert_eq!(pick_mode(&session, &["read-only", "plan"]).as_deref(), Some("plan"));
        assert!(agent.set_mode(&session, "plan").await.unwrap());
        assert!(!agent.set_mode(&session, "read-only").await.unwrap());
        agent.prompt(text("Please edit."), true).await.unwrap();
        assert!(agent.report().contains("wrote nothing (plan mode)"), "{}", agent.report());
        assert_eq!(fs::read_to_string(cwd.join("notes.txt")).unwrap(), "one\n");
        agent.cancel();
        agent.shut().await;
        timeout(Duration::from_secs(10), agent.exited()).await.expect("the process ends");
    })
    .await;
}

// Tests of acp.test.ts and acp-fake.test.ts whose behaviour is not this connection's: it belongs to the run driver
// (workers/run.ts), the agents' specs (workers/agents.ts) or the session bridge (workers/acp-session.ts), and is to be
// carried with them.

// not carried: a signed-out agent ends with the command to run, and says so
// because: the command and the end of the run are the run driver's; the connection's part is the tests above on signed out

// not carried: an agent that never answers is stopped once its time is up
// because: the time a run has is the run driver's; the connection's part is that close() ends what waits

// not carried: a call that names one of Snowkite's key files ends the run, and nothing it read is reported
// because: the run driver watches the calls for key files

// not carried: stop() ends the run at once
// because: stop() is the run driver's; the connection's part is that close() ends what waits

// not carried: a task runs under its own default when it offers none of the usual modes
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: a task never runs under its own default when that one never asks
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: a task runs on an agent with no modes at all
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: a task on an agent Snowkite knows never runs in its default mode when it lacks the one wanted
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: a review does not run when it cannot be read only
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: a review runs in the first usual read-only mode it offers
// because: which mode a run takes is the run driver's and the agent's spec

// not carried: OpenCode’s delegated review runs with its edits denied, its task with them asked
// because: the variables of a mode are the agent's spec

// not carried: a review reads and searches, never writes nor runs
// because: what a run allows is the run driver's

// not carried: a task writes inside its folder only, and runs nothing that asks
// because: what a run allows is the run driver's

/// An agent that answers each request as `answers` says, and what it was asked.
fn scripted(answers: impl Fn(&str) -> Value + 'static) -> (Transport, Rc<RefCell<Vec<Value>>>) {
    let (ours, theirs) = tokio::io::duplex(1 << 16);
    let (reader, writer) = tokio::io::split(ours);
    let (heard, mut speaks) = tokio::io::split(theirs);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let kept = asked.clone();
    tokio::task::spawn_local(async move {
        let mut lines = tokio::io::AsyncBufReadExt::lines(tokio::io::BufReader::new(heard));
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let mut answer = answers(message["method"].as_str().unwrap_or_default());
            answer["jsonrpc"] = json!("2.0");
            answer["id"] = message["id"].clone();
            kept.borrow_mut().push(message);
            let _ = tokio::io::AsyncWriteExt::write_all(&mut speaks, format!("{answer}\n").as_bytes()).await;
        }
    });
    let gone = crate::agents::acp::transport::exited(std::future::pending());
    (Transport { reader: Box::new(reader), writer: Box::new(writer), exited: gone, kill: Rc::new(|| {}), pid: None }, asked)
}

#[tokio::test]
async fn goes_on_in_a_copy_of_a_conversation_and_never_in_it() {
    run(async {
        for (forks, refuses, methods, id) in [
            (json!({}), false, vec!["initialize", "session/fork"], "copy"),
            (json!({}), true, vec!["initialize", "session/fork", "session/new"], "new"),
            (Value::Null, false, vec!["initialize", "session/new"], "new"),
        ] {
            let (transport, asked) = scripted(move |method| match method {
                "initialize" => json!({ "result": { "agentCapabilities": { "loadSession": true, "sessionCapabilities": { "fork": forks } } } }),
                "session/fork" if refuses => json!({ "error": { "code": -32603, "message": "no" } }),
                "session/fork" => json!({ "result": { "sessionId": "copy" } }),
                _ => json!({ "result": { "sessionId": "new" } }),
            });
            let session = agent(transport, "/w", &Rc::default()).open(OpenOptions { load: Some("theirs".into()), fork: true, ..OpenOptions::default() }).await.unwrap();
            assert_eq!((session.session_id.as_str(), session.loaded), (id, id == "copy"));
            let sent: Vec<String> = asked.borrow().iter().map(|message| message["method"].as_str().unwrap().to_owned()).collect();
            assert_eq!(sent, methods, "never session/load");
        }
    })
    .await;
}

#[tokio::test]
async fn gives_no_http_server_to_an_agent_that_says_it_takes_none() {
    run(async {
        let servers: Vec<McpServer> = serde_json::from_value(
            json!([{ "type": "http", "name": "web", "url": "http://127.0.0.1:1/mcp", "headers": [] }, { "name": "run", "command": "x", "args": [], "env": [] }]),
        )
        .unwrap();
        for (mcp, given, withheld) in [(json!({ "sse": true }), 1, vec!["web"]), (json!({ "http": true }), 2, vec![]), (Value::Null, 2, vec![])] {
            let (transport, asked) = scripted(move |method| match method {
                "initialize" => json!({ "result": { "agentCapabilities": { "mcpCapabilities": mcp } } }),
                _ => json!({ "result": { "sessionId": "new" } }),
            });
            let agent = agent(transport, "/w", &Rc::default());
            agent.open(OpenOptions { mcp_servers: servers.clone(), ..OpenOptions::default() }).await.unwrap();
            assert_eq!(asked.borrow().last().unwrap()["params"]["mcpServers"].as_array().unwrap().len(), given);
            assert_eq!(agent.withheld(), withheld);
        }
    })
    .await;
}

#[tokio::test]
async fn asks_grok_for_its_usage_and_its_older_versions_by_their_own_name() {
    run(async {
        for (newer, asked_for) in [(true, 1), (false, 2)] {
            let (transport, asked) = scripted(move |method| match method {
                "initialize" => json!({ "result": {} }),
                "_x.ai/account/usage" if newer => json!({ "result": { "period": "weekly", "usedPercent": 40, "resetsAtMs": 1000 } }),
                "_x.ai/billing" => {
                    json!({ "result": { "config": { "creditUsagePercent": 40, "currentPeriod": { "type": "BILLING_PERIOD_TYPE_WEEKLY", "end": "1970-01-01T00:00:01Z" } } } })
                }
                "session/new" => json!({ "result": { "sessionId": "new" } }),
                _ => json!({ "error": { "code": -32601, "message": "Method not found" } }),
            });
            let host = Rc::new(Host::default());
            let client = ClientInfo { name: CLIENT.0.to_owned(), version: CLIENT.1.to_owned() };
            let agent = AcpAgent::new(transport, AgentSetup { cwd: PathBuf::from("/w"), client, images: None, usage: Some(UsageWay::Grok), host: host.clone() });
            agent.open(OpenOptions::default()).await.unwrap();
            agent.read_quota().await;
            assert_eq!(host.quotas.borrow().concat(), [WorkerLimit { percent: Num(40.0), window_minutes: Num(10_080.0), resets_at: Num(1000.0) }]);
            assert_eq!(asked.borrow().iter().filter(|message| message["method"].as_str().unwrap().starts_with("_x.ai")).count(), asked_for);
        }
    })
    .await;
}
