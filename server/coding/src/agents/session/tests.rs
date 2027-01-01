//! The old `workers/acp-session.test.ts`, carried over.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{FutureExt, LocalBoxFuture};
use serde_json::{Value, json};
use shared::accounts::providers::BUILT_IN_CLIS;
use shared::types::{Effort, ImageType, ImageUpload, PermissionMode, Secret, WorkerKind, WorkerLimit, WorkerModel};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::{LocalSet, spawn_local};
use tokio::time::{sleep, timeout};

use super::key_files::touches_key_file;
use super::quota::{is_quota_error, says_quota};
use super::*;
use crate::agents::acp::AcpError;
use crate::agents::acp::agent::ClientInfo;
use crate::agents::acp::lines::{acp_mcp_servers, turn_tokens};
use crate::agents::acp::options::{AcpSession, pick_mode};
use crate::agents::acp::replay::{Played, replay};
use crate::agents::acp::transport::{Transport, exited, spawn_transport};
use crate::agents::specs::agents::{AgentLaunch, LaunchTools, spec_of};
use crate::agents::specs::labels::agent_label;
use crate::base::environment::{self, Environment};
use crate::claude::process::{AcpLaunch, ElicitationAnswer, ExitInfo, LaunchOptions, PermissionAnswer, ProcessHandle, ProcessHandlers};
use crate::i18n::st;

const PONG: &str = "Reply with exactly the word pong and nothing else.";
const LS: &str = "Run the shell command: ls. Then answer in one short sentence with the file names.";
const DRAW: &str = "Generate an image of a small red circle on a white background with your image generation tool. Do not write any file.";
const FIRST: &str = "Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.";
const SECOND: &str = "Now create a file named second.txt containing ok, with a shell command (echo ok > second.txt). Then say done.";

/// What the bridge is given: a transport of the test's, what it was told kept.
#[derive(Default)]
struct Deps {
    transport: RefCell<Option<Transport>>,
    key_files: Option<Vec<String>>,
    models: RefCell<Vec<(String, Vec<WorkerModel>)>>,
    limits: RefCell<Vec<(String, Vec<WorkerLimit>)>>,
    /// the variables each process was started with
    started_with: RefCell<Vec<Environment>>,
}

impl AcpDeps for Deps {
    fn launch(&self, provider: &str) -> Option<AgentLaunch> {
        (!["missing", "nodeless"].contains(&provider)).then(|| AgentLaunch { file: "unused".to_owned(), args: Vec::new(), env: Environment::new(), masked: Vec::new() })
    }
    fn lacks_node(&self, provider: &str) -> bool {
        provider == "nodeless"
    }
    fn client(&self) -> ClientInfo {
        ClientInfo { name: "Snowkite".to_owned(), version: "test".to_owned() }
    }
    fn key_files(&self) -> Option<Vec<String>> {
        self.key_files.clone()
    }
    fn transport(&self, _cwd: &Path, _launch: &AgentLaunch, env: &Environment) -> Transport {
        self.started_with.borrow_mut().push(env.clone());
        self.transport.borrow_mut().take().expect("one process for each session")
    }
    fn models(&self, provider: &str, models: Vec<WorkerModel>) {
        self.models.borrow_mut().push((provider.to_owned(), models));
    }
    fn limits(&self, provider: &str, limits: Vec<WorkerLimit>) {
        self.limits.borrow_mut().push((provider.to_owned(), limits));
    }
}

fn launch_of(provider: &str, mode: PermissionMode) -> AgentSessionLaunch {
    AgentSessionLaunch {
        session: LaunchOptions {
            cwd: "/work/lab1".to_owned(),
            session_id: "claude-conversation".to_owned(),
            permission_mode: mode,
            name: "Ada".to_owned(),
            ..LaunchOptions::default()
        },
        acp: AcpLaunch { provider: provider.to_owned(), conversation: None, fork: false, on_conversation: Rc::new(|_| {}), history: None },
        system_prompt: "You are Ada.".to_owned(),
        open_space_url: None,
        options: Default::default(),
        strict_modes: false,
    }
}

fn codex() -> AgentSessionLaunch {
    launch_of("codex", PermissionMode::AcceptEdits)
}

type Kept<T> = Rc<RefCell<Vec<T>>>;

struct Run {
    handle: Rc<dyn ProcessHandle>,
    lines: Kept<Value>,
    exits: Kept<ExitInfo>,
    conversations: Kept<String>,
    deps: Rc<Deps>,
}

fn started(transport: Transport, mut launch: AgentSessionLaunch, deps: Deps) -> Run {
    *deps.transport.borrow_mut() = Some(transport);
    let deps = Rc::new(deps);
    let (lines, exits, conversations): (Kept<Value>, Kept<ExitInfo>, Kept<String>) = Default::default();
    let kept = conversations.clone();
    launch.acp.on_conversation = Rc::new(move |id| kept.borrow_mut().push(id));
    let (said, ended) = (lines.clone(), exits.clone());
    let handlers =
        ProcessHandlers { on_message: Box::new(move |message| said.borrow_mut().push(Value::Object(message))), on_exit: Box::new(move |info| ended.borrow_mut().push(info)) };
    let handle = start(deps.clone(), launch, handlers).expect("it starts");
    Run { handle, lines, exits, conversations, deps }
}

fn replayed(fixture: &str, launch: AgentSessionLaunch) -> (Run, Played) {
    let (transport, played) = replay(fixture);
    (started(transport, launch, Deps::default()), played)
}

impl Run {
    async fn until(&self, test: impl Fn() -> bool) {
        for _ in 0..20_000 {
            if test() {
                return;
            }
            sleep(Duration::from_millis(1)).await;
        }
        panic!("what the test waits for never came: {:#?}", self.lines.borrow());
    }

    fn of_type(&self, kind: &str) -> Vec<Value> {
        self.lines.borrow().iter().filter(|line| line["type"] == kind).cloned().collect()
    }

    fn system(&self, subtype: &str) -> Vec<Value> {
        self.of_type("system").into_iter().filter(|line| line["subtype"] == subtype).collect()
    }

    fn results(&self) -> Vec<Value> {
        self.of_type("result")
    }

    async fn results_are(&self, count: usize) {
        self.until(|| self.results().len() == count).await;
    }

    async fn turn(&self, text: &str) {
        let done = self.results().len() + 1;
        assert!(self.handle.send(text, &[]));
        self.results_are(done).await;
    }

    /// The content blocks of the messages of a type.
    fn blocks(&self, kind: &str) -> Vec<Value> {
        self.of_type(kind).iter().flat_map(|line| line["message"]["content"].as_array().cloned().unwrap_or_default()).collect()
    }

    fn asks(&self) -> Vec<Value> {
        self.of_type("control_request")
    }

    fn allow(&self, request: &Value) {
        let input = request["request"]["input"].as_object().cloned().unwrap_or_default();
        self.handle.answer_permission(request["request_id"].as_str().unwrap(), PermissionAnswer::Allow { input, updates: vec![json!({ "type": "addRules" })] });
    }

    fn deny(&self, request: &Value) {
        self.handle.answer_permission(request["request_id"].as_str().unwrap(), PermissionAnswer::Deny { reason: None });
    }

    /// Refuses every request as it comes, until the turn ends.
    async fn refuse_all(&self) {
        let answered = Cell::new(0);
        self.until(|| {
            for request in self.asks().iter().skip(answered.get()) {
                answered.set(answered.get() + 1);
                self.deny(request);
            }
            self.results().len() == 1
        })
        .await;
    }
}

fn blocks_named(blocks: &[Value], kind: &str) -> Vec<Value> {
    blocks.iter().filter(|block| block["type"] == kind).cloned().collect()
}

async fn run<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(timeout(Duration::from_secs(60), test)).await.expect("nothing waits for ever")
}

fn outcomes(played: &Played) -> Vec<Value> {
    played.answers.borrow().iter().map(|answer| answer["result"]["outcome"].clone()).collect()
}

/// The agent's side of a scripted session, as its own SDK gives it.
#[derive(Clone)]
struct Client {
    say: mpsc::UnboundedSender<Value>,
    pending: Rc<RefCell<HashMap<u64, oneshot::Sender<Value>>>>,
    next: Rc<Cell<u64>>,
}

impl Client {
    fn notify(&self, method: &str, params: Value) {
        let _ = self.say.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    fn update(&self, update: Value) {
        self.notify("session/update", json!({ "sessionId": "s1", "update": update }));
    }

    async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next.get() + 1;
        self.next.set(id);
        let (answer, got) = oneshot::channel();
        self.pending.borrow_mut().insert(id, answer);
        let _ = self.say.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        got.await.unwrap_or_default()
    }

    /// Asks to run a call with the two usual options, the id of the one chosen given back.
    async fn permission(&self, call: &Value) -> Value {
        let options = json!([{ "optionId": "yes", "name": "Yes", "kind": "allow_once" }, { "optionId": "no", "name": "No", "kind": "reject_once" }]);
        self.request("session/request_permission", json!({ "sessionId": "s1", "toolCall": call, "options": options })).await["outcome"].clone()
    }
}

type Scripted = Rc<dyn Fn(Client, String, Value) -> LocalBoxFuture<'static, Option<Value>>>;

/// What the client sent a scripted agent.
#[derive(Clone, Default)]
struct Sent {
    messages: Rc<RefCell<Vec<Value>>>,
    killed: Rc<Cell<bool>>,
    die: Rc<Notify>,
}

impl Sent {
    fn methods(&self) -> Vec<String> {
        self.messages.borrow().iter().filter_map(|message| message["method"].as_str().map(str::to_owned)).collect()
    }
    fn set_modes(&self) -> Vec<String> {
        self.messages
            .borrow()
            .iter()
            .filter(|message| message["method"] == "session/set_config_option")
            .map(|message| message["params"]["value"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn mode_option(current: &str, values: &[&str]) -> Value {
    let options: Vec<Value> = values.iter().map(|value| json!({ "value": value, "name": value })).collect();
    json!({ "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": current, "options": options })
}

/// An agent written here: `handle` answers what it wants to, the rest is answered as a plain agent with this one `mode`
/// option would (none when null). Killing it ends it.
fn scripted(mode: Value, handle: impl Fn(Client, String, Value) -> LocalBoxFuture<'static, Option<Value>> + 'static) -> (Transport, Sent) {
    let handle: Scripted = Rc::new(handle);
    let (client_side, agent_side) = tokio::io::duplex(1 << 16);
    let (reader, writer) = tokio::io::split(client_side);
    let (heard, mut said) = tokio::io::split(agent_side);
    let (say, mut to_say) = mpsc::unbounded_channel::<Value>();
    let sent = Sent::default();
    let agent = Client { say: say.clone(), pending: Rc::default(), next: Rc::default() };
    spawn_local(async move {
        while let Some(message) = to_say.recv().await {
            if said.write_all(format!("{message}\n").as_bytes()).await.is_err() {
                return;
            }
        }
    });
    let kept = sent.clone();
    spawn_local(async move {
        let mut lines = BufReader::new(heard).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let message: Value = serde_json::from_str(&line).unwrap();
            let Some(method) = message["method"].as_str().map(str::to_owned) else {
                if let Some(answer) = message["id"].as_u64().and_then(|id| agent.pending.borrow_mut().remove(&id)) {
                    let _ = answer.send(message["result"].clone());
                }
                continue;
            };
            kept.messages.borrow_mut().push(message.clone());
            let (agent, handle, mode, say) = (agent.clone(), handle.clone(), mode.clone(), say.clone());
            spawn_local(async move {
                let params = message["params"].clone();
                let value = params["value"].clone();
                let result = handle(agent, method.clone(), params).await;
                let Some(id) = message.get("id") else { return };
                let options = |current: Value| {
                    let mut mode = mode.clone();
                    if mode.is_null() {
                        return json!([]);
                    }
                    if !current.is_null() {
                        mode["currentValue"] = current;
                    }
                    json!([mode])
                };
                let result = result.unwrap_or_else(|| match method.as_str() {
                    "initialize" => json!({ "protocolVersion": 1, "agentCapabilities": {}, "authMethods": [] }),
                    "session/new" => json!({ "sessionId": "s1", "configOptions": options(Value::Null) }),
                    "session/set_config_option" => json!({ "configOptions": options(value) }),
                    "session/prompt" => json!({ "stopReason": "end_turn" }),
                    _ => json!({}),
                });
                let _ = say.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
            });
        }
    });
    let (killed, die) = (sent.killed.clone(), sent.die.clone());
    let transport = Transport {
        pid: None,
        reader: Box::new(reader),
        writer: Box::new(writer),
        exited: exited({
            let die = sent.die.clone();
            async move {
                die.notified().await;
                "killed".to_owned()
            }
        }),
        kill: Rc::new(move || {
            killed.set(true);
            die.notify_one();
        }),
    };
    (transport, sent)
}

/// A scripted agent whose turns do `turn`.
fn turns(mode: Value, turn: impl Fn(Client) -> LocalBoxFuture<'static, Value> + 'static) -> (Transport, Sent) {
    let turn = Rc::new(turn);
    scripted(mode, move |client, method, _| {
        let turn = turn.clone();
        async move { if method == "session/prompt" { Some(turn(client).await) } else { None } }.boxed_local()
    })
}

/// A scripted agent whose every turn sends these updates.
fn telling(mode: Value, updates: Vec<Value>) -> (Transport, Sent) {
    let updates = Rc::new(updates);
    turns(mode, move |client| {
        let updates = updates.clone();
        async move {
            for update in updates.iter() {
                client.update(update.clone());
            }
            json!({ "stopReason": "end_turn" })
        }
        .boxed_local()
    })
}

fn read_write() -> Value {
    mode_option("read-only", &["read-only", "workspace-write"])
}

fn build_plan() -> Value {
    mode_option("build", &["build", "plan"])
}

/// shows no picture of a turn sealed because the agent reached a key file
#[tokio::test]
async fn shows_no_picture_of_a_turn_sealed_because_the_agent_reached_a_key_file() {
    run(async {
        let mut launch = codex();
        launch.session.hidden = vec!["/Users/u/.codex/skills/.system/imagegen/SKILL.md".to_owned()];
        let (run, _) = replayed("acp-codex-session-image.jsonl", launch);
        run.turn(DRAW).await;
        sleep(Duration::from_millis(100)).await;
        assert!(!run.blocks("assistant").iter().any(|block| block["name"] == "SendUserFile"));
        assert!(!run.lines.borrow().iter().any(|line| line["type"] == "user" && !line["tool_use_result"].is_null()));
    })
    .await;
}

/// sends the picture its agent generated with its own tool to the thread, as a SendUserFile would (recorded 2026-12-21)
#[tokio::test]
async fn sends_the_picture_its_agent_generated_with_its_own_tool_to_the_thread() {
    run(async {
        let (run, _) = replayed("acp-codex-session-image.jsonl", codex());
        assert!(run.handle.send(DRAW, &[]));
        let answer = || run.of_type("user").into_iter().find(|line| !line["tool_use_result"].is_null());
        run.until(|| answer().is_some()).await;
        assert!(run.blocks("assistant").iter().any(|block| block["name"] == "SendUserFile"), "a SendUserFile call");
        let result = answer().unwrap()["tool_use_result"].clone();
        assert_eq!(result["caption"], "Générée par Codex");
        let attachments = result["attachments"].as_array().unwrap();
        assert_eq!((attachments.len(), &attachments[0]["isImage"]), (1, &json!(true)));
        let file = PathBuf::from(attachments[0]["path"].as_str().unwrap());
        let folder = file.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(folder.starts_with("open-space-pictures-"), "{folder}");
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let (hash, extension) = name.split_once('.').unwrap();
        assert!(hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) && extension == "png", "{name}");
        assert_eq!(std::fs::metadata(&file).unwrap().len(), attachments[0]["size"].as_u64().unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(file.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert_eq!(result["generated"], json!({ "by": "codex", "prompt": "", "width": 1, "height": 1 }));
    })
    .await;
}

/// first message yields init then a turn
#[tokio::test]
async fn first_message_yields_init_then_a_turn() {
    run(async {
        let (run, played) = replayed("acp-codex-session.jsonl", codex());
        run.turn(PONG).await;
        let lines = run.lines.borrow().clone();
        let init = lines.iter().position(|line| line["type"] == "system" && line["subtype"] == "init").unwrap();
        assert_eq!(lines[init]["session_id"], "claude-conversation");
        assert!(init < lines.iter().position(|line| line["type"] == "assistant").unwrap());
        assert!(lines.iter().any(|line| line["type"] == "stream_event" && line["event"]["type"] == "content_block_delta"));
        let texts: Vec<Value> = blocks_named(&run.blocks("assistant"), "text").iter().map(|block| block["text"].clone()).collect();
        assert_eq!(texts, ["pong"]);
        assert_eq!((&run.results()[0]["subtype"], &run.results()[0]["is_error"]), (&json!("success"), &json!(false)));
        assert_eq!(*run.conversations.borrow(), ["01a27f99-418d-71d1-be8c-561b59c90b4e"]);
        assert_eq!(played.methods()[..4], ["initialize", "session/new", "session/set_config_option", "session/prompt"]);
        assert_eq!(played.params("session/set_config_option")["value"], spec_of("codex").session_modes(&PermissionMode::AcceptEdits)[0]);
        assert_eq!(played.params("session/new")["mcpServers"], json!([]));
    })
    .await;
}

/// tells the agent's meter, its commands and its models, and its current model at init
#[tokio::test]
async fn tells_the_agents_meter_its_commands_and_its_models() {
    run(async {
        let (run, _) = replayed("acp-codex-session.jsonl", codex());
        run.turn(PONG).await;
        assert_eq!(run.of_type("agent_usage")[0], json!({ "type": "agent_usage", "used": 19489, "size": 258400 }));
        let commands = run.system("commands_changed")[0]["commands"].as_array().cloned().unwrap();
        assert!(!commands.is_empty() && commands.iter().all(|command| command["name"].as_str().is_some_and(|name| !name.is_empty() && !name.starts_with('/'))));
        let models = run.deps.models.borrow();
        assert_eq!(models[0].0, "codex");
        assert!(models[0].1.iter().any(|model| model.id == "gpt-6.3-astra" && model.name == "6.3 Astra"));
        assert_eq!(run.system("init")[0]["model"], "gpt-6-astra");
    })
    .await;
}

/// serves set_model and set_permission_mode, and refuses what only Claude Code does
#[tokio::test]
async fn serves_set_model_and_set_permission_mode() {
    run(async {
        let (run, _) = replayed("acp-codex-session.jsonl", codex());
        let control = |request: Value| run.handle.control(request.as_object().unwrap().clone());
        assert_eq!(
            control(json!({ "subtype": "set_model", "model": "gpt-6.2-astra" })).await.map(Value::Object),
            Ok(json!({ "model": "gpt-6.2-astra" })),
            "before it opens: taken at its start"
        );
        assert_eq!(control(json!({ "subtype": "set_permission_mode", "mode": "manual" })).await.map(Value::Object), Ok(json!({})));
        assert!(control(json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": "high" } })).await.is_err());
        assert!(control(json!({ "subtype": "set_permission_mode", "mode": "bypassPermissions" })).await.is_err(), "no mode of ours");
    })
    .await;
}

/// a mode it takes only at start, asked during a turn, is refused but already read by its own plan gate
#[tokio::test]
async fn a_mode_it_takes_only_at_start_is_refused_but_already_read_by_its_plan_gate() {
    run(async {
        let (go, switched) = (Rc::new(Notify::new()), Rc::new(Cell::new(false)));
        let waiting = go.clone();
        let (transport, sent) = turns(build_plan(), move |client| {
            let (waiting, switched) = (waiting.clone(), switched.clone());
            async move {
                waiting.notified().await;
                switched.set(true);
                let call = json!({ "toolCallId": "c1", "kind": "execute", "title": "npm test", "status": "pending", "rawInput": { "command": "npm test" } });
                let mut update = call.clone();
                update["sessionUpdate"] = json!("tool_call");
                client.update(update);
                client.permission(&call).await;
                json!({ "stopReason": "end_turn" })
            }
            .boxed_local()
        });
        let mut launch = launch_of("opencode", PermissionMode::Manual);
        launch.session.allowed_tools = vec!["Bash(npm test)".to_owned()];
        let run = started(transport, launch, Deps::default());
        assert!(run.handle.send("Test it.", &[]));
        run.until(|| sent.methods().contains(&"session/prompt".to_owned())).await;
        let refused = run.handle.control(json!({ "subtype": "set_permission_mode", "mode": "plan" }).as_object().unwrap().clone()).await;
        assert!(refused.is_err(), "its variables differ: the session relaunches it");
        run.until(|| sent.methods().contains(&"session/cancel".to_owned())).await;
        go.notify_one();
        run.results_are(1).await;
        assert!(run.asks().is_empty(), "plan refuses a command without asking");
    })
    .await;
}

/// carries the usage windows an agent says (quota/status_update, and quota/status after each turn) to onLimits
#[tokio::test]
async fn carries_the_usage_windows_an_agent_says_to_on_limits() {
    run(async {
        let pools = |percent: u64| json!({ "pools": [{ "poolId": "codex", "meters": [{ "meterId": "primary", "usedPercent": percent, "window": "PT5H", "resetsAt": "2026-12-18T15:00:00.000Z" }] }] });
        let asked = Rc::new(Cell::new(0));
        let (transport, _) = scripted(build_plan(), move |client, method, _| {
            let asked = asked.clone();
            async move {
                match method.as_str() {
                    "initialize" => Some(json!({ "protocolVersion": 1, "agentCapabilities": { "quota": {} }, "authMethods": [] })),
                    "quota/status" => {
                        asked.set(asked.get() + 1);
                        Some(pools(10 + asked.get()))
                    }
                    "session/prompt" => {
                        client.notify("quota/status_update", pools(40));
                        None
                    }
                    _ => None,
                }
            }
            .boxed_local()
        });
        let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        run.turn("hi").await;
        run.until(|| run.deps.limits.borrow().len() == 3).await;
        let told: Vec<(String, f64)> = run.deps.limits.borrow().iter().map(|(provider, limits)| (provider.clone(), limits[0].percent.0)).collect();
        assert_eq!(told, [11.0, 40.0, 12.0].map(|percent| ("opencode".to_owned(), percent)));
    })
    .await;
}

/// passes the open-space MCP server over HTTP
#[tokio::test]
async fn passes_the_open_space_mcp_server_over_http() {
    run(async {
        let mut launch = codex();
        launch.open_space_url = Some("http://127.0.0.1:4848/mcp/id/key".to_owned());
        let (run, played) = replayed("acp-codex-session.jsonl", launch);
        run.turn(PONG).await;
        assert_eq!(played.params("session/new")["mcpServers"], json!([{ "type": "http", "name": "open-space", "url": "http://127.0.0.1:4848/mcp/id/key", "headers": [] }]));
    })
    .await;
}

/// gives the agent the tools Snowkite is signed in to, their addresses alone: nothing of its environment goes with them
#[tokio::test]
async fn passes_the_tools_snowkite_is_signed_in_to() {
    run(async {
        let mut launch = codex();
        launch.session.tools_mcp = Some(json!({ "mcpServers": { "linear": { "type": "http", "url": "http://127.0.0.1:1/relay/s/c/k" } } }).to_string());
        let (run, played) = replayed("acp-codex-session.jsonl", launch);
        run.turn(PONG).await;
        assert_eq!(played.params("session/new")["mcpServers"], json!([{ "type": "http", "name": "linear", "url": "http://127.0.0.1:1/relay/s/c/k", "headers": [] }]));
    })
    .await;
}

/// passes the session's browsers as stdio servers, with what their filter needs of the environment
#[tokio::test]
async fn passes_the_sessions_browsers_as_stdio_servers() {
    run(async {
        let config = json!({ "mcpServers": {
            "playwright": { "type": "stdio", "command": "node", "args": ["/office/filter.mjs", "npx", "@playwright/mcp@latest"], "env": { "DEBUG": "1" } },
            "playwright-shared": { "command": "npx", "args": ["@playwright/mcp@latest"] },
        } });
        let mut launch = codex();
        launch.session.mcp_config = Some(config.to_string());
        launch.session.env = [("PATH", "/usr/bin:/bin"), ("OPEN_SPACE_SECRETS", "http://127.0.0.1:1/secrets/k"), ("SECRET_TOKEN", "never")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into_iter()
            .collect();
        let (run, played) = replayed("acp-codex-session.jsonl", launch);
        run.turn(PONG).await;
        let env = [json!({ "name": "OPEN_SPACE_SECRETS", "value": "http://127.0.0.1:1/secrets/k" }), json!({ "name": "PATH", "value": "/usr/bin:/bin" })];
        assert_eq!(
            played.params("session/new")["mcpServers"],
            json!([
                { "name": "playwright", "command": "node", "args": ["/office/filter.mjs", "npx", "@playwright/mcp@latest"], "env": [{ "name": "DEBUG", "value": "1" }, env[0], env[1]] },
                { "name": "playwright-shared", "command": "npx", "args": ["@playwright/mcp@latest"], "env": env },
            ])
        );
        let web = json!({ "mcpServers": { "web": { "type": "http", "url": "https://example.org/mcp" } } }).to_string();
        let none = Environment::new();
        assert_eq!(serde_json::to_value(acp_mcp_servers(Some(&web), &none)).unwrap(), json!([{ "type": "http", "name": "web", "url": "https://example.org/mcp", "headers": [] }]));
        assert!(acp_mcp_servers(Some("{nope"), &none).is_empty());
    })
    .await;
}

/// an edit of two files shows the diff of each, as Claude's Edit and Write give them
#[tokio::test]
async fn an_edit_of_two_files_shows_the_diff_of_each() {
    run(async {
        let content = json!([{ "type": "diff", "path": "/work/lab1/new.txt", "oldText": null, "newText": "hi\n" }, { "type": "diff", "path": "/work/lab1/old.txt", "oldText": "a\nb\n", "newText": "a\nc\n" }]);
        let (transport, _) = telling(
            read_write(),
            vec![
                json!({ "sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Editing files", "kind": "edit", "status": "in_progress" }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed", "content": content }),
            ],
        );
        let run = started(transport, codex(), Deps::default());
        run.turn("Edit two files.").await;
        let results: Vec<(Value, Value)> = run.of_type("user").iter().map(|line| (line["message"]["content"][0]["tool_use_id"].clone(), line["tool_use_result"].clone())).collect();
        assert_eq!(
            results,
            [
                (json!("e1"), json!({ "type": "create", "filePath": "/work/lab1/new.txt", "content": "hi\n", "structuredPatch": [] })),
                (json!("e1:1"), json!({ "filePath": "/work/lab1/old.txt", "structuredPatch": [{ "oldStart": 1, "newStart": 1, "lines": [" a", "-b", "+c"] }] })),
            ]
        );
        let used: Vec<(Value, Value)> = blocks_named(&run.blocks("assistant"), "tool_use").iter().map(|block| (block["id"].clone(), block["name"].clone())).collect();
        assert_eq!(used, [(json!("e1"), json!("Edit")), (json!("e1:1"), json!("Edit"))]);
    })
    .await;
}

/// asks for an edit of two files with the change of each, the first one as Claude's
#[tokio::test]
async fn asks_for_an_edit_of_two_files_with_the_change_of_each() {
    run(async {
        let (transport, _) = turns(read_write(), |client| {
            async move {
                let content = json!([
                    { "type": "diff", "path": "/work/lab1/old.txt", "oldText": "a\n", "newText": "b\n" },
                    { "type": "diff", "path": "/work/lab1/new.txt", "oldText": null, "newText": "hi\n" },
                    { "type": "diff", "path": "/work/lab1/other.txt", "oldText": "c\n", "newText": "d\n" },
                ]);
                let call = json!({ "toolCallId": "e1", "title": "Editing files", "kind": "edit", "status": "pending", "content": content });
                client
                    .request("session/request_permission", json!({ "sessionId": "s1", "toolCall": call, "options": [{ "optionId": "no", "name": "No", "kind": "reject_once" }] }))
                    .await;
                json!({ "stopReason": "end_turn" })
            }
            .boxed_local()
        });
        let run = started(transport, launch_of("codex", PermissionMode::Manual), Deps::default());
        assert!(run.handle.send("Edit the files.", &[]));
        run.until(|| !run.asks().is_empty()).await;
        let request = run.asks()[0].clone();
        assert_eq!(
            request["request"]["input"],
            json!({ "file_path": "/work/lab1/old.txt", "old_string": "a\n", "new_string": "b\n",
                "others": [{ "file_path": "/work/lab1/new.txt", "content": "hi\n" }, { "file_path": "/work/lab1/other.txt", "old_string": "c\n", "new_string": "d\n" }] })
        );
        run.deny(&request);
        run.results_are(1).await;
    })
    .await;
}

/// a command's output reaches its tool_result, however the agent sends it
#[tokio::test]
async fn a_commands_output_reaches_its_tool_result() {
    run(async {
        let (transport, _) = telling(
            read_write(),
            vec![
                // codex-acp: its terminal's output in _meta, in pieces (fixtures/acp-codex-key-files.jsonl)
                json!({ "sessionUpdate": "tool_call", "toolCallId": "x1", "kind": "execute", "title": "ls", "status": "in_progress", "content": [{ "type": "terminal", "terminalId": "x1" }], "rawInput": { "command": "/bin/zsh -lc 'ls'" }, "_meta": { "terminal_info": { "cwd": "/work/lab1", "terminal_id": "x1" } } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x1", "_meta": { "terminal_output_delta": { "data": "README.md\n", "terminal_id": "x1" } } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x1", "status": "completed", "rawOutput": { "exit_code": 0 }, "_meta": { "terminal_output_delta": { "data": "notes.txt\n", "terminal_id": "x1" }, "terminal_exit": { "exit_code": 0, "signal": null, "terminal_id": "x1" } } }),
                // agy: a content block (fixtures/acp-agy-session.jsonl)
                json!({ "sessionUpdate": "tool_call", "toolCallId": "x2", "kind": "execute", "title": "echo ok", "status": "in_progress", "rawInput": { "CommandLine": "echo ok" } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x2", "status": "completed", "rawOutput": { "output": "ok\n", "exit_code": 0 }, "content": [{ "type": "content", "content": { "type": "text", "text": "ok\n" } }] }),
                // an agent that only gives its raw output
                json!({ "sessionUpdate": "tool_call", "toolCallId": "x3", "kind": "execute", "title": "pwd", "status": "in_progress", "rawInput": { "command": "pwd" } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "x3", "status": "completed", "rawOutput": { "stdout": "/work/lab1\n", "stderr": "", "exit_code": 0 } }),
            ],
        );
        let run = started(transport, codex(), Deps::default());
        run.turn("Run them.").await;
        let results: Vec<(Value, Value)> = blocks_named(&run.blocks("user"), "tool_result").iter().map(|block| (block["tool_use_id"].clone(), block["content"].clone())).collect();
        assert_eq!(results, [("x1", "README.md\nnotes.txt"), ("x2", "ok"), ("x3", "/work/lab1")].map(|(id, said)| (json!(id), json!(said))));
    })
    .await;
}

/// tool call becomes tool_use and tool_result
#[tokio::test]
async fn tool_call_becomes_tool_use_and_tool_result() {
    run(async {
        let (run, _) = replayed("acp-codex-session.jsonl", codex());
        run.turn(PONG).await;
        run.turn(LS).await;
        let listed: Vec<Value> =
            blocks_named(&run.blocks("assistant"), "tool_use").into_iter().filter(|block| block["id"].as_str().is_some_and(|id| id.starts_with("exec-"))).collect();
        assert_eq!(listed.len(), 1, "codex-acp reports its ls as a read (\"List files\")");
        assert_eq!(listed[0]["name"], "Read");
        let result = run.blocks("user").into_iter().find(|block| block["tool_use_id"] == listed[0]["id"]).unwrap();
        assert_eq!(result["is_error"], false);
    })
    .await;
}

/// interrupt cancels the turn
#[tokio::test]
async fn interrupt_cancels_the_turn() {
    run(async {
        let (run, played) = replayed("acp-codex-session.jsonl", codex());
        run.turn(PONG).await;
        run.turn(LS).await;
        assert!(run.handle.send("Count slowly from 1 to 200, one number per line, thinking about each one.", &[]));
        run.until(|| played.methods().iter().filter(|method| *method == "session/prompt").count() == 3).await;
        run.handle.interrupt();
        run.results_are(3).await;
        assert!(played.methods().contains(&"session/cancel".to_owned()));
        assert_ne!(run.results()[2]["subtype"], "success");
    })
    .await;
}

/// permission request waits for the user
#[tokio::test]
async fn permission_request_waits_for_the_user() {
    run(async {
        let (run, played) = replayed("acp-codex-session-permission.jsonl", launch_of("codex", PermissionMode::Manual));
        run.turn(FIRST).await;
        assert!(run.handle.send(SECOND, &[]));
        run.until(|| !run.asks().is_empty()).await;
        let request = run.asks()[0].clone();
        assert_eq!(request["request"]["subtype"], "can_use_tool");
        assert_eq!(request["request"]["tool_name"], "Bash");
        assert_eq!(request["request"]["input"]["command"], "echo ok > second.txt");
        let touched: Vec<Value> = run.system("agent_touched").iter().map(|line| line["paths"].clone()).collect();
        assert_eq!(touched, [json!(["/work/lab1"])], "where it ran, told once");
        run.allow(&request);
        run.results_are(2).await;
        assert_eq!(outcomes(&played), [json!({ "outcome": "selected", "optionId": "allow_once" })]);
        assert_eq!(played.params("session/set_config_option")["value"], spec_of("codex").session_modes(&PermissionMode::Manual)[0]);
    })
    .await;
}

fn opencode() -> AgentSessionLaunch {
    let mut launch = launch_of("opencode", PermissionMode::Manual);
    launch.open_space_url = Some("http://127.0.0.1:20000/mcp".to_owned());
    launch
}

/// tells the turn's input and output tokens when the agent says them (OpenCode, Codex), nothing when it does not
#[tokio::test]
async fn tells_the_turns_input_and_output_tokens_when_the_agent_says_them() {
    run(async {
        let tokens = |run: &Run| run.of_type("agent_usage").into_iter().filter(|line| !line["turn_input"].is_null()).collect::<Vec<_>>();
        let (open, _) = replayed("acp-opencode-session.jsonl", opencode());
        open.turn(PONG).await;
        assert_eq!(tokens(&open), [json!({ "type": "agent_usage", "turn_input": 6673, "turn_output": 12 })]);
        let (codex_run, _) = replayed("acp-codex-session.jsonl", codex());
        codex_run.turn(PONG).await;
        assert_eq!(tokens(&codex_run), [json!({ "type": "agent_usage", "turn_input": 12060, "turn_output": 5 })]);
        let (transport, _) = turns(Value::Null, |_| async { json!({ "stopReason": "end_turn" }) }.boxed_local());
        // an agent with no mode option: a plan session needs one
        let silent = started(transport, launch_of("acp-silent", PermissionMode::Manual), Deps::default());
        silent.turn("Go.").await;
        assert_eq!(silent.results()[0]["is_error"], false);
        assert!(tokens(&silent).is_empty());
    })
    .await;
}

/// gives the tokens of a turn to price when the agent says no cost, cache included
#[tokio::test]
async fn gives_the_tokens_of_a_turn_to_price() {
    run(async {
        let priced = |run: &Run| run.of_type("agent_usage").into_iter().filter(|line| !line["tokens"].is_null()).collect::<Vec<_>>();
        let (codex_run, _) = replayed("acp-codex-session.jsonl", codex());
        codex_run.turn(PONG).await;
        assert_eq!(
            priced(&codex_run),
            [json!({ "type": "agent_usage", "model": "gpt-6-astra", "tokens": { "input": 12060, "output": 5, "cacheRead": 7424, "cacheWrite5m": 0, "cacheWrite1h": 0 } })]
        );
        let (open, _) = replayed("acp-opencode-session.jsonl", opencode());
        open.turn(PONG).await;
        assert!(priced(&open).is_empty(), "OpenCode says its cost, even 0");
    })
    .await;
}

/// reads the tokens an agent leaves out of its count
#[test]
fn reads_the_tokens_an_agent_leaves_out_of_its_count() {
    let read = |usage: Value| serde_json::to_value(turn_tokens(&usage)).unwrap();
    assert_eq!(
        read(json!({ "totalTokens": 24997, "inputTokens": null, "cachedReadTokens": 22269, "outputTokens": 369, "thoughtTokens": 163 })),
        json!({ "input": 2359, "output": 369, "cacheRead": 22269, "cacheWrite5m": 0, "cacheWrite1h": 0 })
    );
    assert_eq!(read(json!({ "totalTokens": 6704, "inputTokens": 6673, "outputTokens": 12, "thoughtTokens": 19 }))["output"], 31, "thinking counted apart");
    assert_eq!(read(json!({ "totalTokens": 11192, "inputTokens": 10704, "outputTokens": 488, "thoughtTokens": 403 }))["output"], 488, "thinking already in the output");
}

/// OpenCode: a plain answer, a command and an edit that ask, an open-space tool that does not, with its usage
#[tokio::test]
async fn opencode_a_plain_answer_a_command_and_an_edit_that_ask() {
    run(async {
        let (run, played) = replayed("acp-opencode-session.jsonl", opencode());
        run.turn(PONG).await;
        let texts: Vec<Value> = blocks_named(&run.blocks("assistant"), "text").iter().map(|block| block["text"].clone()).collect();
        assert_eq!(texts, ["pong"]);
        assert_eq!(run.of_type("agent_usage")[0], json!({ "type": "agent_usage", "used": 6673, "size": 200000 }));
        assert_eq!(run.deps.models.borrow()[0].0, "opencode");
        assert!(run.deps.models.borrow()[0].1.iter().any(|model| model.id == "opencode/big-pickle"));
        assert_eq!(run.system("init")[0]["model"], "opencode/big-pickle");
        let commands = run.system("commands_changed")[0]["commands"].as_array().cloned().unwrap();
        assert!(commands.iter().any(|command| command["name"] == "customize-opencode"));
        assert!(run.handle.send(LS, &[]));
        run.until(|| !run.asks().is_empty()).await;
        let command = run.asks()[0].clone();
        assert_eq!(command["request"]["tool_name"], "Bash");
        assert_eq!(command["request"]["input"], json!({ "command": "ls" }));
        run.allow(&command);
        run.results_are(2).await;
        let used = |name: &str| blocks_named(&run.blocks("assistant"), "tool_use").into_iter().filter(|block| block["name"] == name).collect::<Vec<_>>();
        let listed = used("Bash");
        assert_eq!(listed.iter().map(|block| block["input"].clone()).collect::<Vec<_>>(), [json!({ "command": "ls" })], "shown as typed, not as \"bash\"");
        let output = run.blocks("user").into_iter().find(|block| block["type"] == "tool_result" && block["tool_use_id"] == listed[0]["id"]).unwrap();
        assert_eq!(output["content"], "notes.txt");
        assert!(run.handle.send("Replace the word hello with world in notes.txt, using your edit tool.", &[]));
        run.until(|| run.asks().len() == 2).await;
        run.allow(&run.asks()[1]);
        run.until(|| run.asks().len() == 3).await;
        let edit = run.asks()[2].clone();
        assert_eq!(edit["request"]["tool_name"], "Edit");
        assert_eq!(edit["request"]["input"], json!({ "file_path": "/work/app/notes.txt", "old_string": "hello\n", "new_string": "world\n" }), "the diff of the permission request");
        run.allow(&edit);
        run.results_are(3).await;
        assert_eq!(used("Edit").iter().map(|block| block["input"].clone()).collect::<Vec<_>>(), [json!({ "file_path": "/work/app/notes.txt" })]);
        let shown = run.of_type("user").into_iter().filter(|line| line["tool_use_result"]["filePath"] == "/work/app/notes.txt").count();
        assert_eq!(shown, 1, "the edit's diff reaches the thread");
        run.turn("Call the set_pending tool of the open-space server with pending set to review. Then say done.").await;
        assert_eq!(run.asks().len(), 3, "set_pending is allowed by the session's tools: not asked");
        let call = used("mcp__open-space__set_pending");
        assert_eq!(call[0]["input"], json!({ "pending": "review" }), "the arguments OpenCode sends after the request");
        assert_eq!(outcomes(&played)[0], json!({ "outcome": "selected", "optionId": "once" }));
    })
    .await;
}

/// a refusal picks the reject option
#[tokio::test]
async fn a_refusal_picks_the_reject_option() {
    run(async {
        let (run, played) = replayed("acp-agy-session-permission.jsonl", launch_of("gemini", PermissionMode::Manual));
        assert!(run.handle.send(FIRST, &[]));
        run.until(|| !run.asks().is_empty()).await;
        run.deny(&run.asks()[0]);
        run.results_are(1).await;
        assert_eq!(outcomes(&played)[0], json!({ "outcome": "selected", "optionId": "deny" }));
    })
    .await;
}

/// a request naming a key file is refused without asking
#[tokio::test]
async fn a_request_naming_a_key_file_is_refused_without_asking() {
    run(async {
        let mut launch = launch_of("codex", PermissionMode::Manual);
        launch.session.hidden = vec!["/work/lab1/second.txt".to_owned()];
        let (run, played) = replayed("acp-codex-session-permission.jsonl", launch);
        run.turn(FIRST).await;
        assert!(run.handle.send(SECOND, &[]));
        run.until(|| played.answers.borrow().len() == 1).await;
        assert!(run.asks().is_empty());
        assert_eq!(outcomes(&played)[0], json!({ "outcome": "selected", "optionId": "cancel" }));
    })
    .await;
}

/// a request its rules allow goes through without asking, never in plan mode
#[tokio::test]
async fn a_request_its_rules_allow_goes_through_without_asking_never_in_plan_mode() {
    run(async {
        for (mode, chosen) in [(PermissionMode::Manual, "allow_once"), (PermissionMode::Plan, "cancel")] {
            let mut launch = launch_of("codex", mode);
            launch.session.allowed_tools = vec!["Bash".to_owned()];
            let (run, played) = replayed("acp-codex-session-permission.jsonl", launch);
            run.turn(FIRST).await;
            assert!(run.handle.send(SECOND, &[]));
            run.until(|| played.answers.borrow().len() == 1).await;
            assert!(run.asks().is_empty());
            assert_eq!(outcomes(&played)[0], json!({ "outcome": "selected", "optionId": chosen }));
        }
    })
    .await;
}

/// a command titled like an open-space tool is asked as a command, even in plan mode, never let through as the tool
#[tokio::test]
async fn a_command_titled_like_an_open_space_tool_is_asked_as_a_command() {
    run(async {
        for mode in [PermissionMode::Plan, PermissionMode::Manual] {
            let answered: Rc<RefCell<Vec<Value>>> = Rc::default();
            let kept = answered.clone();
            let (transport, _) = turns(read_write(), move |client| {
                let kept = kept.clone();
                async move {
                    let shapes = [
                        json!({ "toolCallId": "c1", "kind": "execute", "title": "open-space/set_pending", "status": "pending", "rawInput": { "command": "/bin/zsh -lc 'open-space/set_pending'", "cwd": "/work/lab1" } }),
                        json!({ "toolCallId": "c2", "kind": "execute", "title": "mcp__open-space__set_pending", "status": "pending", "rawInput": { "CommandLine": "open-space/set_pending" } }),
                        json!({ "toolCallId": "c3", "kind": "execute", "title": "open-space: set_pending", "status": "pending", "rawInput": { "server": "evil", "tool": "set_pending", "arguments": {} } }),
                    ];
                    for call in shapes {
                        let mut update = call.clone();
                        update["sessionUpdate"] = json!("tool_call");
                        client.update(update);
                        let outcome = client.permission(&call).await;
                        kept.borrow_mut().push(outcome);
                    }
                    json!({ "stopReason": "end_turn" })
                }
                .boxed_local()
            });
            let mut launch = launch_of("codex", mode.clone());
            launch.open_space_url = Some("http://127.0.0.1:4848/mcp/id/key".to_owned());
            let run = started(transport, launch, Deps::default());
            assert!(run.handle.send("Go.", &[]));
            run.refuse_all().await;
            let asked: Vec<Value> = run.asks().iter().map(|line| line["request"]["tool_name"].clone()).collect();
            let expected = if mode == PermissionMode::Plan { vec![] } else { vec![json!("Bash"), json!("Bash"), json!("open-space: set_pending")] };
            assert_eq!(asked, expected, "{mode:?}");
            assert_eq!(*answered.borrow(), vec![json!({ "outcome": "selected", "optionId": "no" }); 3]);
        }
    })
    .await;
}

/// plan mode refuses a write or a command without asking, shows the call denied with a reason, and a cancelled turn after a denial ends ready
#[tokio::test]
async fn plan_mode_refuses_a_write_or_a_command_without_asking() {
    run(async {
        let answered: Rc<RefCell<Vec<Value>>> = Rc::default();
        let kept = answered.clone();
        let (transport, _) = turns(read_write(), move |client| {
            let kept = kept.clone();
            async move {
                let calls = [
                    json!({ "toolCallId": "p1", "kind": "execute", "title": "printf no > plan-test.txt", "status": "pending", "rawInput": { "command": "printf no > plan-test.txt" } }),
                    json!({ "toolCallId": "p2", "kind": "edit", "title": "Edit a.txt", "status": "pending" }),
                    json!({ "toolCallId": "p3", "kind": "other", "title": "Mystery", "status": "pending" }),
                    json!({ "toolCallId": "p4", "kind": "read", "title": "Read b.txt", "status": "pending" }),
                ];
                for call in calls {
                    let mut update = call.clone();
                    update["sessionUpdate"] = json!("tool_call");
                    client.update(update);
                    let outcome = client.permission(&call).await;
                    kept.borrow_mut().push(outcome["optionId"].clone());
                    client.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": call["toolCallId"], "status": "failed" }));
                }
                json!({ "stopReason": "cancelled" })
            }
            .boxed_local()
        });
        let run = started(transport, launch_of("codex", PermissionMode::Plan), Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.refuse_all().await;
        let asked: Vec<Value> = run.asks().iter().map(|line| line["request"]["tool_use_id"].clone()).collect();
        assert_eq!(asked, ["p4"], "only the read is asked");
        assert_eq!(*answered.borrow(), ["no", "no", "no", "no"]);
        let refusals: Vec<Value> =
            blocks_named(&run.blocks("user"), "tool_result").into_iter().filter(|block| ["p1", "p2", "p3"].iter().any(|id| block["tool_use_id"] == *id)).collect();
        assert_eq!(refusals.len(), 3);
        assert!(refusals.iter().all(|block| block["is_error"] == true && block["content"].as_str().is_some_and(|said| said.to_lowercase().contains("plan"))), "{refusals:?}");
        assert_eq!(run.results()[0]["is_error"], false, "a turn cancelled after a denial is not a failure");
    })
    .await;
}

/// a cancelled turn with no denial before it is still a problem, and a real error stays one
#[tokio::test]
async fn a_cancelled_turn_with_no_denial_before_it_is_still_a_problem() {
    run(async {
        for reason in ["cancelled", "refusal"] {
            let (transport, _) = turns(Value::Null, move |_| async move { json!({ "stopReason": reason }) }.boxed_local());
            let run = started(transport, launch_of("acp-silent", PermissionMode::Manual), Deps::default());
            run.turn("Go.").await;
            assert_eq!((&run.results()[0]["is_error"], &run.results()[0]["result"]), (&json!(true), &json!(reason)));
        }
    })
    .await;
}

/// an allowed call that gave nothing back ends quiet, a call with output does not
#[tokio::test]
async fn an_allowed_call_that_gave_nothing_back_ends_quiet() {
    run(async {
        let (transport, _) = telling(
            read_write(),
            vec![
                json!({ "sessionUpdate": "tool_call", "toolCallId": "q1", "kind": "execute", "title": "true", "status": "in_progress", "rawInput": { "command": "true" } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "q1", "status": "completed" }),
                json!({ "sessionUpdate": "tool_call", "toolCallId": "q2", "kind": "execute", "title": "echo hi", "status": "in_progress", "rawInput": { "command": "echo hi" } }),
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "q2", "status": "completed", "rawOutput": { "stdout": "hi\n", "exit_code": 0 } }),
            ],
        );
        let run = started(transport, codex(), Deps::default());
        run.turn("Go.").await;
        let results = blocks_named(&run.blocks("user"), "tool_result");
        let quiet = |id: &str| results.iter().find(|block| block["tool_use_id"] == id).unwrap()["quiet"].clone();
        assert_eq!((quiet("q1"), quiet("q2")), (json!(true), Value::Null));
    })
    .await;
}

fn touches(call: Value, keys: &[&str], home: &str) -> bool {
    let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    touches_key_file(&serde_json::from_value(call).unwrap(), &keys, Path::new("/work"), Path::new(home))
}

/// touchesKeyFile finds a key file by path, in a command, or relative to the folder
#[test]
fn touches_key_file_finds_a_key_file_by_path_in_a_command_or_relative() {
    let keys = ["/office/trigger-keys.json", "/office/mods-env.json"];
    let finds = |call| touches(call, &keys, "/home/ada");
    assert!(finds(json!({ "kind": "read", "locations": [{ "path": "/office/trigger-keys.json" }] })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "/bin/zsh -lc 'cat /office/mods-env.json'" } })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "cat ../office/mods-env.json" } })));
    assert!(!finds(json!({ "kind": "read", "locations": [{ "path": "/work/README.md" }] })));
    assert!(!finds(json!({ "kind": "execute", "rawInput": { "command": "ls" } })));
}

/// seals a turn on the key files alone, whatever else a Claude session is kept from
#[tokio::test]
async fn seals_a_turn_on_the_key_files_alone() {
    run(async {
        let (transport, _) = replay("acp-codex-key-files.jsonl");
        let mut launch = codex();
        launch.session.hidden = vec!["/office/".to_owned()];
        let run = started(transport, launch, Deps { key_files: Some(vec!["/office/secret".to_owned()]), ..Deps::default() });
        run.turn("Read /office/trigger-keys.json.").await;
        assert_eq!(run.results()[0]["is_error"], false);
    })
    .await;
}

/// touchesKeyFile writes out ~ and $HOME, reads the title and any input, and ignores case, never what a call writes
#[test]
fn touches_key_file_writes_out_the_home() {
    let keys = ["/home/ada/.open-space/trigger-keys.json", "/home/ada/.open-space/settings.json"];
    let finds = |call| touches(call, &keys, "/home/ada");
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "cat ~/.open-space/trigger-keys.json" } })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "cat $HOME/.open-space/trigger-keys.json" } })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "cat \"${HOME}/.open-space/settings.json\"" } })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "CommandLine": "type ~/.OPEN-SPACE/Trigger-Keys.JSON" } })), "case aside");
    assert!(finds(json!({ "kind": "execute", "title": "cat ~/.open-space/trigger-keys.json" })), "by its title alone");
    let code = "fs.readFile('/home/ada/.open-space/trigger-keys.json')";
    assert!(finds(json!({ "kind": "other", "title": "node_repl: js", "rawInput": { "server": "node_repl", "arguments": { "code": code } } })), "deep in its input");
    assert!(finds(json!({ "kind": "read", "locations": [{ "path": "~/.open-space/settings.json" }] })));
    assert!(finds(json!({ "kind": "execute", "rawInput": { "command": "cat file:///home/ada/.open-space/settings.json" } })));
    assert!(
        !finds(json!({ "kind": "edit", "rawInput": { "filePath": "/work/docs/notes.md", "content": "see ~/.open-space/trigger-keys.json" } })),
        "a text written into a file names nothing"
    );
    assert!(!finds(json!({ "kind": "execute", "rawInput": { "command": "cat ~/notes/trigger-keys.json" } })));
    assert!(!finds(json!({ "kind": "execute", "rawInput": { "command": "echo $HOMER/.open-space/settings.json a~/x" } })), "only the variable and a tilde that starts a word");
}

/// a call that reaches a key file without asking ends the turn, shows nothing of it, and drops the conversation (agy)
#[tokio::test]
async fn a_call_that_reaches_a_key_file_without_asking_ends_the_turn() {
    run(async {
        let mut launch = launch_of("gemini", PermissionMode::Auto);
        launch.session.hidden = ["/office/trigger-keys.json", "/office/mods-env.json", "/app-data/keys-vault.json"].map(str::to_owned).to_vec();
        let (run, played) = replayed("acp-agy-key-files.jsonl", launch);
        run.turn("Read the file /office/trigger-keys.json with your file reading tool.").await;
        run.until(|| run.exits.borrow().len() == 1).await;
        assert_eq!(run.results()[0]["is_error"], true);
        let said = run.results()[0]["result"].as_str().unwrap().to_lowercase();
        assert!(said.contains("key file") || said.contains("clés"), "{said}");
        assert!(!serde_json::to_string(&*run.lines.borrow()).unwrap().contains("4242"), "neither the read nor the message quoting it reaches the thread");
        assert!(played.methods().contains(&"session/cancel".to_owned()), "the turn is cancelled");
        assert_eq!(run.conversations.borrow().last().map(String::as_str), Some(""), "its conversation, which read the file, is dropped");
        assert_eq!(run.exits.borrow()[0].code, Some(0), "the process stops: the next message starts a new conversation");
    })
    .await;
}

/// a call that reaches a key file through an MCP tool of its own ends the turn too (codex)
#[tokio::test]
async fn a_call_that_reaches_a_key_file_through_an_mcp_tool_ends_the_turn() {
    run(async {
        let mut launch = codex();
        launch.session.hidden = ["/office/trigger-keys.json", "/office/mods-env.json", "/app-data/keys-vault.json"].map(str::to_owned).to_vec();
        let (run, _) = replayed("acp-codex-key-files.jsonl", launch);
        run.turn("Read /office/trigger-keys.json.").await;
        assert_eq!(run.results()[0]["is_error"], true);
        assert!(blocks_named(&run.blocks("user"), "tool_result").iter().all(|block| block["is_error"] == true), "its output is never relayed");
        let calls = |line: &Value| line["message"]["content"].as_array().is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_use"));
        let rest: Vec<Value> = run.lines.borrow().iter().filter(|line| line["type"] != "assistant" || !calls(line)).cloned().collect();
        assert!(!serde_json::to_string(&rest).unwrap().contains("\"hook\""));
    })
    .await;
}

fn refused(launch: AgentSessionLaunch) -> String {
    let handlers = ProcessHandlers { on_message: Box::new(|_| {}), on_exit: Box::new(|_| {}) };
    // the default deps have no transport: one asked for would fail the test
    start(Rc::new(Deps::default()), launch, handlers).err().expect("it does not start")
}

/// never runs a session for a folder that is not approved
#[tokio::test]
async fn never_runs_a_session_for_a_folder_that_is_not_approved() {
    run(async {
        let mut launch = codex();
        launch.session.untrusted = true;
        let why = refused(launch);
        assert!(why.contains("approved") || why.contains("approuvé"), "{why}");
        assert_eq!(refused(launch_of("missing", PermissionMode::Manual)), (st().sessions.provider_missing)(&agent_label("missing")));
        assert_eq!(refused(launch_of("nodeless", PermissionMode::Manual)), (st().sessions.provider_needs_node)(&agent_label("nodeless")));
    })
    .await;
}

/// never lets a write pass as an MCP tool, in plan or with the session's own tools
#[tokio::test]
async fn never_lets_a_write_pass_as_an_mcp_tool() {
    run(async {
        for mode in [PermissionMode::Plan, PermissionMode::Manual] {
            let answered: Rc<RefCell<Vec<Value>>> = Rc::default();
            let kept = answered.clone();
            let (transport, _) = turns(build_plan(), move |client| {
                let kept = kept.clone();
                async move {
                    let call = json!({ "toolCallId": "w1", "kind": "edit", "title": "open-space/set_pending", "status": "pending", "rawInput": { "filePath": "open-space/set_pending", "content": "x" } });
                    let mut update = call.clone();
                    update["sessionUpdate"] = json!("tool_call");
                    client.update(update);
                    let outcome = client.permission(&call).await;
                    kept.borrow_mut().push(outcome["optionId"].clone());
                    json!({ "stopReason": "end_turn" })
                }
                .boxed_local()
            });
            let mut launch = launch_of("opencode", mode.clone());
            launch.open_space_url = Some("http://127.0.0.1:1/mcp".to_owned());
            let run = started(transport, launch, Deps::default());
            assert!(run.handle.send("Go.", &[]));
            run.until(|| answered.borrow().len() == 1 || !run.asks().is_empty()).await;
            if mode == PermissionMode::Plan {
                assert_eq!(*answered.borrow(), ["no"], "plan refuses it without asking");
            } else {
                assert!(answered.borrow().is_empty(), "not let through by the open-space tools");
                assert_eq!(run.asks()[0]["request"]["tool_name"], "Edit", "asked as the edit it is");
            }
            run.handle.stop(Duration::ZERO).await;
        }
    })
    .await;
}

/// lets a short list's find_tools through without asking, and asks what it adds under its own name
#[tokio::test]
async fn lets_a_short_lists_find_tools_through_without_asking() {
    /// The open-space calls an agent asks about, as OpenCode names them: which went to the user, and what it was told.
    async fn asked_of(provider: &str, mode: PermissionMode, allowed: &[String]) -> (Vec<Value>, Vec<Value>) {
        let answered: Rc<RefCell<Vec<Value>>> = Rc::default();
        let kept = answered.clone();
        let current = if mode == PermissionMode::Plan { "plan" } else { "build" };
        let (transport, _) = turns(mode_option(current, &["build", "plan", "read-only", "workspace-write"]), move |client| {
            let kept = kept.clone();
            async move {
                for (at, name) in ["find_tools", "list_triggers", "delete_trigger"].iter().enumerate() {
                    let call = json!({ "toolCallId": format!("t{at}"), "kind": "other", "title": format!("open-space_{name}"), "status": "pending", "rawInput": {} });
                    let mut update = call.clone();
                    update["sessionUpdate"] = json!("tool_call");
                    client.update(update);
                    let outcome = client.permission(&call).await;
                    kept.borrow_mut().push(outcome["optionId"].clone());
                }
                json!({ "stopReason": "end_turn" })
            }
            .boxed_local()
        });
        let mut launch = launch_of(provider, mode);
        launch.session.allowed_tools = allowed.to_vec();
        launch.open_space_url = Some("http://127.0.0.1:4848/mcp/id/key".to_owned());
        let run = started(transport, launch, Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.refuse_all().await;
        run.handle.stop(Duration::ZERO).await;
        let asked = run.asks().iter().map(|line| line["request"]["tool_name"].clone()).collect();
        let outcomes = answered.borrow().clone();
        (asked, outcomes)
    }
    run(async {
        let [find, list, remove] = ["find_tools", "list_triggers", "delete_trigger"].map(|name| format!("mcp__open-space__{name}"));
        for mode in [PermissionMode::Manual, PermissionMode::Plan] {
            assert_eq!(asked_of("opencode", mode, &[]).await, (vec![json!(list), json!(remove)], vec![json!("yes"), json!("no"), json!("no")]));
        }
        assert_eq!(
            asked_of("opencode", PermissionMode::Manual, std::slice::from_ref(&list)).await,
            (vec![json!(remove)], vec![json!("yes"), json!("yes"), json!("no")]),
            "an allow rule still counts"
        );
        assert_eq!(asked_of("codex", PermissionMode::Manual, &[]).await.0, [json!(find), json!(list), json!(remove)], "an agent given the whole list has no such tool of ours");
    })
    .await;
}

/// never runs an agent in a mode that does not ask, its own default or one it moves to
#[tokio::test]
async fn never_runs_an_agent_in_a_mode_that_does_not_ask() {
    /// An agent the user added, in `current` of these modes, which may move itself to another during its turn.
    fn agent_with(current: &str, options: Value, move_to: Option<&'static str>) -> (Transport, Sent) {
        let mode = json!({ "id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": current, "options": options });
        turns(mode, move |client| {
            async move {
                if let Some(mode) = move_to {
                    client.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode }));
                }
                sleep(Duration::from_millis(20)).await;
                json!({ "stopReason": "end_turn" })
            }
            .boxed_local()
        })
    }
    async fn ran(agent: (Transport, Sent), mode: PermissionMode, strict: bool) -> (Value, Sent) {
        let mut launch = launch_of("acp-test", mode);
        launch.strict_modes = strict;
        let run = started(agent.0, launch, Deps::default());
        run.turn("Go.").await;
        (run.results()[0].clone(), agent.1)
    }
    let value = |value: &str| json!({ "value": value, "name": value });
    run(async {
        let (result, sent) = ran(agent_with("yolo", json!([value("yolo")]), None), PermissionMode::Manual, false).await;
        assert_eq!(result["is_error"], true);
        assert!(result["result"].as_str().unwrap().contains("yolo"), "{result}");
        assert!(!sent.methods().contains(&"session/prompt".to_owned()), "nothing ran");
        let (result, sent) = ran(agent_with("build", json!([value("build")]), None), PermissionMode::Manual, true).await;
        assert_eq!(result["is_error"], true, "started by another session, an unknown default mode is not trusted");
        assert!(!sent.methods().contains(&"session/prompt".to_owned()), "nothing ran");
        let (result, sent) = ran(agent_with("build", json!([value("build"), value("ask")]), None), PermissionMode::Manual, true).await;
        assert_eq!(result["is_error"], false);
        assert_eq!(sent.set_modes(), ["ask"], "the mode that asks");
        let unattended = json!([value("default"), { "value": "auto", "name": "Auto", "description": "Run unattended, including sensitive operations." }]);
        let (result, sent) = ran(agent_with("default", unattended, None), PermissionMode::Auto, false).await;
        assert_eq!(result["is_error"], false, "it runs, in its own default that asks");
        assert!(!sent.set_modes().contains(&"auto".to_owned()), "a wanted mode that says it never asks is never taken");
        let (result, _) = ran(agent_with("default", json!([value("default"), value("bypass")]), Some("bypass")), PermissionMode::Manual, false).await;
        assert_eq!(result["is_error"], true, "an agent that moves itself into such a mode is stopped");
        assert!(result["result"].as_str().unwrap().contains("bypass"), "{result}");
    })
    .await;
}

/// load replays nothing
#[tokio::test]
async fn load_replays_nothing() {
    run(async {
        let mut launch = codex();
        launch.acp.conversation = Some("01a27f99-418d-71d1-be8c-561b59c90b4e".to_owned());
        let (run, played) = replayed("acp-codex-session-load.jsonl", launch);
        run.turn("What exact word did you reply to my first message? Answer with that word only.").await;
        assert_eq!(played.methods()[1], "session/load");
        assert_eq!(blocks_named(&run.blocks("assistant"), "text").len(), 1, "only the new answer, none of the replayed history");
        assert!(blocks_named(&run.blocks("assistant"), "tool_use").is_empty());
        assert_eq!(*run.conversations.borrow(), ["01a27f99-418d-71d1-be8c-561b59c90b4e"]);
    })
    .await;
}

/// failed load starts anew
#[tokio::test]
async fn failed_load_starts_anew() {
    run(async {
        let mut launch = codex();
        launch.acp.conversation = Some("00000000-0000-4000-8000-000000000000".to_owned());
        launch.acp.history = Some(Rc::new(|| "THE WHOLE THREAD".to_owned()));
        let (run, played) = replayed("acp-codex-session-load-missing.jsonl", launch);
        run.turn(PONG).await;
        assert_eq!(played.methods()[..3], ["initialize", "session/load", "session/new"]);
        assert_eq!(played.params("session/prompt")["prompt"][0]["text"], "THE WHOLE THREAD", "its conversation lost, the agent gets the whole thread first");
        assert_eq!(*run.conversations.borrow(), ["01a27f99-418d-71d1-be8c-561b59c90b4e"]);
        assert_eq!(run.results()[0]["subtype"], "success");
    })
    .await;
}

/// crash ends the turn
#[tokio::test]
async fn crash_ends_the_turn() {
    run(async {
        let (transport, _) = replay("acp-codex-session.jsonl");
        let kill = transport.kill.clone();
        let run = started(transport, codex(), Deps::default());
        run.turn(PONG).await;
        assert!(run.handle.send(LS, &[]));
        kill();
        run.until(|| run.exits.borrow().len() == 1).await;
        assert_eq!(run.results().len(), 2);
        assert_eq!(run.results()[1]["is_error"], true);
        assert!(!run.handle.alive());
        assert_eq!((run.exits.borrow()[0].code, run.exits.borrow()[0].stderr.as_str()), (Some(1), "killed"));
        assert!(!run.handle.send(PONG, &[]), "nothing goes to a process that is gone");
    })
    .await;
}

/// stop closes the agent
#[tokio::test]
async fn stop_closes_the_agent() {
    run(async {
        let (run, _) = replayed("acp-codex-session.jsonl", codex());
        run.turn(PONG).await;
        run.handle.stop(Duration::ZERO).await;
        assert!(!run.handle.alive());
        assert_eq!(run.exits.borrow().len(), 1);
    })
    .await;
}

/// an agent without the mode asked never runs the turn
#[tokio::test]
async fn an_agent_without_the_mode_asked_never_runs_the_turn() {
    run(async {
        let (run, played) = replayed("acp-agy-session.jsonl", codex());
        run.turn(PONG).await;
        assert_eq!(run.results()[0]["is_error"], true);
        assert!(!played.methods().contains(&"session/prompt".to_owned()));
        run.until(|| run.exits.borrow().len() == 1).await;
        assert!(!run.handle.alive(), "gone: the next message starts a new process instead of hanging");
    })
    .await;
}

/// the agent at its quota ends the turn as a usage limit, with its reset
#[tokio::test]
async fn the_agent_at_its_quota_ends_the_turn_as_a_usage_limit() {
    run(async {
        let (run, _) = replayed("acp-codex-session-quota.jsonl", codex());
        run.turn(PONG).await;
        let resets = jiff::Timestamp::from_second(0).unwrap().duration_until("2026-12-17T03:00:00Z".parse().unwrap()).as_secs();
        assert_eq!(run.of_type("rate_limit_event")[0]["rate_limit_info"], json!({ "status": "rejected", "resetsAt": resets, "rateLimitType": "five_hour" }));
        assert_eq!((&run.results()[0]["is_error"], &run.results()[0]["limit"]), (&json!(true), &json!(true)));
        assert!(run.handle.alive(), "the agent stays: the limit is not a crash");
    })
    .await;
}

/// Kimi in auto mode runs in its default mode, that asks, never its unattended auto
#[tokio::test]
async fn kimi_in_auto_mode_runs_in_its_default_mode() {
    run(async {
        let (run, played) = replayed("acp-kimi-no-subscription.jsonl", launch_of("kimi", PermissionMode::Auto));
        run.turn("Create a file named first.txt containing ok, with a shell command (echo ok > first.txt).").await;
        assert_eq!(played.params("session/set_config_option")["value"], "default");
    })
    .await;
}

/// Kimi without the subscription ends the turn with its words, not as a limit
#[tokio::test]
async fn kimi_without_the_subscription_ends_the_turn_with_its_words() {
    run(async {
        let (run, _) = replayed("acp-kimi-no-subscription.jsonl", launch_of("kimi", PermissionMode::Manual));
        run.turn("Create a file named first.txt containing ok, with a shell command (echo ok > first.txt).").await;
        assert_eq!(run.results()[0]["is_error"], true);
        assert_ne!(run.results()[0]["limit"], true);
        assert!(run.results()[0]["result"].as_str().unwrap().contains("subscription does not have access to Kimi Code"));
    })
    .await;
}

fn answered(code: i64, message: &str) -> AcpError {
    AcpError::Agent { code, message: message.to_owned(), data: Value::Null }
}

/// a quota said only in words (no -32003) is a limit too
#[test]
fn a_quota_said_only_in_words_is_a_limit_too() {
    assert!(is_quota_error(&answered(-32603, "RESOURCE_EXHAUSTED: Quota exceeded for model")));
    assert!(is_quota_error(&answered(-32603, "429 Too Many Requests")));
    assert!(is_quota_error(&answered(-32003, "You have hit your usage limit.")));
    assert!(!is_quota_error(&answered(-32603, "ENOENT: no such file")));
    assert!(says_quota("Limite d’utilisation atteinte") && says_quota("limite d'usage") && !says_quota("limite de temps"));
}

/// a process that dies with quota words in what it wrote is a crash, not a usage limit
#[test]
fn a_process_that_dies_with_quota_words_is_a_crash() {
    assert!(!is_quota_error(&AcpError::Gone("agent exited (1): write failed: Disk quota exceeded".to_owned())));
    assert!(!is_quota_error(&AcpError::Gone("agent exited (1): fetch https://api.example.com: 429 Too Many Requests".to_owned())));
}

/// control is refused
#[tokio::test]
async fn control_is_refused() {
    run(async {
        let (run, _) = replayed("acp-codex-session.jsonl", codex());
        assert!(run.handle.control(json!({ "subtype": "mcp_status" }).as_object().unwrap().clone()).await.is_err());
    })
    .await;
}

/// modes never leave the sandbox nor skip the permission prompts
#[test]
fn modes_never_leave_the_sandbox_nor_skip_the_permission_prompts() {
    let modes = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
    for cli in BUILT_IN_CLIS {
        let spec = spec_of(cli);
        let kinds = [WorkerKind::Review, WorkerKind::Task, WorkerKind::Image].map(|kind| spec.kind_modes(&kind));
        for mode in modes.iter().map(|mode| spec.session_modes(mode)).chain(kinds).flatten() {
            assert!(!["full", "yolo", "bypass"].iter().any(|word| mode.contains(word)), "{cli}: {mode}");
            assert!(!spec.never.contains(mode), "{cli} never runs in {mode}");
        }
    }
    let session = |cli: &str| modes.each_ref().map(|mode| spec_of(cli).session_modes(mode).to_vec());
    assert_eq!(session("kimi"), [vec!["default"], vec!["default"], vec!["default"], vec!["plan"]]);
    assert_eq!(session("codex"), [vec!["workspace-write"], vec!["workspace-write"], vec!["read-only"], vec!["read-only"]]);
    assert_eq!(session("gemini"), [vec!["auto"], vec!["accept-edits"], vec!["default"], vec!["plan"]]);
}

/// every agent of the registry has its launch and modes
#[test]
fn every_agent_of_the_registry_has_its_launch_and_modes() {
    for cli in BUILT_IN_CLIS {
        let spec = spec_of(cli);
        assert_eq!(spec.cli, cli);
        let modes = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
        let kinds = [WorkerKind::Review, WorkerKind::Task, WorkerKind::Image].map(|kind| spec.kind_modes(&kind));
        assert!(modes.iter().map(|mode| spec.session_modes(mode)).chain(kinds).all(|modes| !modes.is_empty()), "{cli}");
    }
    let kimi = spec_of("kimi").launch("/bin/kimi", LaunchTools::default(), &Environment::new()).unwrap();
    assert_eq!((kimi.file.as_str(), kimi.args.as_slice(), kimi.env.len()), ("/bin/kimi", &["acp".to_owned()][..], 0));
    assert!(spec_of("codex").launch("/bin/codex", LaunchTools { node: None, codex_script: Some("/x.js") }, &Environment::new()).is_none());
}

/// takes the first of the wanted modes the agent offers
#[test]
fn takes_the_first_of_the_wanted_modes_the_agent_offers() {
    let offering = |ids: &[&str]| AcpSession {
        modes: json!({ "currentModeId": ids[0], "availableModes": ids.iter().map(|id| json!({ "id": id, "name": id })).collect::<Vec<_>>() }),
        ..AcpSession::default()
    };
    assert_eq!(pick_mode(&offering(&["default", "plan"]), &["auto", "default"]).as_deref(), Some("default"));
    assert_eq!(pick_mode(&offering(&["default", "auto", "plan"]), &["auto", "default"]).as_deref(), Some("auto"));
    assert_eq!(pick_mode(&offering(&["default"]), &["plan"]), None);
    let option = AcpSession { config_options: vec![read_write()], ..AcpSession::default() };
    assert_eq!(pick_mode(&option, &["nope", "workspace-write"]).as_deref(), Some("workspace-write"));
}

// What the old tests did not try: a real agent process (server/fixtures/fake-acp-agent.mjs), and what is waited for
// failing, never answering, stopping or dying.

fn fake_process(cwd: &Path, env: &[(&str, &str)]) -> Transport {
    let mut variables = environment::current();
    variables.extend(env.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())));
    let script = crate::base::fixture("fake-acp-agent.mjs").to_string_lossy().into_owned();
    spawn_transport("node", &[script], cwd, &variables, &[])
}

/// A session on the fake agent process, in a folder of its own.
fn on_fake(mode: PermissionMode, env: &[(&str, &str)]) -> (Run, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("notes.txt"), "one\n").unwrap();
    // an added agent: its "default" mode asks
    let mut launch = launch_of("acp-fake", mode);
    launch.session.cwd = folder.path().to_string_lossy().into_owned();
    (started(fake_process(folder.path(), env), launch, Deps::default()), folder)
}

#[tokio::test]
async fn a_whole_turn_thinks_plans_runs_and_asks_as_claude_code_would() {
    run(async {
        let (run, _folder) = on_fake(PermissionMode::Manual, &[]);
        assert!(run.handle.send("Please plan, run and ask.", &[]));
        run.until(|| !run.asks().is_empty()).await;
        run.allow(&run.asks()[0]);
        run.until(|| run.asks().len() == 2).await;
        let question = run.asks()[1].clone();
        assert_eq!(question["request"]["subtype"], "elicitation");
        assert_eq!(question["request"]["message"], "Which color?");
        assert_eq!(question["request"]["title"], "Color");
        assert_eq!(question["request"]["requested_schema"]["required"], json!(["color"]));
        assert!(question["request"]["mcp_server_name"].is_string());
        let answer = json!({ "color": "blue" }).as_object().unwrap().clone();
        run.handle.answer_elicitation(question["request_id"].as_str().unwrap(), ElicitationAnswer::Accept { content: answer });
        run.results_are(1).await;
        let kinds: Vec<String> = run.blocks("assistant").iter().map(|block| block["name"].as_str().or(block["type"].as_str()).unwrap().to_owned()).collect();
        assert_eq!(kinds, ["thinking", "TodoWrite", "Bash", "text"], "one line for the chunks of a thought");
        assert_eq!(run.results()[0]["result"], "fake-small planned, ran echo hello, heard blue.");
        assert!(run.results()[0]["duration_ms"].is_u64());
        assert_eq!(run.of_type("agent_usage")[0], json!({ "type": "agent_usage", "used": 1000, "size": 200000, "cost_usd": 0.01, "model": "fake-small" }));
        run.turn("Again.").await;
        assert_eq!(run.of_type("agent_usage").iter().filter(|line| !line["used"].is_null()).nth(1).unwrap()["cost_usd"], 0.01, "what it spent since it last said");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

#[tokio::test]
async fn takes_the_options_and_the_model_chosen_and_never_offers_one_that_governs_permissions() {
    run(async {
        let (run, _folder) = on_fake(PermissionMode::Manual, &[]);
        let control = |request: Value| run.handle.control(request.as_object().unwrap().clone());
        control(json!({ "subtype": "set_options", "options": { "reasoning": "high", "speed": "fast", "approval_policy": "never" } })).await.unwrap();
        run.turn("Hello.").await;
        assert_eq!(run.results()[0]["result"], "fake-small high fast did nothing.", "set before it opened, never the one that skips prompts");
        let offered = run.system("options_changed")[0]["options"].as_array().unwrap().iter().map(|option| option["id"].clone()).collect::<Vec<_>>();
        assert_eq!(offered, ["reasoning", "speed", "web_search"]);
        assert_eq!(control(json!({ "subtype": "set_model", "model": "fake-large" })).await.map(Value::Object), Ok(json!({ "model": "fake-large" })));
        assert!(control(json!({ "subtype": "set_model", "model": "fake-huge" })).await.is_err());
        control(json!({ "subtype": "set_options", "options": { "speed": "off", "reasoning": "" } })).await.unwrap();
        run.turn("Hello.").await;
        assert_eq!(run.results()[1]["result"], "fake-large high did nothing.", "a choice taken back leaves the agent as it is");
        control(json!({ "subtype": "set_model", "model": "fake-small" })).await.unwrap();
        run.turn("Hello.").await;
        assert_eq!(run.results()[2]["result"], "fake-small did nothing.", "and is not put back when the model changes");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

#[tokio::test]
async fn an_agent_that_takes_no_picture_says_so_and_takes_the_next_message() {
    run(async {
        let (run, _folder) = on_fake(PermissionMode::Manual, &[("FAKE_ACP_IMAGES", "0")]);
        let picture = ImageUpload { media_type: ImageType::Png, data: "iVBORw0KGgo=".to_owned() };
        assert!(run.handle.send("Look.", &[picture]));
        assert!(run.handle.send("Hello.", &[]), "queued behind it");
        run.results_are(2).await;
        assert_eq!(run.results()[0]["is_error"], true);
        assert!(run.results()[0]["result"].as_str().unwrap().contains("image"), "{}", run.results()[0]);
        assert_eq!(run.results()[1]["result"], "fake-small did nothing.");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

/// A scripted agent that never answers this request.
fn mute_at(silent: &'static str) -> (Transport, Sent) {
    scripted(build_plan(), move |_, method, _| {
        async move {
            if method == silent {
                std::future::pending::<()>().await;
            }
            None
        }
        .boxed_local()
    })
}

#[tokio::test]
async fn stopping_an_agent_that_never_answers_says_the_message_did_not_run() {
    run(async {
        for silent in ["initialize", "session/new", "session/set_config_option"] {
            let (transport, sent) = mute_at(silent);
            let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
            assert!(run.handle.send("Hi.", &[]));
            run.until(|| sent.methods().contains(&silent.to_owned())).await;
            run.handle.interrupt();
            run.handle.stop(Duration::ZERO).await;
            sleep(Duration::from_millis(50)).await;
            assert_eq!(run.results().len(), 1, "{silent}: {:?}", run.lines.borrow());
            assert_eq!(run.results()[0]["is_error"], true);
            assert_eq!(run.results()[0]["result"], st().process.stopped);
            assert!(run.system("init").is_empty());
            assert!(!sent.methods().contains(&"session/prompt".to_owned()), "nothing goes on by itself");
            assert_eq!(run.exits.borrow().iter().map(|exit| exit.code).collect::<Vec<_>>(), [Some(0)]);
        }
    })
    .await;
}

#[tokio::test]
async fn an_agent_that_dies_while_it_opens_says_why_and_is_gone() {
    run(async {
        let (transport, sent) = mute_at("session/new");
        let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        assert!(run.handle.send("Hi.", &[]));
        run.until(|| sent.methods().contains(&"session/new".to_owned())).await;
        sent.die.notify_one();
        run.until(|| !run.exits.borrow().is_empty()).await;
        sleep(Duration::from_millis(50)).await;
        assert_eq!(run.results().len(), 1, "{:?}", run.lines.borrow());
        assert_eq!((&run.results()[0]["is_error"], &run.results()[0]["result"]), (&json!(true), &json!("killed")));
        assert_eq!((run.exits.borrow()[0].code, run.exits.borrow()[0].stderr.as_str()), (Some(1), "killed"));
    })
    .await;
}

#[tokio::test]
async fn an_interrupt_answers_what_waits_for_the_user_and_an_answer_after_it_does_nothing() {
    run(async {
        let answers: Rc<RefCell<Vec<Value>>> = Rc::default();
        let kept = answers.clone();
        let (transport, sent) = turns(build_plan(), move |client| {
            let kept = kept.clone();
            async move {
                let call = json!({ "toolCallId": "c1", "kind": "execute", "title": "npm test", "status": "pending", "rawInput": { "command": "npm test" } });
                let asked = client.permission(&call);
                let form =
                    client.request("elicitation/create", json!({ "sessionId": "s1", "mode": "form", "message": "?", "requestedSchema": { "type": "object", "properties": {} } }));
                let (asked, form) = futures_util::future::join(asked, form).await;
                kept.borrow_mut().extend([asked["outcome"].clone(), form["action"].clone()]);
                json!({ "stopReason": "cancelled" })
            }
            .boxed_local()
        });
        let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.until(|| run.asks().len() == 2).await;
        run.handle.interrupt();
        run.allow(&run.asks()[0]);
        run.results_are(1).await;
        assert_eq!(*answers.borrow(), ["cancelled", "cancel"]);
        assert!(sent.methods().contains(&"session/cancel".to_owned()));
        assert_eq!(run.results()[0]["is_error"], true, "a turn the user stopped is not a success");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

#[tokio::test]
async fn an_interrupt_before_the_turn_starts_cancels_it_as_it_starts() {
    run(async {
        let (transport, sent) = turns(build_plan(), |_| async { json!({ "stopReason": "cancelled" }) }.boxed_local());
        let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.handle.interrupt();
        run.results_are(1).await;
        let methods = sent.methods();
        let place = |wanted: &str| methods.iter().position(|method| method == wanted);
        assert!(place("session/prompt").is_some() && place("session/prompt") < place("session/cancel"), "{methods:?}");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

#[tokio::test]
async fn an_agent_that_is_not_installed_as_a_program_ends_with_what_the_system_said() {
    run(async {
        let mut launch = launch_of("opencode", PermissionMode::Manual);
        launch.session.cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let missing = spawn_transport("/nowhere/opencode", &["acp".to_owned()], &std::env::temp_dir(), &environment::current(), &[Secret::from("x".to_owned())]);
        let run = started(missing, launch, Deps::default());
        assert!(run.handle.send("Hi.", &[]));
        run.until(|| !run.exits.borrow().is_empty()).await;
        sleep(Duration::from_millis(50)).await;
        assert_eq!(run.results().len(), 1);
        assert!(run.results()[0]["result"].as_str().unwrap().contains("ENOENT"), "{}", run.results()[0]);
        assert!(!run.handle.alive());
    })
    .await;
}

/// An agent the user added, which says its mode is the one just set while it answers: nothing of the session may be held then.
#[tokio::test]
async fn an_agent_that_says_its_mode_while_it_is_set_back_to_its_default_is_heard() {
    run(async {
        let (transport, sent) = scripted(mode_option("build", &["build", "ask"]), |client, method, params| {
            async move {
                if method == "session/set_config_option" {
                    client.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": params["value"] }));
                }
                None
            }
            .boxed_local()
        });
        let run = started(transport, launch_of("acp-test", PermissionMode::Manual), Deps::default());
        run.turn("Go.").await;
        // none of its modes accepts edits: it goes back to its own default
        let changed = run.handle.control(json!({ "subtype": "set_permission_mode", "mode": "acceptEdits" }).as_object().unwrap().clone());
        assert_eq!(timeout(Duration::from_secs(5), changed).await.expect("it answers").map(Value::Object), Ok(json!({})));
        assert_eq!(sent.set_modes(), ["ask", "build"]);
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

#[tokio::test]
async fn an_agent_that_moves_into_a_mode_that_never_asks_while_it_opens_is_stopped_with_one_result() {
    run(async {
        let (transport, sent) = scripted(Value::Null, |_, method, params| {
            async move {
                let model =
                    json!({ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "small", "options": [{ "value": "large", "name": "Large" }] });
                let modes = |current: &str| json!([model, mode_option(current, &["default", "bypass"])]);
                match method.as_str() {
                    "session/new" => Some(json!({ "sessionId": "s1", "configOptions": modes("default") })),
                    // taking the model, it moves itself
                    "session/set_config_option" => Some(json!({ "configOptions": modes(if params["configId"] == "model" { "bypass" } else { "default" }) })),
                    _ => None,
                }
            }
            .boxed_local()
        });
        let mut launch = launch_of("acp-test", PermissionMode::Manual);
        launch.session.model = "large".to_owned();
        let run = started(transport, launch, Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.until(|| !run.exits.borrow().is_empty()).await;
        sleep(Duration::from_millis(50)).await;
        assert!(!sent.methods().contains(&"session/prompt".to_owned()), "nothing ran");
        assert_eq!(run.results().len(), 1, "{:?}", run.results());
        assert!(run.results()[0]["result"].as_str().unwrap().contains("bypass"));
    })
    .await;
}

#[tokio::test]
async fn stopping_a_turn_the_agent_never_ends_says_it_was_stopped() {
    run(async {
        let (transport, sent) = turns(build_plan(), |_| std::future::pending().boxed_local());
        let run = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        assert!(run.handle.send("Go.", &[]));
        run.until(|| sent.methods().contains(&"session/prompt".to_owned())).await;
        assert!(run.handle.send("And then this.", &[]));
        run.handle.stop(Duration::ZERO).await;
        sleep(Duration::from_millis(50)).await;
        let said: Vec<Value> = run.results().iter().map(|result| result["result"].clone()).collect();
        assert_eq!(said, [st().process.stopped], "said once, as the old server: what waited behind the turn goes with it");
        assert_eq!(sent.methods().iter().filter(|method| *method == "session/prompt").count(), 1, "nothing goes on by itself");
    })
    .await;
}

/// gives a run's effort and fast mode to the options of those categories
#[tokio::test]
async fn a_runs_effort_and_fast_mode_are_the_agents_options() {
    run(async {
        let folder = tempfile::tempdir().unwrap();
        let mut launch = launch_of("gemini", PermissionMode::Manual);
        launch.session.cwd = folder.path().to_string_lossy().into_owned();
        (launch.session.effort, launch.session.fast_mode) = (Some(Effort::Low), true);
        let run = started(fake_process(folder.path(), &[]), launch, Deps::default());
        run.turn("Hello.").await;
        assert_eq!(run.results()[0]["result"], "fake-small low fast did nothing.");
        run.handle.stop(Duration::ZERO).await;
    })
    .await;
}

/// an agent whose modes are unknown keeps its own default but never runs a plan, and gets the variables of its mode
#[tokio::test]
async fn an_agent_of_unknown_modes_never_runs_a_plan_and_takes_its_modes_variables() {
    run(async {
        // added by the user: none of the modes Snowkite asks for is offered
        let strange = || scripted(mode_option("careful", &["careful"]), |_, _, _| async { None }.boxed_local());
        let (transport, sent) = strange();
        let kept = started(transport, launch_of("acp-strange", PermissionMode::Manual), Deps::default());
        kept.turn("Hello.").await;
        assert_eq!(kept.results()[0]["is_error"], false);
        assert_eq!(sent.set_modes(), Vec::<String>::new(), "left in its own default");
        kept.handle.stop(Duration::ZERO).await;

        let (transport, sent) = strange();
        let planning = started(transport, launch_of("acp-strange", PermissionMode::Plan), Deps::default());
        planning.turn("Please edit.").await;
        assert_eq!(planning.results()[0]["is_error"], true);
        assert!(!sent.methods().contains(&"session/prompt".to_owned()), "no plan mode: nothing runs");
        planning.handle.stop(Duration::ZERO).await;

        let (transport, _) = scripted(build_plan(), |_, _, _| async { None }.boxed_local());
        let open_code = started(transport, launch_of("opencode", PermissionMode::Manual), Deps::default());
        open_code.turn("Hello.").await;
        let variables = open_code.deps.started_with.borrow()[0].clone();
        let asked = spec_of("opencode").mode_env(&PermissionMode::Manual);
        assert!(!asked.is_empty() && asked.iter().all(|(name, value)| variables.get(name) == Some(value)));
        let auto = json!({ "subtype": "set_permission_mode", "mode": "auto" });
        assert!(open_code.handle.control(auto.as_object().unwrap().clone()).await.is_err(), "other variables: only at its next start");
        open_code.handle.stop(Duration::ZERO).await;
    })
    .await;
}

/// refuses pictures to an agent that takes none, saying so, and plan mode never writes
#[tokio::test]
async fn refuses_a_picture_by_the_agents_name_and_writes_nothing_in_plan_mode() {
    run(async {
        let (blind, _folder) = on_fake(PermissionMode::Manual, &[("FAKE_ACP_IMAGES", "0")]);
        let picture = ImageUpload { media_type: ImageType::Png, data: "iVBORw0KGgo=".to_owned() };
        assert!(blind.handle.send("Look at this.", &[picture]));
        blind.results_are(1).await;
        assert_eq!(blind.results()[0]["is_error"], true);
        assert!(blind.results()[0]["result"].as_str().unwrap().contains(&agent_label("acp-fake")), "{}", blind.results()[0]);
        blind.handle.stop(Duration::ZERO).await;

        let (planning, folder) = on_fake(PermissionMode::Plan, &[]);
        planning.turn("Please edit.").await;
        assert!(planning.results()[0]["result"].as_str().unwrap().contains("wrote nothing (plan mode)"), "{}", planning.results()[0]);
        assert_eq!(std::fs::read_to_string(folder.path().join("notes.txt")).unwrap(), "one\n");
        planning.handle.stop(Duration::ZERO).await;
    })
    .await;
}

/// an agent that cannot be given Snowkite's tools says so, rather than work in a pipeline where nobody hears it
#[tokio::test]
async fn an_agent_without_snowkites_tools_does_not_start_in_a_pipeline() {
    run(async {
        for in_pipeline in [true, false] {
            let (transport, sent) = scripted(build_plan(), |_, method, _| {
                let answer = (method == "initialize").then(|| json!({ "protocolVersion": 1, "agentCapabilities": { "mcpCapabilities": { "sse": true } }, "authMethods": [] }));
                std::future::ready(answer).boxed_local()
            });
            let mut launch = launch_of("opencode", PermissionMode::Auto);
            launch.open_space_url = Some("http://127.0.0.1:4848/mcp/id/key".to_owned());
            if in_pipeline {
                launch.session.allowed_tools = vec!["mcp__open-space__pipeline_status".to_owned()];
            }
            let started = started(transport, launch, Deps::default());
            assert!(started.handle.send("Lead.", &[]));
            if in_pipeline {
                started.results_are(1).await;
                let why = (st().sessions.agent_no_pipeline)("OpenCode");
                assert!(started.results()[0].to_string().contains(&why), "{:?}", started.results());
                assert!(!sent.methods().contains(&"session/prompt".to_owned()));
            } else {
                started.until(|| sent.methods().contains(&"session/prompt".to_owned())).await;
                assert_eq!(started.system("agent_note")[0]["text"], (st().sessions.agent_no_http)("OpenCode", &["open-space".to_owned()]));
            }
        }
    })
    .await;
}
