//! The JSON-RPC messages of MCP's Streamable HTTP transport: what a POST to the MCP address answers, and
//! the short list of an agent that sends every schema to its model.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, join_all};
use serde_json::{Value, json};
use shared::automation::triggers::MCP_SERVER_NAME;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, sleep_until, timeout_at};

use super::tools::{CATALOG, Offered, Shown, given, shown_to};
use super::{Caller, OpenSpaceApi, ToolCall, ToolGroup, ToolResult, calling_session, failure, on_agent, text};
use crate::agents::specs::agents::{FIND_TOOLS, spec_of};
use crate::base::json::{self, Json, as_array, as_json, as_string};
use crate::claude::process::run_tools;
use crate::i18n::st;

/// The protocol versions known; another asked for gets the newest.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
/// The largest request taken.
pub const MAX_MCP_BODY: usize = 256 * 1024;

/// How long find_tools waits for the agent to read its list again before it answers all the same.
const RELIST_WAIT: Duration = Duration::from_millis(2000);
/// And once that list is sent, before it answers: the agent still has to take it in (OpenCode swaps its tools once it has
/// read the whole answer), and nothing tells us when. An answer that arrives first gets a next step without the tools.
const RELIST_SETTLE: Duration = Duration::from_millis(500);

/// A JSON-RPC answer, and what the HTTP side does around it.
pub struct McpReply {
    pub status: u16,
    /// None: nothing to answer
    pub json: Option<Value>,
    /// sent first: the answer then goes as an event stream
    pub notification: Option<Value>,
    /// what the answer waits for, once the notification is sent
    pub ready: Option<LocalBoxFuture<'static, ()>>,
    /// to call once the answer is sent
    pub sent: Option<Box<dyn FnOnce()>>,
}

impl McpReply {
    fn new(status: u16, json: Option<Value>) -> Self {
        Self { status, json, notification: None, ready: None, sent: None }
    }
}

/// What a session on a short list added with find_tools, and the answers waiting for it to read its list again.
#[derive(Default)]
struct ShortList {
    added: HashSet<String>,
    waiting: Vec<oneshot::Sender<()>>,
}

/// A caller's short list as it stands: the tools it is given, and the names it has (those it is given of them are listed).
struct Short {
    session: String,
    given: Vec<Shown>,
    has: HashSet<String>,
}

pub struct McpServer {
    api: Rc<dyn OpenSpaceApi>,
    groups: Vec<Box<dyn ToolGroup>>,
    version: String,
    /// by session, kept in memory: after a restart the agent asks find_tools again
    short_lists: RefCell<HashMap<String, ShortList>>,
}

fn result(id: &Value, value: Value) -> McpReply {
    McpReply::new(200, Some(json!({ "jsonrpc": "2.0", "id": id, "result": value })))
}

fn error(id: Option<&Value>, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

impl McpServer {
    pub fn new(api: Rc<dyn OpenSpaceApi>, groups: Vec<Box<dyn ToolGroup>>, version: String) -> Self {
        Self { api, groups, version, short_lists: RefCell::default() }
    }

    pub fn api(&self) -> &dyn OpenSpaceApi {
        &*self.api
    }

    /// A POST to the MCP address: the JSON-RPC answer, or 202 when there is nothing to answer.
    pub async fn handle(&self, caller: &Caller, body: &str) -> McpReply {
        let Some(parsed) = json::parse(body) else { return McpReply::new(400, Some(error(None, -32700, "Parse error"))) };
        let Value::Array(batch) = parsed else { return self.answer(caller, &parsed).await.unwrap_or_else(|| McpReply::new(202, None)) };
        // a batch is answered at once, as JSON: the protocol's latest version has none
        let answers: Vec<Value> = join_all(batch.iter().map(|message| self.answer(caller, message))).await.into_iter().flatten().filter_map(|reply| reply.json).collect();
        if answers.is_empty() { McpReply::new(202, None) } else { McpReply::new(200, Some(Value::Array(answers))) }
    }

    /// One JSON-RPC message; None for a notification (nothing to answer).
    async fn answer(&self, caller: &Caller, message: &Value) -> Option<McpReply> {
        let request = message.as_object().filter(|message| message.get("jsonrpc").is_some_and(|version| version == "2.0"));
        let Some((request, method)) = request.and_then(|request| Some((request, request.get("method")?.as_str()?))) else {
            return Some(McpReply::new(200, Some(error(message.get("id"), -32600, "Invalid request"))));
        };
        let id = request.get("id")?;
        let params = as_json(&request.get("params").cloned().unwrap_or_default()).clone();
        let param = |key: &str| params.get(key).unwrap_or(&Value::Null);
        Some(match method {
            "initialize" => {
                let asked = as_string(param("protocolVersion"), "");
                let version = if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] };
                result(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": { "listChanged": self.short_list(caller).is_some() } },
                        "serverInfo": { "name": MCP_SERVER_NAME, "version": self.version },
                        "instructions": CATALOG.instructions,
                    }),
                )
            }
            "ping" => result(id, json!({})),
            "tools/list" => self.list_tools(caller, id),
            "tools/call" => {
                let name = as_string(param("name"), "");
                let args = as_json(param("arguments"));
                match (name == FIND_TOOLS).then(|| self.short_list(caller)).flatten() {
                    Some(short) => self.add_tools(&short, id, args),
                    None => result(id, self.call_tool(caller, name, args, false).await.unwrap_or_else(failure)),
                }
            }
            _ => McpReply::new(200, Some(error(Some(id), -32601, &format!("Method not found: {method}")))),
        })
    }

    /// Runs a tool the caller is given; `approved`: the user said yes to it.
    pub async fn call_tool(&self, caller: &Caller, name: &str, args: &Json, approved: bool) -> ToolResult {
        let unknown = || Ok(failure((st().triggers.mcp.unknown_tool)(name)));
        if !given(name, caller, &self.api.workers_available(), &self.api.image_workers(), self.offered(caller)) {
            return unknown();
        }
        let call = || ToolCall { server: self, api: self.api(), caller, name, args, approved };
        match self.groups.iter().find_map(|group| group.call(call())) {
            Some(answer) => answer.await,
            None => unknown(),
        }
    }

    fn offered(&self, caller: &Caller) -> Offered {
        let Caller::Session(id) = caller else { return Offered::default() };
        Offered { simulator: self.api.simulator_offered(id), mac: self.api.mac_apps_offered(id), memory: self.api.shared_notes(id).is_some() }
    }

    /// The caller's short list when it has one (AgentSpec.short_tool_list): else it is given the whole list.
    fn short_list(&self, caller: &Caller) -> Option<Short> {
        let session = calling_session(self.api(), caller)?;
        let provider = session.provider.as_deref().filter(|provider| !provider.is_empty())?;
        if !spec_of(provider).short_tool_list {
            return None;
        }
        // never the Mac's apps: that tool is always asked about, which an agent does not do
        let offered = Offered { mac: false, ..self.offered(caller) };
        let given = shown_to(caller, &self.api.workers_available(), true, &self.api.image_workers(), offered);
        // listed from the start: what every session uses, and what its trigger or pipeline allows
        let prefix = format!("mcp__{MCP_SERVER_NAME}__");
        let rules = run_tools().into_iter().chain(session.allowed_tools.unwrap_or_default());
        let mut has: HashSet<String> = rules.filter_map(|rule| rule.strip_prefix(&prefix).map(str::to_owned)).collect();
        has.extend(self.short_lists.borrow().get(&session.id).into_iter().flat_map(|list| list.added.iter().cloned()));
        Some(Short { session: session.id, given, has })
    }

    fn list_tools(&self, caller: &Caller, id: &Value) -> McpReply {
        let Some(short) = self.short_list(caller) else {
            let tools = shown_to(caller, &self.api.workers_available(), on_agent(self.api(), caller), &self.api.image_workers(), self.offered(caller));
            return result(id, json!({ "tools": tools }));
        };
        // those it has, and find_tools, which names the others
        let (mut shown, others): (Vec<Shown>, Vec<Shown>) = short.given.into_iter().partition(|tool| short.has.contains(&tool.name));
        let others: Vec<String> = others.into_iter().map(|tool| tool.name).collect();
        let find = &CATALOG.find_tools;
        shown.push(Shown {
            name: FIND_TOOLS.to_owned(),
            description: format!("{}{}.", find.description, others.join(", ")),
            input_schema: find.input_schema.clone(),
            annotations: find.annotations.clone(),
        });
        let mut reply = result(id, json!({ "tools": shown }));
        // only those already waiting: an answer made before a tool was added does not show it
        let waiting = self.short_lists.borrow_mut().get_mut(&short.session).map(|list| std::mem::take(&mut list.waiting)).unwrap_or_default();
        if !waiting.is_empty() {
            reply.sent = Some(Box::new(move || {
                for answer in waiting {
                    let _ = answer.send(());
                }
            }));
        }
        reply
    }

    /// find_tools: adds the tools named to the short list, only those the caller is given. When one is new, the agent is told
    /// its list changed and the answer waits until it has read it: else its next step comes without the tool.
    fn add_tools(&self, short: &Short, id: &Value, args: &Json) -> McpReply {
        let mut names: Vec<String> = Vec::new();
        for name in as_array(args.get("names").unwrap_or(&Value::Null)).iter().filter_map(Value::as_str) {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        }
        if names.is_empty() {
            return result(id, failure(st().triggers.mcp.no_tool_name));
        }
        let known = |name: &str| short.given.iter().any(|tool| tool.name == name);
        let (mut added, mut already, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
        for name in names {
            match (short.has.contains(&name), known(&name)) {
                (true, _) => already.push(name),
                (false, true) => added.push(name),
                (false, false) => unknown.push(name),
            }
        }
        let mut reply = result(id, text((st().triggers.mcp.tools_found)(&added, &already, &unknown)));
        if added.is_empty() {
            return reply;
        }
        let (list_read, read) = oneshot::channel();
        {
            let mut lists = self.short_lists.borrow_mut();
            let list = lists.entry(short.session.clone()).or_default();
            list.added.extend(added);
            list.waiting.push(list_read);
        }
        let late = Instant::now() + RELIST_WAIT;
        reply.notification = Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }));
        reply.ready = Some(
            async move {
                match timeout_at(late, read).await {
                    Ok(Ok(())) => sleep(RELIST_SETTLE).await,
                    // the list was never sent: only the wait ends it
                    Ok(Err(_)) => sleep_until(late).await,
                    Err(_) => {}
                }
            }
            .boxed_local(),
        );
        reply
    }
}
