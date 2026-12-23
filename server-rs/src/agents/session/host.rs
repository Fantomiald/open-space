//! What the agent does and asks, as the lines of `claude -p`.

use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Duration;

use agent_client_protocol_schema::v1::{
    CreateElicitationRequest, CreateElicitationResponse, ElicitationAction, PermissionOptionKind, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SessionUpdate, ToolCallUpdate, ToolKind, UsageUpdate,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::{FutureExt, LocalBoxFuture, ready};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use shared::automation::triggers::{ALWAYS_ASKED_TOOLS, MCP_SERVER_NAME};
use shared::types::{ImageUpload, Num, PermissionMode, ToolOutput, WorkerLimit};
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use super::key_files::touches_key_file;
use super::process::{Asked, Bridge};
use crate::agents::acp::agent::{AcpHost, Call};
use crate::agents::acp::calls::{call_paths, is_mcp_call, writes};
use crate::agents::acp::lines::{Change, asked_tool, changes_of, choose, commands_of, edit_result, input_of, plan_input};
use crate::agents::acp::pictures::{PICTURE_WAIT, PictureRef, picture_size, resolve_pictures, text_pictures};
use crate::agents::acp::rules::{AskedCall, allowed_by_rules};
use crate::agents::acp::types::WorkerEvent;
use crate::agents::specs::agents::{FIND_TOOLS, spec_of};
use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::random_id;
use crate::base::json::{as_array, as_string};
use crate::claude::process::{run_tools, session_tools};
use crate::claude::stream::actions::tool_output;
use crate::claude::stream::diffs::{DIFF_TOOLS, change_hunk};
use crate::i18n::st;

/// How long the picture folder of a session on an agent outlives its process: the thread copies its pictures right away.
const PICTURE_DIR_GRACE: Duration = Duration::from_secs(60);
/// how often a picture still being made is looked for
const PICTURE_EVERY: Duration = Duration::from_secs(1);

/// What the agent's connection calls. Held weakly: the bridge keeps its agent, which must not keep it.
pub(super) struct Host(pub Weak<Bridge>);

impl AcpHost for Host {
    fn activity(&self, event: WorkerEvent) {
        if let Some(bridge) = self.0.upgrade() {
            bridge.activity(event);
        }
    }

    fn output(&self, text: &str) -> Option<ToolOutput> {
        tool_output("Bash", &Value::from(text), &Value::Null)
    }

    fn asks_user(&self) -> bool {
        true
    }

    fn permission(&self, request: RequestPermissionRequest, call: ToolCallUpdate) -> LocalBoxFuture<'static, RequestPermissionResponse> {
        match self.0.upgrade() {
            Some(bridge) => bridge.ask(request, &call),
            None => ready(RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)).boxed_local(),
        }
    }

    fn call(&self, id: &str, call: &Call) {
        if let Some(bridge) = self.0.upgrade() {
            bridge.watch_call(id, call);
        }
    }

    fn partial(&self, text: &str) {
        if let Some(bridge) = self.0.upgrade() {
            bridge.partial(text);
        }
    }

    fn update(&self, update: SessionUpdate) {
        if let Some(bridge) = self.0.upgrade() {
            bridge.update(update);
        }
    }

    fn asks_questions(&self) -> bool {
        true
    }

    fn elicitation(&self, request: CreateElicitationRequest) -> LocalBoxFuture<'static, CreateElicitationResponse> {
        match self.0.upgrade() {
            Some(bridge) => bridge.elicit(&request),
            None => ready(CreateElicitationResponse::new(ElicitationAction::Cancel)).boxed_local(),
        }
    }

    fn quota(&self, limits: Vec<WorkerLimit>) {
        if let Some(bridge) = self.0.upgrade() {
            bridge.deps.limits(&bridge.provider, limits);
        }
    }
}

/// The key Claude's tool of this name shows a call by.
fn shown_by(tool: &str) -> &'static str {
    match tool {
        "Bash" => "command",
        "Read" | "Edit" => "file_path",
        "Grep" => "pattern",
        "WebFetch" => "url",
        _ => "description",
    }
}

impl Bridge {
    fn assistant(&self, content: Value) {
        let id = self.state.borrow().message_id.clone();
        let message = json!({ "id": id, "role": "assistant", "model": self.model(), "content": content });
        self.emit(json!({ "type": "assistant", "parent_tool_use_id": null, "message": message }));
    }

    fn tool_result(&self, block: Value, result: Option<Value>) {
        let mut line = json!({ "type": "user", "parent_tool_use_id": null, "message": { "role": "user", "content": [block] } });
        if let Some(result) = result {
            line["tool_use_result"] = result;
        }
        self.emit(line);
    }

    fn result(&self, id: &str, text: &str, failed: bool, change: Option<&Change>, quiet: bool) {
        let mut block = json!({ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": failed });
        if quiet {
            block["quiet"] = json!(true);
        }
        self.tool_result(block, change.map(|change| edit_result(change, change_hunk)));
    }

    fn activity(self: &Rc<Self>, event: WorkerEvent) {
        self.state.borrow_mut().thinking = false;
        let pictures = match event {
            WorkerEvent::Say { text } => {
                if self.state.borrow().sealed {
                    return;
                }
                self.state.borrow_mut().last_partial.clear();
                self.assistant(json!([{ "type": "text", "text": text }]));
                let folders: Vec<String> = self.picture_folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect();
                if folders.is_empty() { Vec::new() } else { text_pictures(&text, &folders) }
            }
            WorkerEvent::Act { id, tool, detail } => {
                {
                    let mut state = self.state.borrow_mut();
                    state.last_partial.clear();
                    state.tools.insert(id.clone(), tool.clone());
                }
                let call = self.agent().call(&id).filter(|call| tool.starts_with("mcp__") || is_mcp_call(call.fields.raw_input.as_ref()));
                let input = call.map_or_else(|| json!({ shown_by(&tool): detail }), |call| input_of(&call.fields, &tool));
                self.assistant(json!([{ "type": "tool_use", "id": id, "name": tool, "input": input }]));
                Vec::new()
            }
            WorkerEvent::ActDone { id, ok, output, pictures } => {
                self.done(&id, ok, output);
                pictures
            }
            WorkerEvent::Picture { .. } | WorkerEvent::End { .. } => Vec::new(),
        };
        if !pictures.is_empty() && !self.picture_folders.is_empty() && !self.state.borrow().sealed {
            spawn_local(self.clone().show_pictures(pictures));
        }
    }

    /// A call's end: its output, and for an edit the diff of each file as Claude's Edit gives it (the first with the call,
    /// any other as a call of its own), whenever the agent sent it (the call, a later update, its permission request).
    fn done(&self, id: &str, ok: bool, output: Option<ToolOutput>) {
        let (reason, tool) = {
            let mut state = self.state.borrow_mut();
            let reason = state.refused.remove(id).or_else(|| state.sealed.then(|| st().sessions.key_file_refused.to_owned()));
            (reason, state.tools.remove(id).unwrap_or_default())
        };
        let refused = reason.is_some();
        let text = reason.or_else(|| output.map(|output| output.lines.join("\n"))).unwrap_or_default();
        let changes = match self.agent().call(id) {
            Some(call) if ok && !refused && DIFF_TOOLS.contains(&tool.as_str()) => changes_of(call.fields.content.as_deref()),
            _ => Vec::new(),
        };
        self.result(id, &text, !ok || refused, changes.first(), ok && text.is_empty());
        for (at, change) in changes.iter().enumerate().skip(1) {
            let id = format!("{id}:{at}");
            self.assistant(json!([{ "type": "tool_use", "id": id, "name": "Edit", "input": { "file_path": change.path } }]));
            self.result(&id, "", false, Some(change), false);
        }
    }

    fn stream(&self, event: Value) {
        self.emit(json!({ "type": "stream_event", "parent_tool_use_id": null, "event": event }));
    }

    fn partial(&self, text: &str) {
        let (fresh, delta) = {
            let mut state = self.state.borrow_mut();
            if state.sealed {
                return;
            }
            state.thinking = false;
            let after = text.strip_prefix(state.last_partial.as_str()).filter(|_| !state.last_partial.is_empty());
            let said = (after.is_none(), after.unwrap_or(text).to_owned());
            text.clone_into(&mut state.last_partial);
            said
        };
        if fresh {
            self.stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }));
        }
        self.stream(json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": delta } }));
    }

    /// What the agent tells besides its messages and calls.
    fn update(&self, update: SessionUpdate) {
        let sealed = self.state.borrow().sealed;
        match update {
            SessionUpdate::AgentThoughtChunk(_) => {
                {
                    let mut state = self.state.borrow_mut();
                    if sealed || state.thinking {
                        return;
                    }
                    state.thinking = true;
                    state.last_partial.clear();
                }
                self.assistant(json!([{ "type": "thinking", "thinking": "" }]));
            }
            SessionUpdate::Plan(plan) => {
                if sealed {
                    return;
                }
                let number = {
                    let mut state = self.state.borrow_mut();
                    state.thinking = false;
                    state.last_partial.clear();
                    state.plans += 1;
                    state.plans
                };
                self.assistant(json!([{ "type": "tool_use", "id": format!("plan-{number}"), "name": "TodoWrite", "input": plan_input(&plan.entries) }]));
            }
            SessionUpdate::UsageUpdate(usage) => self.meter(&usage),
            SessionUpdate::AvailableCommandsUpdate(update) => {
                self.emit(json!({ "type": "system", "subtype": "commands_changed", "commands": commands_of(&update.available_commands) }));
            }
            SessionUpdate::ConfigOptionUpdate(update) => self.configure(as_array(&serde_json::to_value(update.config_options).unwrap_or_default()).to_vec()),
            SessionUpdate::CurrentModeUpdate(update) => {
                self.state.borrow_mut().mode = Some(update.current_mode_id.0.to_string());
                self.watch_mode();
            }
            _ => {}
        }
    }

    /// The agent's meter: how full its context is, and what it spent since it last said, in dollars only.
    /// Its cost is the whole conversation's: a conversation loaded again starts from what it says first.
    fn meter(&self, usage: &UsageUpdate) {
        let cost = usage.cost.as_ref().filter(|cost| cost.currency.to_uppercase() == "USD").map(|cost| cost.amount);
        let dollars = {
            let mut state = self.state.borrow_mut();
            state.metered = true;
            cost.map_or(0.0, |cost| {
                let first = if state.loaded { 0.0 } else { cost };
                let spent = state.cost_seen.map_or(first, |seen| (cost - seen).max(0.0));
                state.cost_seen = Some(cost);
                spent
            })
        };
        let mut line = json!({ "type": "agent_usage", "used": usage.used, "size": usage.size });
        if dollars > 0.0 {
            line["cost_usd"] = json!(Num(dollars));
            line["model"] = json!(self.model());
        }
        self.emit(line);
    }

    /// A permission request: answered at once when it names a key file, when plan refuses it or when the session's rules
    /// allow it, else put to the user.
    fn ask(&self, request: RequestPermissionRequest, call: &ToolCallUpdate) -> LocalBoxFuture<'static, RequestPermissionResponse> {
        let fields = &call.fields;
        let id = call.tool_call_id.0.to_string();
        let allow = [PermissionOptionKind::AllowOnce, PermissionOptionKind::AllowAlways];
        let reject = [PermissionOptionKind::RejectOnce, PermissionOptionKind::RejectAlways];
        let answer = |kinds: &[PermissionOptionKind]| ready(choose(&request.options, kinds)).boxed_local();
        if self.names_key_file(call) {
            return answer(&reject);
        }
        let name = self.agent().tool_name(fields);
        let tool = asked_tool(&name, fields.content.as_deref());
        let input = input_of(fields, tool);
        let plan = self.launch.borrow().session.permission_mode == PermissionMode::Plan;
        let reads = matches!(fields.kind, Some(ToolKind::Read | ToolKind::Search | ToolKind::Fetch));
        if plan && (fields.kind.is_some_and(writes) || (!tool.starts_with("mcp__") && !reads)) {
            self.agent().announce(&id);
            {
                let mut state = self.state.borrow_mut();
                state.refused.insert(id, st().sessions.plan_no_write.to_owned());
                state.denied_in_turn = true;
            }
            return answer(&reject);
        }
        if self.allowed_by_rules(tool, fields.kind, &input) {
            return answer(&allow);
        }
        self.agent().announce(&id);
        let request_id = random_id();
        let (told, asked) = oneshot::channel();
        self.state.borrow_mut().asked.insert(request_id.clone(), Asked { answer: told, options: request.options.clone() });
        let question = json!({ "subtype": "can_use_tool", "tool_name": tool, "input": input, "tool_use_id": id });
        self.emit(json!({ "type": "control_request", "request_id": request_id, "request": question }));
        async move { asked.await.unwrap_or_else(|_| RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)) }.boxed_local()
    }

    /// What the session does without asking, as Claude Code with --allowedTools: its own rules (a trigger's, a pipeline
    /// agent's) and the open-space tools of every session or run. switch_browser and keep_signed_in are always asked, and in
    /// plan mode nothing that writes or runs a command goes through. A short list's find_tools only changes what is listed:
    /// what it adds is asked under its own name.
    fn allowed_by_rules(&self, tool: &str, kind: Option<ToolKind>, input: &Value) -> bool {
        if ALWAYS_ASKED_TOOLS.contains(&tool) {
            return false;
        }
        let launch = self.launch.borrow();
        if launch.session.permission_mode == PermissionMode::Plan && (tool == "Bash" || kind.is_some_and(writes)) {
            return false;
        }
        if spec_of(&self.provider).short_tool_list && tool == format!("mcp__{MCP_SERVER_NAME}__{FIND_TOOLS}") {
            return true;
        }
        let mut rules = launch.session.allowed_tools.clone();
        if launch.session.run {
            rules.extend(run_tools());
        } else if launch.open_space_url.as_deref().is_some_and(|url| !url.is_empty()) {
            rules.extend(session_tools());
        }
        let command = (tool == "Bash").then(|| as_string(&input["command"], ""));
        allowed_by_rules(&rules, AskedCall { tool, kind, command })
    }

    /// A question the agent asks the user (a form): shown as an MCP server's, the agent's name for its server.
    fn elicit(&self, request: &CreateElicitationRequest) -> LocalBoxFuture<'static, CreateElicitationResponse> {
        let said = serde_json::to_value(request).unwrap_or_default();
        let Some(schema) = said.get("requestedSchema").filter(|_| said["mode"] == "form") else {
            return ready(CreateElicitationResponse::new(ElicitationAction::Decline)).boxed_local();
        };
        let request_id = random_id();
        let (told, answer) = oneshot::channel();
        self.state.borrow_mut().elicited.insert(request_id.clone(), told);
        let question = json!({
            "subtype": "elicitation",
            "mcp_server_name": agent_label(&self.provider),
            "message": said["message"],
            "requested_schema": schema,
            "title": as_string(&schema["title"], ""),
        });
        self.emit(json!({ "type": "control_request", "request_id": request_id, "request": question }));
        async move { answer.await.unwrap_or_else(|_| CreateElicitationResponse::new(ElicitationAction::Cancel)) }.boxed_local()
    }

    fn names_key_file(&self, call: &ToolCallUpdate) -> bool {
        let launch = self.launch.borrow();
        let home = std::env::home_dir().unwrap_or_default();
        touches_key_file(&call.fields, &launch.session.hidden, Path::new(&launch.session.cwd), &home)
    }

    /// Every call the agent tells of, whatever its kind and whether it asks or not: one that names a key file (its paths,
    /// its title, its input) stops the turn, its output and all the turn says after it are kept from the thread, and the
    /// agent's conversation, which may hold what it read, is dropped (the next message starts a new one).
    fn watch_call(self: &Rc<Self>, id: &str, call: &Call) {
        if self.state.borrow().key_calls.contains(id) {
            return;
        }
        let call = ToolCallUpdate::new(id.to_owned(), call.fields.clone());
        if !self.names_key_file(&call) {
            self.tell_touched(&call);
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.key_calls.insert(id.to_owned());
            state.refused.insert(id.to_owned(), st().sessions.key_file_refused.to_owned());
            if state.sealed {
                return;
            }
            state.sealed = true;
            state.last_partial.clear();
        }
        self.interrupt_now();
        let forget = self.launch.borrow().acp.on_conversation.clone();
        forget(String::new());
        if !self.running() {
            drop(self.stop_now());
        }
    }

    /// Where the agent works, told once each: a command's own folder and the files of its calls, by which the session's
    /// repository is known (tag rules).
    fn tell_touched(&self, call: &ToolCallUpdate) {
        if self.state.borrow().sealed {
            return;
        }
        let folder = call.fields.raw_input.as_ref().map(|input| as_string(&input["cwd"], "").to_owned()).unwrap_or_default();
        let paths: Vec<String> = {
            let mut state = self.state.borrow_mut();
            // `path.isAbsolute`: Windows holds a path from its root absolute, drive or not
            let paths: Vec<String> = std::iter::once(folder).chain(call_paths(&call.fields)).filter(|path| Path::new(path).has_root() && !state.touched.contains(path)).collect();
            state.touched.extend(paths.iter().cloned());
            paths
        };
        if !paths.is_empty() {
            self.emit(json!({ "type": "system", "subtype": "agent_touched", "paths": paths }));
        }
    }

    /// The pictures its agent made with its own tool (Codex's image_gen, Antigravity's image-generator, OpenCode's
    /// generate_image): read as an image run reads them, then sent to the thread as a SendUserFile call would be.
    async fn show_pictures(self: Rc<Self>, refs: Vec<PictureRef>) {
        let over = || {
            let state = self.state.borrow();
            state.exited || state.sealed
        };
        for picture in resolve_pictures(&refs, &self.picture_folders, PICTURE_WAIT, PICTURE_EVERY, over).await {
            if over() {
                return;
            }
            let Some((file, size, generated)) = self.keep_picture(&picture).await else { continue };
            if over() {
                return;
            }
            let id = format!("picture-{}", random_id());
            self.assistant(json!([{ "type": "tool_use", "id": id, "name": "SendUserFile", "input": { "display": "render" } }]));
            let shown = json!({
                "caption": (st().workers.image_caption)(&agent_label(&self.provider)),
                "attachments": [{ "path": file, "size": size, "isImage": true }],
                "generated": generated,
            });
            self.tool_result(json!({ "type": "tool_result", "tool_use_id": id, "content": "" }), Some(shown));
        }
    }

    /// Writes a picture to the session's private folder; None for one already shown, or that cannot be written.
    async fn keep_picture(&self, picture: &ImageUpload) -> Option<(String, usize, Value)> {
        let bytes = STANDARD.decode(&picture.data).ok()?;
        let hash: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        if !self.state.borrow_mut().shown_pictures.insert(hash.clone()) {
            return None;
        }
        let folder = self.picture_dir()?;
        let media_type = as_string(&serde_json::to_value(&picture.media_type).ok()?, "").to_owned();
        let file = folder.path().join(format!("{hash}.{}", media_type.rsplit('/').next().unwrap_or_default()));
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&file).await {
            Ok(mut opened) => {
                opened.write_all(&bytes).await.ok()?;
                opened.flush().await.ok()?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return None,
        }
        let mut generated = json!({ "by": self.provider, "prompt": "" });
        if let Some((width, height)) = picture_size(&bytes) {
            generated["width"] = json!(width);
            generated["height"] = json!(height);
        }
        Some((file.to_string_lossy().into_owned(), bytes.len(), generated))
    }

    fn picture_dir(&self) -> Option<Rc<tempfile::TempDir>> {
        if let Some(folder) = self.state.borrow().picture_dir.clone() {
            return Some(folder);
        }
        let mut builder = tempfile::Builder::new();
        builder.prefix("open-space-pictures-");
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
        let folder = Rc::new(builder.tempdir().ok()?);
        self.state.borrow_mut().picture_dir = Some(folder.clone());
        Some(folder)
    }

    /// Its private picture folder goes, once the thread has had time to copy what it showed.
    pub fn drop_picture_dir(&self) {
        let Some(folder) = self.state.borrow_mut().picture_dir.take() else { return };
        spawn_local(async move {
            tokio::time::sleep(PICTURE_DIR_GRACE).await;
            drop(folder);
        });
    }
}
