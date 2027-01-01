//! A session's process on an ACP agent: what the agent does comes out as the lines of `claude -p` (init, partial text,
//! thinking, assistant messages with tool_use, tool_result with an edit's diff, TodoWrite for its plan, commands_changed,
//! can_use_tool, elicitation, result), so the session reads it like Claude Code's. Its meter comes as `agent_usage`, the
//! one line Claude Code has no equivalent of (Normalizer).
//!
//! Nothing is borrowed while the handlers, the agent or the deps are called: each may call back.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;
use std::time::Duration;

use agent_client_protocol_schema::v1::{
    ContentBlock, CreateElicitationResponse, ElicitationAction, McpServer, McpServerHttp, PermissionOption, PermissionOptionKind, RequestPermissionOutcome,
    RequestPermissionResponse,
};
use futures_util::future::{FutureExt, LocalBoxFuture, Shared, ready};
use serde_json::{Value, json};
use shared::automation::triggers::MCP_SERVER_NAME;
use shared::types::{ImageUpload, Num, PermissionMode, Record, WorkerCli, WorkerLimit, WorkerModel, WorkerOption};
use tokio::sync::{oneshot, watch};
use tokio::task::spawn_local;
use tokio::time::Instant;

use super::host::Host;
use super::quota::{is_quota_error, quota_reset};
use crate::agents::acp::agent::{AcpAgent, AgentSetup, ClientInfo, OpenOptions};
use crate::agents::acp::lines::{acp_mcp_servers, choose, turn_tokens};
use crate::agents::acp::options::{AcpSession, current_mode, current_model};
use crate::agents::acp::transport::{Transport, spawn_transport};
use crate::agents::specs::agents::{AgentLaunch, spec_of};
use crate::agents::specs::labels::agent_label;
use crate::base::environment::Environment;
use crate::base::json::{Json, as_json, as_string};
use crate::base::secrets::random_id;
use crate::claude::process::{AcpLaunch, ElicitationAnswer, ExitInfo, LaunchOptions, PermissionAnswer, ProcessHandle, ProcessHandlers};
use crate::i18n::st;

/// The variables a session's MCP servers get from its environment: where to find node and npx, and os-secret's address
/// for the Playwright filter.
const SERVER_ENV: [&str; 3] = ["PATH", "HOME", "OPEN_SPACE_SECRETS"];

/// What the sessions on agents need of the server.
pub trait AcpDeps {
    /// How this agent is started on this computer; None when it is not installed.
    fn launch(&self, provider: &str) -> Option<AgentLaunch>;
    /// an agent that is here but cannot run for want of Node
    fn lacks_node(&self, _provider: &str) -> bool {
        false
    }
    fn client(&self) -> ClientInfo;
    /// Snowkite's key files: a session on an agent is kept from these alone, whatever else its launch names.
    fn key_files(&self) -> Option<Vec<String>> {
        None
    }
    fn transport(&self, cwd: &Path, launch: &AgentLaunch, env: &Environment) -> Transport {
        spawn_transport(&launch.file, &launch.args, cwd, env, &launch.masked)
    }
    /// The models an agent offers its sessions (its `model` option), each time a session opens or the list changes.
    fn models(&self, _provider: &str, _models: Vec<WorkerModel>) {}
    /// What an agent's sessions can be set to besides the model, as a session last heard them.
    fn options(&self, _provider: &str, _options: Vec<WorkerOption>) {}
    /// The usage windows an agent says in its ACP traffic, when it does; read again after each turn.
    fn limits(&self, _provider: &str, _limits: Vec<WorkerLimit>) {}
}

/// What a session on an agent is started with: what Claude Code would be, and what only an agent takes.
#[derive(Clone)]
pub struct AgentSessionLaunch {
    pub session: LaunchOptions,
    /// which agent, its own conversation to go on with, and what keeps the next one
    pub acp: AcpLaunch,
    pub system_prompt: String,
    /// Snowkite's MCP server over HTTP
    pub open_space_url: Option<String>,
    /// what was chosen for the agent's own options (effort, speed…), by option id; the launch's effort and fast mode go to
    /// the options of those categories
    pub options: Record<String>,
    /// started by another session: an agent offering none of the known modes runs nothing, instead of keeping its default
    pub strict_modes: bool,
}

/// A permission request waiting for the user, with what the agent offered to answer it.
pub(super) struct Asked {
    pub answer: oneshot::Sender<RequestPermissionResponse>,
    pub options: Vec<PermissionOption>,
}

#[derive(Default)]
pub(super) struct State {
    opening: Option<Shared<LocalBoxFuture<'static, bool>>>,
    /// it opened: its turns can run
    ready: bool,
    /// the agent's session once opened, its options as they last were
    pub session: Option<AcpSession>,
    pub loaded: bool,
    /// the mode it is in now, and the one it was in when opened (an unknown agent keeps it)
    pub mode: Option<String>,
    pub default_mode: Option<String>,
    first_prefix: String,
    /// when the running turn started
    turn: Option<Instant>,
    queue: VecDeque<Vec<ContentBlock>>,
    cancel_next: bool,
    pub stopping: bool,
    pub exited: bool,
    pub asked: HashMap<String, Asked>,
    pub elicited: HashMap<String, oneshot::Sender<CreateElicitationResponse>>,
    /// calls refused or denied in the running turn, by call id: a refused one carries its reason to the thread
    pub refused: HashMap<String, String>,
    pub denied_in_turn: bool,
    pub message_id: String,
    pub last_partial: String,
    /// Claude's tool name of each call shown, by its id
    pub tools: HashMap<String, String>,
    /// a thought is being told: one think line for its chunks
    pub thinking: bool,
    pub plans: u32,
    /// the cumulative cost the agent last said, in dollars; None before it said one
    pub cost_seen: Option<f64>,
    pub metered: bool,
    pub models_told: String,
    pub options_told: String,
    pub touched: HashSet<String>,
    /// a private folder of its own (0700) the pictures it shows are written to before the thread copies them
    pub picture_dir: Option<Rc<tempfile::TempDir>>,
    /// the pictures already shown, by their hash: one named twice (its data, then its file) shows once
    pub shown_pictures: HashSet<String>,
    /// the running turn reached a key file: nothing more of it reaches the thread, and the agent's conversation is dropped
    pub sealed: bool,
    pub key_calls: HashSet<String>,
    /// its mode was set at open: a later change to a mode that never asks stops it
    pub mode_set: bool,
}

type OnExit = Box<dyn FnOnce(ExitInfo)>;

pub(super) struct Bridge {
    pub deps: Rc<dyn AcpDeps>,
    pub provider: WorkerCli,
    /// as launched, then with the model, the options and the mode the session changed since (control)
    pub launch: RefCell<AgentSessionLaunch>,
    pub state: RefCell<State>,
    agent: OnceCell<AcpAgent>,
    on_message: RefCell<Box<dyn FnMut(Json)>>,
    on_exit: RefCell<Option<OnExit>>,
    gone: watch::Sender<bool>,
    server_env: Environment,
    /// the variables the agent was started with for its mode (AgentSpec::mode_env)
    pub mode_env: Environment,
    /// where a picture its agent names may be read from; none for an agent that draws nothing
    pub picture_folders: Vec<PathBuf>,
    pid: Option<u32>,
}

/// Starts a session's process on an agent. Must run inside a `LocalSet`; the handlers are never called before it returns.
pub fn start(deps: Rc<dyn AcpDeps>, mut launch: AgentSessionLaunch, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
    if let Some(keys) = deps.key_files() {
        launch.session.hidden = keys;
    }
    let provider = launch.acp.provider.clone();
    if launch.session.untrusted {
        return Err((st().sessions.agent_untrusted)(&agent_label(&provider)));
    }
    let Some(agent_launch) = deps.launch(&provider) else {
        let words = if deps.lacks_node(&provider) { st().sessions.provider_needs_node } else { st().sessions.provider_missing };
        return Err(words(&agent_label(&provider)));
    };
    let spec = spec_of(&provider);
    let mode_env = spec.mode_env(&launch.session.permission_mode);
    let mut env = agent_launch.env.clone();
    env.extend(mode_env.clone());
    env.extend(launch.session.env.clone());
    // what an agent's MCP servers need of its environment: it may start them with only what it is given
    let server_env = SERVER_ENV.iter().filter_map(|&name| env.get(name).filter(|value| !value.is_empty()).map(|value| (name.to_owned(), value.clone()))).collect();
    let cwd = PathBuf::from(&launch.session.cwd);
    let transport = deps.transport(&cwd, &agent_launch, &env);
    let (exited, pid) = (transport.exited.clone(), transport.pid);
    let client = deps.client();
    let bridge = Rc::new(Bridge {
        deps,
        provider,
        launch: RefCell::new(launch),
        state: RefCell::default(),
        agent: OnceCell::new(),
        on_message: RefCell::new(handlers.on_message),
        on_exit: RefCell::new(Some(handlers.on_exit)),
        gone: watch::Sender::new(false),
        server_env,
        mode_env,
        picture_folders: spec.images.map(|images| images.folders(&env)).unwrap_or_default(),
        pid,
    });
    let host = Rc::new(Host(Rc::downgrade(&bridge)));
    let _ = bridge.agent.set(AcpAgent::new(transport, AgentSetup { cwd, client, images: spec.images, usage: spec.usage, host }));
    let watching = bridge.clone();
    spawn_local(async move {
        let why = exited.await;
        watching.gone(why);
    });
    Ok(Rc::new(Handle(bridge)))
}

impl Bridge {
    pub fn agent(&self) -> &AcpAgent {
        self.agent.get().expect("connected as soon as made")
    }

    /// A line to the thread. None once the process is gone: its exit was the last word.
    pub fn emit(&self, line: Value) {
        if self.state.borrow().exited {
            return;
        }
        if let Value::Object(line) = line {
            (self.on_message.borrow_mut())(line);
        }
    }

    /// The model the session is on: its `model` option's value, else the one asked, else the agent's name.
    pub fn model(&self) -> String {
        let current = self.state.borrow().session.as_ref().map(|session| current_model(&session.config_options)).unwrap_or_default();
        if !current.is_empty() {
            return current;
        }
        let asked = self.launch.borrow().session.model.clone();
        if asked.is_empty() { self.provider.clone() } else { asked }
    }

    /// The session once opened, None when it is not (never asked yet, or it failed).
    pub async fn opened(&self) -> Option<AcpSession> {
        let opening = self.state.borrow().opening.clone()?;
        if !opening.await {
            return None;
        }
        self.state.borrow().session.clone()
    }

    fn open_task(self: Rc<Self>) -> Shared<LocalBoxFuture<'static, bool>> {
        let task = spawn_local(async move { self.open().await });
        task.map(|opened| opened.unwrap_or(false)).boxed_local().shared()
    }

    async fn open(self: Rc<Self>) -> bool {
        let opened = self.open_session().await;
        let stopping = self.state.borrow().stopping;
        match opened {
            Ok(()) if !stopping => {
                let bridge = self.clone();
                spawn_local(async move { bridge.agent().read_quota().await });
                self.state.borrow_mut().ready = true;
                let session_id = self.launch.borrow().session.session_id.clone();
                self.emit(json!({ "type": "system", "subtype": "init", "session_id": session_id, "model": self.model(), "slash_commands": [] }));
                true
            }
            // stopped while it opened, by the user or by itself (watch_mode): why was already said
            Ok(()) => false,
            Err(error) => {
                let why = if stopping { st().process.stopped.to_owned() } else { error };
                self.fail(why);
                self.drop_waiting();
                // gone by itself: its exit says so, not one we asked for
                if let Some(why) = self.agent().exited().now_or_never() {
                    self.gone(why);
                }
                self.state.borrow_mut().stopping = true;
                self.agent().close();
                false
            }
        }
    }

    async fn open_session(&self) -> Result<(), String> {
        let (mcp_servers, system_prompt, load, fork) = {
            let launch = self.launch.borrow();
            let url = launch.open_space_url.as_deref().filter(|url| !url.is_empty());
            let mut servers: Vec<McpServer> = url.map(|url| McpServer::Http(McpServerHttp::new(MCP_SERVER_NAME, url))).into_iter().collect();
            servers.extend(acp_mcp_servers(launch.session.mcp_config.as_deref(), &self.server_env));
            servers.extend(acp_mcp_servers(launch.session.tools_mcp.as_deref(), &Environment::new()));
            (servers, launch.system_prompt.clone(), launch.acp.conversation.clone().filter(|conversation| !conversation.is_empty()), launch.acp.fork)
        };
        let lost = load.is_some();
        let options = OpenOptions { mcp_servers, system_prompt: Some(system_prompt), load, fork, check_auth: false };
        let session = self.agent().open(options).await.map_err(|error| error.to_string())?;
        let withheld = self.agent().withheld();
        let in_pipeline = self.launch.borrow().session.allowed_tools.iter().any(|tool| tool == &format!("mcp__{MCP_SERVER_NAME}__pipeline_status"));
        if in_pipeline && withheld.iter().any(|name| name == MCP_SERVER_NAME) {
            return Err((st().sessions.agent_no_pipeline)(&agent_label(&self.provider)));
        }
        if !withheld.is_empty() {
            self.emit(json!({ "type": "system", "subtype": "agent_note", "text": (st().sessions.agent_no_http)(&agent_label(&self.provider), &withheld) }));
        }
        let lost = lost && !session.loaded;
        let (prompt, history, keep) = {
            let launch = self.launch.borrow();
            let prompt = (!session.system_prompt_taken && !session.loaded).then(|| launch.system_prompt.clone());
            (prompt, launch.acp.history.clone().filter(|_| lost), launch.acp.on_conversation.clone())
        };
        let history = history.map(|history| history());
        {
            let mut state = self.state.borrow_mut();
            state.first_prefix = [prompt, history].into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
            state.loaded = session.loaded;
            let mode = current_mode(&session);
            state.default_mode.clone_from(&mode);
            state.mode = mode;
            state.session = Some(session.clone());
        }
        keep(session.session_id.clone());
        let mode = self.launch.borrow().session.permission_mode.clone();
        self.apply_mode(mode, !session.loaded).await?;
        self.state.borrow_mut().mode_set = true;
        let model = self.launch.borrow().session.model.clone();
        if !model.is_empty()
            && let Ok(Some(options)) = self.agent().set_model(&session, &model).await
        {
            self.configure(options);
        }
        self.apply_choices().await;
        self.tell_models();
        self.tell_options();
        Ok(())
    }

    /// Runs the messages waiting, one turn at a time.
    async fn next(self: Rc<Self>) {
        loop {
            let opening = {
                let mut state = self.state.borrow_mut();
                if state.turn.is_some() || state.exited || state.stopping {
                    return;
                }
                state.opening.get_or_insert_with(|| self.clone().open_task()).clone()
            };
            if !opening.await {
                return;
            }
            let content = {
                let mut state = self.state.borrow_mut();
                if state.turn.is_some() || state.exited || state.stopping {
                    return;
                }
                let Some(content) = state.queue.pop_front() else { return };
                state.turn = Some(Instant::now());
                state.denied_in_turn = false;
                state.refused.clear();
                state.message_id = random_id();
                content
            };
            if !self.agent().takes_images() && content.iter().any(|block| matches!(block, ContentBlock::Image(_))) {
                self.end_turn(Some((st().sessions.agent_no_images)(&agent_label(&self.provider))), false);
                continue;
            }
            self.turn(content).await;
            if self.state.borrow().sealed {
                drop(self.stop_now());
                return;
            }
        }
    }

    /// The messages that wait will not run: what was just said answers them.
    pub fn drop_waiting(&self) {
        self.state.borrow_mut().queue.clear();
    }

    pub fn running(&self) -> bool {
        self.state.borrow().turn.is_some()
    }

    async fn turn(self: &Rc<Self>, content: Vec<ContentBlock>) {
        let prefix = std::mem::take(&mut self.state.borrow_mut().first_prefix);
        let prompt = if prefix.is_empty() { content } else { std::iter::once(ContentBlock::from(prefix)).chain(content).collect() };
        let mut turn = pin!(self.agent().prompt(prompt, true));
        // polled once so that the prompt is sent before its cancel
        let first = futures_util::poll!(turn.as_mut());
        if std::mem::take(&mut self.state.borrow_mut().cancel_next) {
            self.agent().cancel();
        }
        let outcome = match first {
            Poll::Ready(outcome) => outcome,
            Poll::Pending => turn.await,
        };
        match outcome {
            Ok(reason) => {
                self.meter_from_answer();
                // not awaited: an agent slow to say its windows holds no message back
                let bridge = self.clone();
                spawn_local(async move { bridge.agent().read_quota().await });
                // codex-acp ends a turn whose permission was denied with `cancelled`: the user's no, not a failure
                let done = matches!(reason.as_str(), "end_turn" | "max_tokens") || (reason == "cancelled" && self.state.borrow().denied_in_turn);
                self.end_turn((!done).then_some(reason), false);
            }
            Err(error) => {
                if let Some(why) = self.agent().exited().now_or_never() {
                    self.gone(why);
                    return;
                }
                self.agent().fail_open_calls();
                let limited = is_quota_error(&error);
                if limited {
                    let mut info = json!({ "status": "rejected", "rateLimitType": "five_hour" });
                    if let Some(resets_at) = quota_reset(&error) {
                        info["resetsAt"] = json!(Num(resets_at));
                    }
                    self.emit(json!({ "type": "rate_limit_event", "rate_limit_info": info }));
                }
                let stopping = self.state.borrow().stopping;
                self.end_turn(Some(if stopping { st().process.stopped.to_owned() } else { error.to_string() }), limited);
            }
        }
    }

    /// An agent that sends no meter: the tokens its answer says the turn used (codex-acp's `usage`).
    fn meter_from_answer(&self) {
        let usage = self.agent().turn_usage().unwrap_or_default();
        let number = |name: &str| usage.get(name).filter(|value| value.as_f64().is_some_and(|number| number != 0.0)).cloned();
        let (metered, costed) = {
            let state = self.state.borrow();
            (state.metered, state.cost_seen.is_some())
        };
        if let Some(used) = number("totalTokens").filter(|_| !metered) {
            self.emit(json!({ "type": "agent_usage", "used": used }));
        }
        let (input, output) = (number("inputTokens"), number("outputTokens"));
        if input.is_some() || output.is_some() {
            self.emit(json!({ "type": "agent_usage", "turn_input": input.unwrap_or(json!(0)), "turn_output": output.unwrap_or(json!(0)) }));
        }
        let tokens = turn_tokens(&usage);
        if !costed && shared::accounts::usage::total_tokens(&tokens) != 0.0 {
            self.emit(json!({ "type": "agent_usage", "tokens": tokens, "model": self.model() }));
        }
    }

    fn end_turn(&self, reason: Option<String>, limited: bool) {
        let (started, sealed) = {
            let mut state = self.state.borrow_mut();
            let Some(started) = state.turn.take() else { return };
            state.thinking = false;
            (started, state.sealed)
        };
        let problem = if sealed { Some(st().sessions.agent_key_file.to_owned()) } else { reason.filter(|reason| !reason.is_empty()) };
        let failed = problem.is_some();
        let session_id = self.launch.borrow().session.session_id.clone();
        let mut line = json!({
            "type": "result",
            "subtype": if failed { "error_during_execution" } else { "success" },
            "is_error": failed,
            "result": problem.unwrap_or_else(|| self.agent().report()),
            "duration_ms": u64::try_from(started.elapsed().as_millis()).unwrap_or_default(),
            "session_id": session_id,
        });
        if limited && !sealed {
            line["limit"] = json!(true);
        }
        self.emit(line);
    }

    /// Ends what runs, or what waits to run, with why.
    pub fn fail(&self, why: String) {
        self.state.borrow_mut().turn.get_or_insert_with(Instant::now);
        self.end_turn(Some(if why.is_empty() { st().process.stopped.to_owned() } else { why }), false);
    }

    /// What waits for the user is answered for them: the permission requests cancelled, the questions too.
    fn cancel_asked(&self) {
        let (asked, elicited) = {
            let mut state = self.state.borrow_mut();
            (std::mem::take(&mut state.asked), std::mem::take(&mut state.elicited))
        };
        for each in asked.into_values() {
            let _ = each.answer.send(RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled));
        }
        for answer in elicited.into_values() {
            let _ = answer.send(CreateElicitationResponse::new(ElicitationAction::Cancel));
        }
    }

    pub fn interrupt_now(&self) {
        self.cancel_asked();
        let running = {
            let mut state = self.state.borrow_mut();
            let running = state.turn.is_some();
            state.cancel_next |= !running && !state.queue.is_empty();
            running
        };
        if running {
            self.agent().cancel();
        }
    }

    /// Stops the agent now, whether the end is awaited or not.
    pub fn stop_now(self: &Rc<Self>) -> LocalBoxFuture<'static, ()> {
        if self.state.borrow().exited {
            return ready(()).boxed_local();
        }
        self.state.borrow_mut().stopping = true;
        self.interrupt_now();
        let bridge = self.clone();
        spawn_local(async move { bridge.agent().shut().await });
        let mut gone = self.gone.subscribe();
        async move {
            let _ = gone.wait_for(|gone| *gone).await;
        }
        .boxed_local()
    }

    /// The agent's process ended.
    fn gone(&self, why: String) {
        let (stopping, running, waiting) = {
            let state = self.state.borrow();
            if state.exited {
                return;
            }
            (state.stopping, state.turn.is_some(), !state.ready && !state.queue.is_empty())
        };
        self.cancel_asked();
        let reason = if stopping || why.is_empty() { st().process.stopped.to_owned() } else { why.clone() };
        if running {
            self.agent().fail_open_calls();
            self.end_turn(Some(reason), false);
        } else if waiting {
            // gone before it opened: the message that asked for it is said not to have run
            self.fail(reason);
        }
        {
            let mut state = self.state.borrow_mut();
            state.exited = true;
            state.queue.clear();
        }
        if let Some(on_exit) = self.on_exit.borrow_mut().take() {
            on_exit(ExitInfo { code: Some(i32::from(!stopping)), signal: None, stderr: if stopping { String::new() } else { why } });
        }
        self.gone.send_replace(true);
        self.drop_picture_dir();
    }
}

struct Handle(Rc<Bridge>);

impl ProcessHandle for Handle {
    fn alive(&self) -> bool {
        !self.0.state.borrow().exited
    }

    fn pid(&self) -> Option<u32> {
        self.0.pid.filter(|_| self.alive())
    }

    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        let pictures = images.iter().filter_map(|image| serde_json::from_value(json!({ "type": "image", "mimeType": image.media_type, "data": image.data })).ok());
        let text = (!text.is_empty()).then(|| ContentBlock::from(text));
        let content: Vec<ContentBlock> = text.into_iter().chain(pictures).collect();
        {
            let mut state = self.0.state.borrow_mut();
            if state.exited || state.stopping {
                return false;
            }
            state.queue.push_back(content);
        }
        spawn_local(self.0.clone().next());
        true
    }

    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        let allow = matches!(answer, PermissionAnswer::Allow { .. });
        let Some(asked) = ({
            let mut state = self.0.state.borrow_mut();
            let asked = state.asked.remove(request_id);
            state.denied_in_turn |= asked.is_some() && !allow;
            asked
        }) else {
            return;
        };
        let kinds =
            if allow { [PermissionOptionKind::AllowOnce, PermissionOptionKind::AllowAlways] } else { [PermissionOptionKind::RejectOnce, PermissionOptionKind::RejectAlways] };
        let _ = asked.answer.send(choose(&asked.options, &kinds));
    }

    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer) {
        let Some(waiting) = self.0.state.borrow_mut().elicited.remove(request_id) else { return };
        let answer = match answer {
            ElicitationAnswer::Accept { content } => json!({ "action": "accept", "content": content }),
            ElicitationAnswer::Decline => json!({ "action": "decline" }),
        };
        // content the protocol cannot carry is no answer
        let _ = waiting.send(serde_json::from_value(answer).unwrap_or_else(|_| CreateElicitationResponse::new(ElicitationAction::Decline)));
    }

    fn refuse_control(&self, _request_id: &str) {}

    fn interrupt(&self) {
        self.0.interrupt_now();
    }

    /// The model (its `model` option), its other options (set_options) and the permission mode (AgentSpec::session_modes) at
    /// once; anything else is Claude Code's.
    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>> {
        let bridge = self.0.clone();
        let field = |name: &str| request.get(name).cloned().unwrap_or_default();
        let mode = PermissionMode::from(as_string(&field("mode"), ""));
        match as_string(&field("subtype"), "") {
            "set_model" => bridge.set_model(as_string(&field("model"), "")),
            "set_options" => bridge.set_options(as_json(&field("options"))),
            "set_permission_mode" if !matches!(mode, PermissionMode::Other(_)) => bridge.set_permission_mode(mode),
            _ => ready(Err(st().sessions.agent_refused.to_owned())).boxed_local(),
        }
    }

    fn stop(&self, _grace: Duration) -> LocalBoxFuture<'static, ()> {
        self.0.stop_now()
    }
}
