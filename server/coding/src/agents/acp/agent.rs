//! An ACP agent as a session or a run speaks to it: what it is asked, and what it does told as the thread shows it.

use crate::base::json::truthy;
use std::cell::{OnceCell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use agent_client_protocol_schema::v1::{
    ContentBlock, Cost, CreateElicitationRequest, CreateElicitationResponse, ElicitationAction, McpServer, PermissionOptionKind, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, SessionNotification, SessionUpdate, ToolCallContent, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
};
use futures_util::future::{FutureExt, LocalBoxFuture};
use serde_json::{Value, json};
use shared::types::{ToolOutput, WorkerLimit};
use tokio::sync::{Notify, oneshot};
use tokio::time::timeout;

use super::calls::{call_paths, command_of, is_mcp_call, mcp_tool_name, output_of, relative_inside, tool_of_kind, unwrap_shell, writes};
use super::lines::choose;
use super::options::{AcpSession, find_option, option_values};
use super::pictures::pictures_of;
use super::rpc::{AcpError, INVALID_PARAMS, Incoming, METHOD_NOT_FOUND, Reply, Rpc};
use super::transport::{EXIT_WAIT, Exited, Transport};
use super::types::WorkerEvent;
use crate::agents::specs::agents::{Images, UsageWay};
use crate::agents::specs::quota::{limits_of_grok, limits_of_quota};
use crate::base::json::{as_array, as_json};
use crate::base::text;

/// The code of an agent that asks the user to sign in.
pub const AUTH_REQUIRED: i64 = -32000;
const AUTH_WAIT: Duration = Duration::from_secs(5);
/// how much of a terminal's output is kept for its result (the thread shows its first lines), in UTF-16 units
const TERMINAL_KEPT: usize = 100_000;
/// how many ended calls are remembered by id, so that a late update of one is not told as a new call
const ENDED_KEPT: usize = 1000;

/// What a connection needs of the session or the run it works for. Each is called with nothing of the agent borrowed: it may
/// call back into it. A host that keeps its agent holds it weakly, or the two never end.
pub trait AcpHost {
    /// A call or a message, as the thread shows it.
    fn activity(&self, event: WorkerEvent);
    /// What the thread shows of a call's output (actions.ts, as of a Bash command).
    fn output(&self, text: &str) -> Option<ToolOutput>;
    /// A run's policy: whether a permission request is allowed.
    fn allow(&self, _call: &ToolCallUpdate) -> bool {
        false
    }
    /// A session's agent: the user answers its permission requests (`permission`), instead of `allow`.
    fn asks_user(&self) -> bool {
        false
    }
    fn permission(&self, _request: RequestPermissionRequest, _call: ToolCallUpdate) -> LocalBoxFuture<'static, RequestPermissionResponse> {
        std::future::ready(RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)).boxed_local()
    }
    /// Every call it tells of, as known so far, before the thread hears of it.
    fn call(&self, _id: &str, _call: &Call) {}
    /// The message being written, whole so far, before its `say`.
    fn partial(&self, _text: &str) {}
    /// What it tells besides its messages and calls (thoughts, a plan, its meter, its commands, its options). A thought and
    /// a plan come after the message written before them (it is said first).
    fn update(&self, _update: SessionUpdate) {}
    /// Questions to the user (elicitation, form mode) are advertised only then.
    fn asks_questions(&self) -> bool {
        false
    }
    fn elicitation(&self, _request: CreateElicitationRequest) -> LocalBoxFuture<'static, CreateElicitationResponse> {
        std::future::ready(CreateElicitationResponse::new(ElicitationAction::Decline)).boxed_local()
    }
    /// Its usage windows (`quota/status_update`, or the answer of `quota/status`), when it has any.
    fn quota(&self, _limits: Vec<WorkerLimit>) {}
}

/// Who the agent is told it speaks to.
#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
}

pub struct AgentSetup {
    pub cwd: PathBuf,
    pub client: ClientInfo,
    /// how the pictures its calls made are read (its spec), for an agent that draws
    pub images: Option<Images>,
    /// how it says its usage windows, when not by ACP's quota
    pub usage: Option<UsageWay>,
    pub host: Rc<dyn AcpHost>,
}

#[derive(Debug, Clone)]
pub struct OpenOptions {
    pub mcp_servers: Vec<McpServer>,
    /// appended to the agent's own instructions when it can take them (codex-acp), else returned for the first message
    pub system_prompt: Option<String>,
    /// the agent's conversation to go on with (session/load); a new one when it cannot be loaded
    pub load: Option<String>,
    /// goes on in a copy of `load` (session/fork), never in it: a new one when the agent makes no copy
    pub fork: bool,
    /// asks auth/status first (a run); a session learns it from session/new instead
    pub check_auth: bool,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self { mcp_servers: Vec::new(), system_prompt: None, load: None, fork: false, check_auth: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SignIn {
    Ready,
    SignedOut,
}

/// What the agent said of a call so far.
#[derive(Debug, Clone, Default)]
pub struct Call {
    pub fields: ToolCallUpdateFields,
    pub done: bool,
    /// whether the thread was told of it: held until its input is known (OpenCode sends it in a later update)
    announced: bool,
    /// what its terminal printed, as codex-acp sends it (`_meta.terminal_output_delta`, in pieces): no `terminal`
    /// capability is announced
    terminal: String,
    terminal_length: usize,
}

/// Whether a call says what it does: an input beyond its folder, or a diff (OpenCode's first message has only its folder or
/// nothing).
fn call_known(call: &Call) -> bool {
    let input = call.fields.raw_input.as_ref().map(as_json);
    input.is_some_and(|input| input.keys().any(|key| key != "cwd")) || call.fields.content.iter().flatten().any(|each| matches!(each, ToolCallContent::Diff(_)))
}

#[derive(Default)]
struct State {
    files: Vec<String>,
    denied: u32,
    cost: Option<Cost>,
    report: String,
    /// the calls not ended yet, in the order they came: an ended one is let go, its input, diffs and output with it
    calls: Vec<(String, Rc<Call>)>,
    ended: HashSet<String>,
    ended_order: VecDeque<String>,
    session_id: Option<String>,
    /// the message being written: its id and its text
    message: (Option<String>, Rc<String>),
    sign_in: Option<SignIn>,
    can_load: bool,
    can_fork: bool,
    takes_system_prompt: bool,
    /// the MCP servers the session was given, by name: how its MCP calls are recognized (mcp_tool_name)
    servers: Vec<String>,
    takes_images: bool,
    has_quota: bool,
    /// it said what MCP servers it takes, and http is not among them
    refuses_http: bool,
    /// the servers it was not given for that
    withheld: Vec<String>,
    turn_usage: Option<Value>,
    turn_open: bool,
}

struct Inner {
    setup: AgentSetup,
    exited: Exited,
    kill: Rc<dyn Fn()>,
    rpc: OnceCell<Rc<Rpc>>,
    state: RefCell<State>,
    signed: Notify,
}

/// The agent's side of one process. Dropping it closes it.
pub struct AcpAgent(Rc<Inner>);

/// What the agent's lines are handed to: held weakly, so that a dropped agent is closed.
struct Heard(Weak<Inner>);

impl Incoming for Heard {
    fn request(&self, method: &str, params: Value) -> Reply {
        match self.0.upgrade() {
            Some(inner) => inner.asked(method, params),
            None => Reply::Now(Err(refusal(METHOD_NOT_FOUND, "\"Method not found\"", Value::Null))),
        }
    }

    fn notification(&self, method: &str, params: Value) {
        let Some(inner) = self.0.upgrade() else { return };
        match method {
            "session/update" => inner.update(params),
            "quota/status_update" => inner.setup.host.quota(limits_of_quota(&params)),
            "auth/status_update" => inner.auth_state(&params),
            _ => {}
        }
    }
}

fn refusal(code: i64, message: &str, data: Value) -> AcpError {
    AcpError::Agent { code, message: message.to_owned(), data }
}

impl Inner {
    fn rpc(&self) -> &Rc<Rpc> {
        self.rpc.get().expect("connected as soon as made")
    }

    /// Sends a request and waits for its answer, or for the process to be gone.
    async fn answer<T>(&self, mut answer: oneshot::Receiver<Result<T, AcpError>>) -> Result<T, AcpError> {
        let why = tokio::select! {
            biased;
            got = &mut answer => match got {
                Ok(result) => return result,
                Err(_) => None,
            },
            why = self.exited.clone() => Some(why),
        };
        match why {
            // it may have answered before it went
            Some(why) => timeout(EXIT_WAIT, answer).await.ok().and_then(Result::ok).unwrap_or(Err(AcpError::Gone(why))),
            None => {
                let why = timeout(EXIT_WAIT, self.exited.clone()).await.ok().filter(|why| !why.is_empty());
                Err(AcpError::Gone(why.unwrap_or_else(|| self.rpc().closed_reason())))
            }
        }
    }

    async fn ask(&self, method: &str, params: Value) -> Result<Value, AcpError> {
        let answer = self.rpc().request(method, params, |result| result);
        self.answer(answer).await
    }

    fn asked(self: &Rc<Self>, method: &str, params: Value) -> Reply {
        let invalid = || Reply::Now(Err(refusal(INVALID_PARAMS, "Invalid params", Value::Null)));
        match method {
            "session/request_permission" => serde_json::from_value(params).map_or_else(|_| invalid(), |request| self.answer_permission(request)),
            "elicitation/create" => {
                let Ok(request) = serde_json::from_value(params) else { return invalid() };
                let host = &self.setup.host;
                let answer =
                    if host.asks_questions() { host.elicitation(request) } else { std::future::ready(CreateElicitationResponse::new(ElicitationAction::Decline)).boxed_local() };
                Reply::Later(answer.map(|answer| serde_json::to_value(answer).unwrap_or_default()).boxed_local())
            }
            _ => Reply::Now(Err(refusal(METHOD_NOT_FOUND, &format!("\"Method not found\": {method}"), json!({ "method": method })))),
        }
    }

    fn auth_state(&self, params: &Value) {
        let state = match params.get("state").and_then(Value::as_str) {
            Some("authenticated" | "not_required") => SignIn::Ready,
            Some("unauthenticated") => SignIn::SignedOut,
            _ => return,
        };
        self.state.borrow_mut().sign_in = Some(state);
        self.signed.notify_one();
    }

    fn find(&self, id: &str) -> Option<Rc<Call>> {
        self.state.borrow().calls.iter().find(|(each, _)| each == id).map(|(_, call)| call.clone())
    }

    /// Changes a call that is still there.
    fn change(&self, id: &str, change: impl FnOnce(&mut Call)) {
        if let Some((_, call)) = self.state.borrow_mut().calls.iter_mut().find(|(each, _)| each == id) {
            change(Rc::make_mut(call));
        }
    }

    fn answer_permission(&self, request: RequestPermissionRequest) -> Reply {
        let id = request.tool_call.tool_call_id.0.to_string();
        let mut call = request.tool_call.clone();
        let known = self.find(&id);
        if let Some(known) = &known {
            let fields = &mut call.fields;
            fields.kind = fields.kind.or(known.fields.kind);
            fields.locations = fields.locations.take().or_else(|| known.fields.locations.clone());
            fields.content = fields.content.take().or_else(|| known.fields.content.clone());
            fields.raw_input = fields.raw_input.take().or_else(|| known.fields.raw_input.clone());
        }
        // what the request tells of the call (its diff, its command) is kept for its end
        self.change(&id, |kept| {
            kept.fields.kind = call.fields.kind;
            kept.fields.locations.clone_from(&call.fields.locations);
            kept.fields.content.clone_from(&call.fields.content);
            kept.fields.raw_input.clone_from(&call.fields.raw_input);
        });
        let host = &self.setup.host;
        if host.asks_user() {
            self.flush_message();
            if known.is_none() {
                let mut told = call.clone();
                told.fields.status = Some(ToolCallStatus::Pending);
                self.tool_call(told);
            }
            let answer = host.permission(request, call);
            return Reply::Later(answer.map(|answer| serde_json::to_value(answer).unwrap_or_default()).boxed_local());
        }
        let allowed = host.allow(&call);
        let wanted: &[PermissionOptionKind] = if allowed { &[PermissionOptionKind::AllowOnce] } else { &[PermissionOptionKind::RejectOnce, PermissionOptionKind::RejectAlways] };
        if !allowed {
            self.state.borrow_mut().denied += 1;
        }
        Reply::Now(Ok(serde_json::to_value(choose(&request.options, wanted)).unwrap_or_default()))
    }

    fn update(&self, mut params: Value) {
        let update = params.get("update").cloned().unwrap_or_default();
        let message_id = update.get("messageId").and_then(Value::as_str).map(str::to_owned);
        let Ok(notification) = serde_json::from_value::<SessionNotification>(params.take()) else {
            // its words are not repeated: they may hold what a call read
            eprintln!("acp: a session/update that cannot be read was left aside");
            return;
        };
        if self.state.borrow().session_id.as_deref() != Some(&*notification.session_id.0) {
            return;
        }
        match &notification.update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                let ContentBlock::Text(said) = &chunk.content else { return };
                if message_id != self.state.borrow().message.0 {
                    self.flush_message();
                }
                let whole = {
                    let mut state = self.state.borrow_mut();
                    state.message.0 = message_id;
                    Rc::make_mut(&mut state.message.1).push_str(&said.text);
                    state.message.1.clone()
                };
                self.setup.host.partial(&whole);
                return;
            }
            SessionUpdate::UsageUpdate(usage) => {
                if let Some(cost) = &usage.cost {
                    self.state.borrow_mut().cost = Some(cost.clone());
                }
            }
            SessionUpdate::AgentThoughtChunk(_) | SessionUpdate::Plan(_) => self.flush_message(),
            SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_) => {
                self.flush_message();
                // the first news of a call and the ones after it are read alike
                if let Ok(call) = serde_json::from_value(update) {
                    self.tool_call(call);
                }
                return;
            }
            _ => {}
        }
        self.setup.host.update(notification.update);
    }

    fn flush_message(&self) {
        let (_, said) = std::mem::take(&mut self.state.borrow_mut().message);
        let said = text::trim(&said);
        if said.is_empty() {
            return;
        }
        self.state.borrow_mut().report = said.to_owned();
        self.setup.host.activity(WorkerEvent::Say { text: said.to_owned() });
    }

    fn tool_call(&self, update: ToolCallUpdate) {
        let id = update.tool_call_id.0.to_string();
        let printed = update.meta.as_ref().and_then(|meta| meta.get("terminal_output_delta")?.get("data")?.as_str());
        let new = update.fields;
        let status = new.status;
        if self.state.borrow().ended.contains(&id) {
            let fields = ToolCallUpdateFields::new().kind(new.kind).title(new.title).raw_input(new.raw_input).locations(new.locations).content(new.content);
            self.setup.host.call(&id, &Call { fields, done: true, ..Call::default() });
            return;
        }
        if self.find(&id).is_none() {
            let mut fields = new.clone();
            fields.status = None;
            self.state.borrow_mut().calls.push((id.clone(), Rc::new(Call { fields, ..Call::default() })));
        }
        self.change(&id, |call| {
            let fields = &mut call.fields;
            fields.kind = new.kind.or(fields.kind);
            fields.title = new.title.or_else(|| fields.title.take());
            fields.raw_input = new.raw_input.or_else(|| fields.raw_input.take());
            fields.raw_output = new.raw_output.or_else(|| fields.raw_output.take());
            fields.locations = new.locations.or_else(|| fields.locations.take());
            fields.content = new.content.or_else(|| fields.content.take());
            if let Some(printed) = printed.filter(|_| call.terminal_length < TERMINAL_KEPT) {
                let room = TERMINAL_KEPT - call.terminal_length;
                let length = text::len(printed);
                if length > room {
                    call.terminal.push_str(&text::slice(printed, 0, Some(room as i64)));
                } else {
                    call.terminal.push_str(printed);
                }
                call.terminal_length += length.min(room);
            }
        });
        let Some(call) = self.find(&id) else { return };
        self.setup.host.call(&id, &call);
        if call_known(&call) {
            self.announce(&id);
        }
        if matches!(status, Some(ToolCallStatus::Completed | ToolCallStatus::Failed)) && self.find(&id).is_some_and(|call| !call.done) {
            self.finish_call(&id, status == Some(ToolCallStatus::Completed));
        }
    }

    /// Tell the thread of a call now, with what is known of it (before the user is asked about it).
    fn announce(&self, id: &str) {
        let Some(call) = self.find(id).filter(|call| !call.announced) else { return };
        self.change(id, |call| call.announced = true);
        self.setup.host.activity(WorkerEvent::Act { id: id.to_owned(), tool: self.tool_name(&call.fields), detail: self.detail(&call.fields) });
    }

    fn finish_call(&self, id: &str, ok: bool) {
        self.announce(id);
        self.change(id, |call| call.done = true);
        let Some(call) = self.find(id) else { return };
        if ok && call.fields.kind.is_some_and(writes) {
            for file in call_paths(&call.fields) {
                let Some(file) = relative_inside(&self.setup.cwd, &file) else { continue };
                let mut state = self.state.borrow_mut();
                if !state.files.contains(&file) {
                    state.files.push(file);
                }
            }
        }
        let said = output_of(&call.fields, &call.terminal);
        let output = self.setup.host.output(&said);
        let pictures = self.setup.images.filter(|_| ok).map(|images| pictures_of(images, &call.fields, &said)).unwrap_or_default();
        self.setup.host.activity(WorkerEvent::ActDone { id: id.to_owned(), ok, output, pictures });
        let mut state = self.state.borrow_mut();
        state.calls.retain(|(each, _)| each != id);
        if state.ended.insert(id.to_owned()) {
            state.ended_order.push_back(id.to_owned());
        }
        if state.ended_order.len() > ENDED_KEPT
            && let Some(oldest) = state.ended_order.pop_front()
        {
            state.ended.remove(&oldest);
        }
    }

    fn fail_open_calls(&self) {
        let open: Vec<String> = self.state.borrow().calls.iter().filter(|(_, call)| !call.done).map(|(id, _)| id.clone()).collect();
        for id in open {
            self.finish_call(&id, false);
        }
    }

    /// The turn is over, however it ended: its message is said, and its calls still open failed unless they are kept.
    fn end_turn(&self, keep_open_calls: bool) {
        if !std::mem::take(&mut self.state.borrow_mut().turn_open) {
            return;
        }
        self.flush_message();
        if !keep_open_calls {
            self.fail_open_calls();
        }
    }

    /// Claude's name for the call's tool: an MCP tool's of a server the session was given, else by its kind, else what the
    /// agent calls it; an MCP tool of a server Snowkite did not give (codex's own) by its title, never as a command.
    fn tool_name(&self, call: &ToolCallUpdateFields) -> String {
        if let Some(named) = mcp_tool_name(call, &self.state.borrow().servers) {
            return named;
        }
        let said = [&call.name, &call.title].map(|said| said.as_deref().filter(|said| !said.is_empty()));
        let [name, title] = said;
        let named = if is_mcp_call(call.raw_input.as_ref()) { title.or(name) } else { call.kind.and_then(tool_of_kind).or(name).or(title) };
        named.unwrap_or("Tool").to_owned()
    }

    fn detail(&self, call: &ToolCallUpdateFields) -> String {
        let command = command_of(call.raw_input.as_ref());
        if call.kind == Some(agent_client_protocol_schema::v1::ToolKind::Execute) && !command.is_empty() {
            return unwrap_shell(&command);
        }
        let paths: Vec<String> = call_paths(call).into_iter().map(|file| relative_inside(&self.setup.cwd, &file).unwrap_or(file)).collect();
        if paths.is_empty() { call.title.clone().unwrap_or_default() } else { paths.join(", ") }
    }

    async fn start(&self) -> Result<(usize, bool), AcpError> {
        let mut capabilities = json!({ "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false });
        if self.setup.host.asks_questions() {
            capabilities["elicitation"] = json!({ "form": {} });
        }
        let client = &self.setup.client;
        let init =
            self.ask("initialize", json!({ "protocolVersion": 1, "clientCapabilities": capabilities, "clientInfo": { "name": client.name, "version": client.version } })).await?;
        let capabilities = &init["agentCapabilities"];
        let mut state = self.state.borrow_mut();
        state.can_load = capabilities["loadSession"] == true;
        state.can_fork = truthy(&capabilities["sessionCapabilities"]["fork"]);
        state.takes_system_prompt = truthy(&capabilities["sessionCapabilities"]["systemPrompt"]);
        state.takes_images = capabilities["promptCapabilities"]["image"] == true;
        let mcp = &capabilities["mcpCapabilities"];
        state.refuses_http = mcp.is_object() && mcp["http"] != true;
        state.has_quota = !capabilities["quota"].is_null();
        Ok((as_array(&init["authMethods"]).len(), truthy(&capabilities["auth"]["status"])))
    }

    /// The session an answer of session/new or session/load describes.
    fn session(&self, answer: &Value, loaded: bool) -> AcpSession {
        AcpSession {
            session_id: self.state.borrow().session_id.clone().unwrap_or_default(),
            config_options: as_array(&answer["configOptions"]).to_vec(),
            modes: answer["modes"].clone(),
            loaded,
            system_prompt_taken: false,
        }
    }

    async fn load_session(self: &Rc<Self>, session_id: &str, mut params: Value) -> Result<Option<AcpSession>, AcpError> {
        params["sessionId"] = session_id.into();
        let (inner, loading) = (self.clone(), session_id.to_owned());
        let answer = self.rpc().request("session/load", params, move |result| {
            if result.is_ok() {
                inner.state.borrow_mut().session_id = Some(loading);
            }
            result
        });
        match self.answer(answer).await {
            Ok(answer) => Ok(Some(self.session(&answer, true))),
            Err(AcpError::Agent { code, .. }) if code != AUTH_REQUIRED => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// A conversation that starts as a copy of `session_id`; none when the agent refuses.
    async fn fork_session(self: &Rc<Self>, session_id: &str, mut params: Value) -> Result<Option<AcpSession>, AcpError> {
        params["sessionId"] = session_id.into();
        let inner = self.clone();
        let answer = self.rpc().request("session/fork", params, move |result| {
            if let Ok(answer) = &result {
                inner.state.borrow_mut().session_id = answer["sessionId"].as_str().map(str::to_owned);
            }
            result
        });
        match self.answer(answer).await {
            Ok(answer) => Ok(answer["sessionId"].is_string().then(|| self.session(&answer, true))),
            Err(AcpError::Agent { code, .. }) if code != AUTH_REQUIRED => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn new_or_loaded(self: &Rc<Self>, load: Option<String>, fork: bool, params: Value) -> Result<AcpSession, AcpError> {
        let (can_load, can_fork) = (self.state.borrow().can_load, self.state.borrow().can_fork);
        let load = load.filter(|load| !load.is_empty());
        if fork {
            if let Some(load) = load.filter(|_| can_fork)
                && let Some(session) = self.fork_session(&load, params.clone()).await?
            {
                return Ok(session);
            }
        } else if let Some(load) = load.filter(|_| can_load)
            && let Some(session) = self.load_session(&load, params.clone()).await?
        {
            return Ok(session);
        }
        let inner = self.clone();
        let answer = self.rpc().request("session/new", params, move |result| {
            if let Ok(answer) = &result {
                inner.state.borrow_mut().session_id = answer["sessionId"].as_str().map(str::to_owned);
            }
            result
        });
        let answer = self.answer(answer).await?;
        Ok(self.session(&answer, false))
    }

    /// The session's options as they are after one was set.
    async fn set_config_option(&self, session: &AcpSession, id: &str, mut params: Value) -> Result<Vec<Value>, AcpError> {
        params["sessionId"] = session.session_id.as_str().into();
        params["configId"] = id.into();
        let answer = self.ask("session/set_config_option", params).await?;
        let options = as_array(&answer["configOptions"]);
        Ok(if options.is_empty() { session.config_options.clone() } else { options.to_vec() })
    }
}

impl AcpAgent {
    /// Connects to the agent's process. Must run inside a `LocalSet`.
    pub fn new(transport: Transport, setup: AgentSetup) -> Self {
        let Transport { reader, writer, exited, kill, .. } = transport;
        let inner = Rc::new(Inner { setup, exited, kill, rpc: OnceCell::new(), state: RefCell::default(), signed: Notify::new() });
        let rpc = Rpc::connect(reader, writer, Rc::new(Heard(Rc::downgrade(&inner))));
        let _ = inner.rpc.set(rpc);
        Self(inner)
    }

    /// Asks the agent for its usage windows now (only when it advertised them); told to the host, never fails.
    pub async fn read_quota(&self) {
        if !self.0.state.borrow().has_quota {
            if self.0.setup.usage == Some(UsageWay::Grok) {
                self.read_grok_usage().await;
            }
            return;
        }
        if let Ok(answer) = self.0.ask("quota/status", json!({})).await {
            self.0.setup.host.quota(limits_of_quota(&answer));
        }
    }

    async fn read_grok_usage(&self) {
        for method in ["_x.ai/account/usage", "_x.ai/billing"] {
            match self.0.ask(method, json!({})).await {
                Ok(answer) => {
                    let limits = limits_of_grok(&answer);
                    if !limits.is_empty() {
                        self.0.setup.host.quota(limits);
                    }
                    return;
                }
                Err(AcpError::Agent { code: METHOD_NOT_FOUND, .. }) => {}
                Err(_) => return,
            }
        }
    }

    pub async fn signed_in(&self) -> Result<SignIn, AcpError> {
        let (auth_methods, status) = self.0.start().await?;
        if auth_methods == 0 || !status {
            return Ok(SignIn::Ready);
        }
        let answer = self.0.ask("auth/status", json!({})).await?;
        self.0.auth_state(&answer);
        if self.0.state.borrow().sign_in.is_none() {
            let _ = timeout(AUTH_WAIT, self.0.signed.notified()).await;
        }
        Ok(self.0.state.borrow().sign_in.unwrap_or(SignIn::Ready))
    }

    pub async fn open(&self, options: OpenOptions) -> Result<AcpSession, AcpError> {
        let (_, status) = self.0.start().await?;
        if status && options.check_auth && self.0.ask("auth/status", json!({})).await?["state"] == "unauthenticated" {
            return Err(AcpError::SignedOut);
        }
        let mut mcp_servers = options.mcp_servers;
        if self.0.state.borrow().refuses_http {
            let (taken, withheld) = mcp_servers.into_iter().partition(|server| !matches!(server, McpServer::Http(_)));
            mcp_servers = taken;
            let withheld: Vec<McpServer> = withheld;
            let names = withheld.iter().filter_map(|server| if let McpServer::Http(server) = server { Some(server.name.clone()) } else { None });
            self.0.state.borrow_mut().withheld = names.collect();
        }
        let mcp_servers = serde_json::to_value(&mcp_servers).unwrap_or_default();
        let takes_system_prompt = {
            let mut state = self.0.state.borrow_mut();
            state.servers = as_array(&mcp_servers).iter().filter_map(|server| server["name"].as_str().map(str::to_owned)).collect();
            state.takes_system_prompt
        };
        let system_prompt = options.system_prompt.filter(|prompt| takes_system_prompt && !prompt.is_empty());
        let mut params = json!({ "cwd": self.0.setup.cwd.to_string_lossy(), "mcpServers": mcp_servers });
        if let Some(system_prompt) = &system_prompt {
            params["systemPrompt"] = json!({ "mode": "append", "content": [{ "type": "text", "text": system_prompt }] });
        }
        match self.0.new_or_loaded(options.load, options.fork, params).await {
            Ok(session) => Ok(AcpSession { system_prompt_taken: system_prompt.is_some(), ..session }),
            Err(AcpError::Agent { code: AUTH_REQUIRED, .. }) => Err(AcpError::SignedOut),
            Err(error) => Err(error),
        }
    }

    /// False when the session does not offer the mode.
    pub async fn set_mode(&self, session: &AcpSession, mode: &str) -> Result<bool, AcpError> {
        let option = find_option(&session.config_options, "mode").filter(|option| option_values(option).contains(&mode));
        if let Some(id) = option.and_then(|option| option["id"].as_str()) {
            self.0.set_config_option(session, id, json!({ "value": mode })).await?;
            return Ok(true);
        }
        if !as_array(&session.modes["availableModes"]).iter().any(|each| each["id"] == mode) {
            return Ok(false);
        }
        self.0.ask("session/set_mode", json!({ "sessionId": session.session_id, "modeId": mode })).await?;
        Ok(true)
    }

    /// The session's model, when it has a `model` option that takes it; the options as they are after, None when it does not.
    pub async fn set_model(&self, session: &AcpSession, model: &str) -> Result<Option<Vec<Value>>, AcpError> {
        let Some(option) = find_option(&session.config_options, "model") else { return Ok(None) };
        let values = option_values(option);
        if !values.is_empty() && !values.contains(&model) {
            return Ok(None);
        }
        let id = option["id"].as_str().unwrap_or_default();
        self.0.set_config_option(session, id, json!({ "value": model })).await.map(Some)
    }

    /// One of the session's other options (option_choices), when it has it and offers that value; the options as they are
    /// after, None when not.
    pub async fn set_option(&self, session: &AcpSession, id: &str, value: &str) -> Result<Option<Vec<Value>>, AcpError> {
        let Some(option) = session.config_options.iter().find(|option| option["id"] == id) else { return Ok(None) };
        let params = if option["type"] == "boolean" {
            json!({ "type": "boolean", "value": value == "on" })
        } else if option_values(option).contains(&value) {
            json!({ "value": value })
        } else {
            return Ok(None);
        };
        self.0.set_config_option(session, id, params).await.map(Some)
    }

    /// One turn: its stop reason. `keep_open_calls`: a call still open at its end stays open (a session: its last update may
    /// come after).
    pub async fn prompt(&self, content: Vec<ContentBlock>, keep_open_calls: bool) -> Result<String, AcpError> {
        let session_id = {
            let mut state = self.0.state.borrow_mut();
            let Some(session_id) = state.session_id.clone() else { return Err(AcpError::Gone("no session".to_owned())) };
            state.report.clear();
            state.denied = 0;
            state.files.clear();
            state.turn_usage = None;
            state.turn_open = true;
            session_id
        };
        let inner = self.0.clone();
        let params = json!({ "sessionId": session_id, "prompt": content });
        let answer = self.0.rpc().request("session/prompt", params, move |result| {
            if let Ok(answer) = &result {
                // outside the protocol's schema, as codex-acp sends it
                inner.state.borrow_mut().turn_usage = answer.get("usage").map(|usage| Value::Object(as_json(usage).clone()));
            }
            inner.end_turn(keep_open_calls);
            result
        });
        let answer = self.0.answer(answer).await;
        self.0.end_turn(keep_open_calls);
        Ok(answer?["stopReason"].as_str().unwrap_or_default().to_owned())
    }

    /// The calls of a turn still open, failed: the turn ended without them (stopped, or the agent gone).
    pub fn fail_open_calls(&self) {
        self.0.fail_open_calls();
    }

    /// session/close when the agent has it, then the process.
    pub async fn shut(&self) {
        let session_id = self.0.state.borrow().session_id.clone();
        if let Some(session_id) = session_id {
            let closed = self.0.rpc().request("session/close", json!({ "sessionId": session_id }), |_| ());
            let _ = timeout(EXIT_WAIT, closed).await;
        }
        self.close();
    }

    pub fn exited(&self) -> Exited {
        self.0.exited.clone()
    }

    pub fn cancel(&self) {
        let session_id = self.0.state.borrow().session_id.clone();
        if let Some(session_id) = session_id {
            self.0.rpc().notify("session/cancel", json!({ "sessionId": session_id }));
        }
    }

    pub fn close(&self) {
        self.0.rpc().close();
        (self.0.kill)();
    }

    /// What the agent said of a call so far (its kind, input, diffs), by its id.
    pub fn call(&self, id: &str) -> Option<Rc<Call>> {
        self.0.find(id)
    }

    /// Tell the thread of a call now, with what is known of it (before the user is asked about it).
    pub fn announce(&self, id: &str) {
        self.0.announce(id);
    }

    pub fn tool_name(&self, call: &ToolCallUpdateFields) -> String {
        self.0.tool_name(call)
    }

    /// The files the turn's calls changed, from the agent's folder.
    pub fn files(&self) -> Vec<String> {
        self.0.state.borrow().files.clone()
    }

    /// How many permission requests of the turn a run's policy refused.
    pub fn denied(&self) -> u32 {
        self.0.state.borrow().denied
    }

    pub fn cost(&self) -> Option<Cost> {
        self.0.state.borrow().cost.clone()
    }

    /// The last message of the turn.
    pub fn report(&self) -> String {
        self.0.state.borrow().report.clone()
    }

    /// It takes pictures in a prompt (promptCapabilities.image).
    pub fn takes_images(&self) -> bool {
        self.0.state.borrow().takes_images
    }

    /// The servers it was not given, as it takes none over HTTP.
    pub fn withheld(&self) -> Vec<String> {
        self.0.state.borrow().withheld.clone()
    }

    /// What the last turn's answer said it used.
    pub fn turn_usage(&self) -> Option<Value> {
        self.0.state.borrow().turn_usage.clone()
    }

    /// Any request, for the tests that play a recording with requests the connection does not make twice.
    #[cfg(test)]
    async fn ask(&self, method: &str, params: Value) -> Result<Value, AcpError> {
        self.0.ask(method, params).await
    }
}

impl Drop for AcpAgent {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
