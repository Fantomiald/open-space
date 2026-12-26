//! Translates what a `claude -p --output-format stream-json` process says into the events of the page, and everything else
//! its session is told of. `who` is "chef" (the main agent of the session) or the tool_use id of the Task/Agent call that
//! started a sub-agent (every message of that sub-agent carries it as parent_tool_use_id).
//!
//! Nothing is called back while a line is read: what it says comes out as a list of [`Output`], in the order to act on it,
//! so that acting on one may use the reader again. What the reader needs to ask is a [`Host`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;

use serde::Serialize;
use shared::accounts::agents::stored_options;
use shared::accounts::cache::cache_request;
use shared::accounts::providers::is_worker_cli;
use shared::accounts::usage::{add_tokens, cost_of, is_priced, model_key, total_tokens};
use shared::lists::activity::{act_detail, cut, is_subagent_handback};
use shared::lists::js;
use shared::types::{
    BackgroundKind, BackgroundTask, CacheRequest, GeneratedPicture, ImageType, ImageUpload, Num, OfficeEvent, PlanItem, PlanStatus, Quota, QuotaWindow, Record, SlashCommand,
    Tokens, ToolOutput, WorkerCli, WorkerOption,
};

use super::actions::tool_output;
use super::diffs::{DIFF_TOOLS, file_diff};
use super::inspect::quota_of;
use super::requests::{ElicitationRequest, ToolRequest, parse_elicitation, permission_cause};
use super::schedules::ScheduleChange;
use crate::base::config::resolve;
use crate::base::json::{self, Json, Value, as_array, as_json, as_number, as_string};
use crate::base::{now_ms, text};
use crate::i18n::st;
use crate::usage::record::{TRAIL_IDS, answer_usage};

/// The longest prompt suggestion kept: Claude Code predicts a short message, a field's worth at most.
const MAX_SUGGESTION: usize = 2000;
const SPENT_KEPT: usize = 500;
const SENT_MESSAGES_KEPT: usize = 200;
/// What starts a command the field runs in the session's folder without Claude nor any permission (shell mode): a
/// suggestion starting with it is dropped, as Tab would write it there and Enter run it.
const SHELL_PREFIX: char = '!';
/// The tools `claude --chrome` gives, on the user's own Chrome.
const CHROME_TOOLS: &str = "mcp__claude-in-chrome__";
/// The publishing tools of the claude-artifacts MCP server.
const ARTIFACT_MCP: [&str; 3] = ["mcp__claude-artifacts__publish_version", "mcp__claude-artifacts__publish_files", "mcp__claude-artifacts__edit_version"];
/// What a limit hit says when no rejecting rate limit event came before it.
const NO_LIMIT: LimitHit = LimitHit { resets_at: None, kind: LimitKind::Other };

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TurnResult {
    pub ok: bool,
    pub text: String,
    pub ms: f64,
    /// the model answered in it
    pub answered: bool,
    /// it failed because the account's sign-in was refused (expired, revoked)
    pub signed_out: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitInfo {
    pub model: String,
    pub commands: Vec<String>,
    /// where other Claude Code sessions reach this one ("/tmp/cc-socks/<pid>.sock"; their SendMessage calls write "uds:"
    /// before it)
    pub socket: String,
    /// the conversation Claude Code goes on with (a new one after /clear)
    pub conversation_id: String,
    pub version: String,
}

/// The tab a claude-in-chrome call worked on, as its result tells it, and the screenshot the call took there, if any.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChromeSight {
    pub url: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<ImageUpload>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    FiveHour,
    Weekly,
    Other,
}

/// A turn stopped by the usage limit: when the limit resets, in milliseconds (None when no rate limit event told it), and
/// which window ran out.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitHit {
    pub resets_at: Option<f64>,
    pub kind: LimitKind,
}

/// The Agent call that first started a sub-agent, and the sub-agent's type.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentLaunch {
    pub call: String,
    pub r#type: String,
    pub description: Option<String>,
}

/// One conversation's tokens by model, kept by its session across processes: `totals` as the last result's modelUsage said
/// them (None: resumed, nothing remembered), `counted` from the message_delta events since.
#[derive(Debug, Clone, PartialEq)]
pub struct Tally {
    pub totals: Option<Record<Tokens>>,
    pub counted: Record<Tokens>,
}

impl Tally {
    pub fn new(resumed: bool) -> Self {
        Self { totals: (!resumed).then(Record::default), counted: Record::default() }
    }
}

impl Default for Tally {
    /// A new conversation's.
    fn default() -> Self {
        Self::new(false)
    }
}

/// A file a SendUserFile call sent, its path as Claude Code checked it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SentPath {
    pub path: String,
    pub size: f64,
    pub image: bool,
}

/// What a SendUserFile call sent; `display`: how Claude asked them shown ('render', 'attach' or '').
#[derive(Debug, Clone, PartialEq)]
pub struct SentFiles {
    pub who: String,
    pub caption: String,
    pub files: Vec<SentPath>,
    pub display: String,
    pub generated: Option<GeneratedPicture>,
}

/// A page Claude published with its Artifact tool: its claude.ai address, the local HTML file it came from, and the local
/// files it loads by the path it names them with (its own files, and the assets uploaded to it as "_blob/<id>").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Artifact {
    pub url: String,
    pub path: String,
    pub title: String,
    pub files: Record<String>,
}

/// One thing a line of the stream says.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Output {
    /// for the thread
    Event(OfficeEvent),
    /// a file a tool call names
    File(String),
    /// a command a tool call runs
    Command(String),
    Init(InitInfo),
    Commands(Vec<SlashCommand>),
    /// the options an agent offers the session now (ACP configOptions)
    Options(Vec<WorkerOption>),
    Quota(Quota),
    /// what an answer cost in dollars, once per answer (sub-agents' too), and the model that gave it; `uncounted`: the model
    /// has no price and none was said, so the dollars miss it
    Spend {
        dollars: f64,
        model: String,
        uncounted: bool,
    },
    /// the tokens an agent says its turn used (input plus output), when it says them
    TurnTokens(f64),
    /// an answer of the session's own agent (sub-agents left out), once: the request it answered, for the prompt cache;
    /// `compacted` when a compaction came before it
    Answer {
        request: CacheRequest,
        compacted: bool,
    },
    /// Claude Code started compacting the conversation (it ends with a compact event)
    Compacting,
    Result(TurnResult),
    /// why Claude Code does not serve fast mode (None: it does), told at the start and at each turn's end
    FastMode(Option<String>),
    Request(ToolRequest),
    Elicitation(ElicitationRequest),
    /// Claude Code withdrew a request (it will not wait for the answer any more)
    Cancel(String),
    /// the text of a message still being written, so far (it then arrives whole as a `say` event)
    Partial {
        who: String,
        text: String,
    },
    Files(SentFiles),
    Artifact {
        who: String,
        artifact: Artifact,
    },
    /// how full the context is: `used` as of the session's own agent's last answer, `max` the model's window
    Context {
        used: Option<f64>,
        max: Option<f64>,
    },
    /// where Remote Control is at, once turned on (system/bridge_state: "ready", "connected", "failed"…)
    RemoteState(String),
    /// the commands running in the background now, sub-agents left out (they come as hire and leave events)
    Background(Vec<BackgroundTask>),
    /// a /loop wake-up or a cron job planned or cancelled
    Schedule(ScheduleChange),
    /// a claude-in-chrome call worked on a page of the user's own Chrome
    Chrome(ChromeSight),
    /// the next message Claude Code predicts the user will send, after a turn
    Suggestion(String),
    /// the turn stopped on the usage limit: told once per turn
    LimitHit(LimitHit),
}

/// What the reader asks its session while it reads. Each has the answer of a session that has nothing of the kind.
pub trait Host {
    /// The account's assistant messages hold no final counts (OpenRouter, DeepSeek): answers are counted once finished, at
    /// their message_delta, and at each result for what only its modelUsage tells.
    fn settles(&self) -> bool {
        false
    }
    /// Whether an MCP server's question can be put to the user: if not, it is refused, which Claude Code takes as a cancel.
    fn takes_elicitations(&self) -> bool {
        false
    }
    /// Stores a picture a Read call gave back and returns its name; None, the thread says the call gave nothing to show.
    fn save_image(&self, _image: &ImageUpload) -> Option<String> {
        None
    }
    /// The name of the session a SendMessage call goes to: its `to` is a name, or a socket address when answering one.
    fn peer_name(&self, _address: &str) -> Option<String> {
        None
    }
    /// How a sub-agent was launched, by its agentId: one woken up again may come from an earlier process of the conversation.
    fn agent_launch(&self, _agent_id: &str) -> Option<AgentLaunch> {
        None
    }
    fn now(&self) -> f64 {
        now_ms() as f64
    }
}

/// What a line gave: what to act on, in order, and the id of a control request that must be refused (unknown kind).
#[derive(Debug, Default)]
pub struct Handled {
    pub out: Vec<Output>,
    pub refuse: Option<String>,
}

#[derive(Default)]
pub struct Normalizer {
    /// the session's folder, where the Artifact tool's relative paths start
    cwd: Option<String>,
    tally: Rc<RefCell<Tally>>,
    /// tool call id -> who made it
    who_of_tool: HashMap<String, String>,
    reported: HashSet<String>,
    /// the answers whose cost was told
    spent: VecDeque<String>,
    /// the answer being streamed by each writer, as its message_start gave it (accounts that `settles`)
    streaming: HashMap<String, Value>,
    /// every sub-agent called, gone or not
    hired: HashSet<String>,
    /// the text being written, by who writes it
    writing: HashMap<String, String>,
    /// SendUserFile calls waiting for their result (what they sent comes with it), with how Claude asked them shown
    sending: HashMap<String, String>,
    /// Artifact calls publishing a page or uploading assets, waiting for their result (the address comes with it): their input
    publishing: HashMap<String, Value>,
    /// the same through the claude-artifacts MCP server, whose result is its JSON as text
    publishing_mcp: HashMap<String, Value>,
    /// the local files of each artifact so far, by its address: what a later publish of its page leaves out is kept there
    artifact_files: HashMap<String, Record<String>>,
    /// the tool of each call waiting for its result, which says what it gave back
    tool_of: HashMap<String, String>,
    /// Edit, MultiEdit and Write calls waiting for their result, which holds their diff: the tool, by call id
    editing: HashMap<String, String>,
    /// claude-in-chrome calls waiting for their result, which tells the page they worked on
    in_chrome: HashSet<String>,
    /// ScheduleWakeup, CronCreate and CronDelete calls waiting for their result, by tool call id
    scheduling: HashMap<String, ScheduleChange>,
    /// the Task call of each sub-agent, by the id Claude Code gives its task (agentId, in the call's result)
    agent_tasks: HashMap<String, String>,
    /// what each SendMessage call said, the oldest first: a sub-agent it wakes up again works on it
    sent_messages: VecDeque<(String, String)>,
    /// the Task call of each sub-agent woken up again, by the SendMessage call that woke it up
    revived: HashMap<String, String>,
    present: Vec<String>,
    /// the last rate limit event's reset time (ms) and window
    last_limit: Option<LimitHit>,
    /// the limit was already told for the turn under way
    limit_told: bool,
    /// the session's own agent's answers already told
    answered: VecDeque<String>,
    /// when the session's own agent was last given something to answer (a message, a tool result), until its next answer
    asked_at: Option<f64>,
    /// the session's own agent answered since the last result
    answered_in_turn: bool,
    /// a compaction happened since its last answer
    compacted: bool,
    /// Claude refused the account's sign-in in the turn under way
    sign_in_refused: bool,
}

/// The line being read: who to ask, and what it has said so far.
struct Line<'a> {
    host: &'a dyn Host,
    out: Vec<Output>,
}

impl Line<'_> {
    fn emit(&mut self, event: OfficeEvent) {
        self.out.push(Output::Event(event));
    }
}

impl Normalizer {
    pub fn new(cwd: Option<String>, tally: Rc<RefCell<Tally>>) -> Self {
        Self { cwd, tally, ..Self::default() }
    }

    /// Sub-agents currently working (called, not yet gone), in the order they came.
    pub fn present(&self) -> &[String] {
        &self.present
    }

    /// A message of the user's went to Claude Code now: the next answer's request is taken to start here.
    pub fn prompted(&mut self, host: &dyn Host) {
        self.asked_at = Some(host.now());
    }

    /// Handles one line of the stream.
    pub fn handle(&mut self, host: &dyn Host, message: &Value) -> Handled {
        let mut line = Line { host, out: vec![] };
        let mut refuse = None;
        match as_string(&message["type"], "") {
            "system" => self.system(&mut line, message),
            "assistant" => self.assistant(&mut line, message),
            "user" => self.user(&mut line, message),
            "stream_event" => self.partial(&mut line, message),
            "result" => self.result(&mut line, message),
            "rate_limit_event" => self.rate_limit(&mut line, &message["rate_limit_info"]),
            "agent_usage" => agent_usage(&mut line, message),
            "prompt_suggestion" => {
                let suggestion = js::trim(as_string(&message["suggestion"], ""));
                if !suggestion.is_empty() && !suggestion.starts_with(SHELL_PREFIX) {
                    line.out.push(Output::Suggestion(js::head(suggestion, MAX_SUGGESTION)));
                }
            }
            "control_request" => refuse = self.control_request(&mut line, message),
            "control_cancel_request" => line.out.push(Output::Cancel(string(&message["request_id"]))),
            _ => {}
        }
        Handled { out: line.out, refuse: refuse.filter(|id| !id.is_empty()) }
    }

    /// The id of a request that must be refused, its kind being unknown here.
    fn control_request(&mut self, line: &mut Line, message: &Value) -> Option<String> {
        let request_id = string(&message["request_id"]);
        let request = &message["request"];
        if request["subtype"] == "elicitation" && line.host.takes_elicitations() {
            line.out.push(Output::Elicitation(parse_elicitation(&request_id, request)));
            return None;
        }
        if request["subtype"] != "can_use_tool" {
            return Some(request_id);
        }
        let call = as_string(&request["tool_use_id"], "");
        line.out.push(Output::Request(ToolRequest {
            request_id,
            who: self.who_of_tool.get(call).map_or("chef", String::as_str).to_owned(),
            tool: string(&request["tool_name"]),
            input: as_json(&request["input"]).clone(),
            suggestions: as_array(&request["permission_suggestions"]).iter().filter(|suggestion| suggestion["type"] == "addRules").cloned().collect(),
            cause: Some(permission_cause(request)),
            call_id: (!call.is_empty()).then(|| call.to_owned()),
        }));
        None
    }

    /// A turn's end.
    fn result(&mut self, line: &mut Line, message: &Value) {
        // a turn started by another session's message: Claude Code only says so here, at its end
        let origin = &message["origin"];
        // one of this session's sub-agents writes like another session (signed with its type, "general-purpose"), with its
        // task's id as senderTaskId (transcripts of 2.1.302): its hand-back repeats its report, its other messages (how far
        // it got) are marked as its own
        let body = as_string(&origin["body"], "");
        let sender = as_string(&origin["senderTaskId"], "");
        if origin["kind"] == "peer" && !js::trim(body).is_empty() && !is_subagent_handback(body) {
            let from = as_string(&origin["name"], "");
            line.emit(OfficeEvent::Peer {
                from: if from.is_empty() { st().normalizer.peer_unknown } else { from }.to_owned(),
                text: js::head(body, 20000),
                subagent: (!sender.is_empty()).then(|| self.agent_tasks.get(sender).map_or(sender, String::as_str).to_owned()),
            });
        }
        // the window of the model that answered (Claude Code tells it per model at a turn's end)
        let model_usage = as_json(&message["modelUsage"]);
        let window = model_usage.values().map(|usage| as_number(&usage["contextWindow"], 0.0)).filter(|window| *window != 0.0).reduce(f64::max);
        if let Some(max) = window {
            line.out.push(Output::Context { used: None, max: Some(max) });
        }
        // `limit`: an ACP agent at its own quota, whatever its words
        let failed = truthy(&message["is_error"]);
        if failed && (is_limit_text(as_string(&message["result"], "")) || message["limit"] == true) {
            self.tell_limit(line);
        }
        self.limit_told = false;
        let signed_out = failed && (std::mem::take(&mut self.sign_in_refused) || message["api_error_status"] == 401);
        self.sign_in_refused = false;
        let answered = self.answered_in_turn;
        // what was given to answer was answered (or was a command with no request): a turn Claude Code starts next is its
        // own. After an answer, what is still asked was sent once the turn's last answer: it keeps its time.
        if !self.answered_in_turn {
            self.asked_at = None;
        }
        self.answered_in_turn = false;
        tell_fast_mode(line, message);
        // before the turn is told over, so that its cost is whole
        self.settle(line, model_usage);
        line.out.push(Output::Result(TurnResult {
            ok: !failed && message["subtype"] == "success",
            text: string(&message["result"]),
            ms: as_number(&message["duration_ms"], 0.0),
            answered,
            signed_out,
        }));
    }

    fn rate_limit(&mut self, line: &mut Line, info: &Value) {
        let resets_at = as_number(&info["resetsAt"], 0.0);
        self.last_limit = (info["status"] == "rejected").then(|| LimitHit {
            resets_at: (resets_at != 0.0).then_some(if resets_at < 1e12 { resets_at * 1000.0 } else { resets_at }),
            kind: limit_kind(as_string(&info["rateLimitType"], "")),
        });
        let windows = as_json(&info["unifiedWindows"])
            .iter()
            .map(|(name, window)| {
                let resets_at = as_number(&window["resetsAt"], 0.0);
                QuotaWindow { name: name.clone(), utilization: Num(as_number(&window["utilization"], 0.0)), resets_at: (resets_at != 0.0).then_some(Num(resets_at)) }
            })
            .collect();
        if let Some(quota) = quota_of(windows) {
            line.out.push(Output::Quota(quota));
        }
    }

    /// A chunk of a message being written (--include-partial-messages): only text is passed on, thinking is not shown.
    fn partial(&mut self, line: &mut Line, message: &Value) {
        let who = who_of(message);
        let event = &message["event"];
        self.streamed(line, who, event);
        if event["type"] == "content_block_start" {
            self.writing.remove(who);
        }
        let delta = &event["delta"];
        if event["type"] != "content_block_delta" || delta["type"] != "text_delta" {
            return;
        }
        let written = self.writing.entry(who.to_owned()).or_default();
        written.push_str(as_string(&delta["text"], ""));
        line.out.push(Output::Partial { who: who.to_owned(), text: written.clone() });
    }

    /// message_start names the answer being written, message_delta says what it used.
    fn streamed(&mut self, line: &mut Line, who: &str, event: &Value) {
        if !line.host.settles() {
            return;
        }
        if event["type"] == "message_start" {
            self.streaming.insert(who.to_owned(), event["message"].clone());
        }
        let Some(answer) = self.streaming.get(who) else { return };
        let id = as_string(&answer["id"], "");
        if event["type"] != "message_delta" || id.is_empty() || self.spent.iter().any(|told| told == id) {
            return;
        }
        let id = id.to_owned();
        let mut usage = as_json(&answer["usage"]).clone();
        usage.extend(as_json(&event["usage"]).iter().filter(|(_, value)| !value.is_null()).map(|(key, value)| (key.clone(), value.clone())));
        // a split of zeros (message_start's) would hide the cache writes message_delta counts
        let split = &usage.get("cache_creation").unwrap_or(&Value::Null);
        if as_number(&split["ephemeral_5m_input_tokens"], 0.0) + as_number(&split["ephemeral_1h_input_tokens"], 0.0) <= 0.0 {
            usage.shift_remove("cache_creation");
        }
        let model = string(&answer["model"]);
        let usage = Value::Object(usage);
        let (tokens, _) = answer_usage(&usage);
        self.mark_spent(id);
        {
            let counted = &mut self.tally.borrow_mut().counted;
            let sum = add_tokens(counted.get(&model).unwrap_or(&Tokens::default()), &tokens);
            counted.insert(model.clone(), sum);
        }
        // with a key of the user's own at the provider, `cost` is only OpenRouter's fee
        let said = if usage["is_byok"] == true { None } else { usage["cost"].as_f64() };
        charge(line, &model, &tokens, said);
    }

    /// A result's modelUsage has all the conversation used since it started, sub-agents included (their answers get no
    /// message_delta): for an account that `settles`, what it adds since the last one and was not counted is counted now.
    fn settle(&mut self, line: &mut Line, model_usage: &Json) {
        if model_usage.is_empty() {
            return;
        }
        let now: Vec<(String, Tokens)> = model_usage.iter().map(|(model, used)| (model.clone(), model_tokens(used))).collect();
        let (before, counted) = {
            let mut tally = self.tally.borrow_mut();
            let counted = std::mem::take(&mut tally.counted);
            let before = tally.totals.clone();
            let totals = tally.totals.get_or_insert_default();
            for (model, tokens) in &now {
                totals.insert(model.clone(), tokens.clone());
            }
            (before, counted)
        };
        // resumed with nothing remembered: the old turns cannot be told apart, so none of it is counted
        let Some(before) = before.filter(|_| line.host.settles()) else { return };
        let mut left: Vec<(String, Tokens)> = now
            .into_iter()
            .map(|(model, tokens)| {
                let since = tokens_since(tokens, before.get(&model).cloned().unwrap_or_default());
                (model, since)
            })
            .collect();
        for (model, tokens) in counted.iter() {
            take_off(&mut left, model, tokens.clone());
        }
        for (model, tokens) in left {
            if total_tokens(&tokens) != 0.0 {
                charge(line, without_context(&model), &tokens, None);
            }
        }
    }

    fn mark_spent(&mut self, id: String) {
        self.spent.push_back(id);
        if self.spent.len() > SPENT_KEPT {
            self.spent.pop_front();
        }
    }

    fn system(&mut self, line: &mut Line, message: &Value) {
        match as_string(&message["subtype"], "") {
            "init" => {
                let model = string(&message["model"]);
                line.out.push(Output::Init(InitInfo {
                    model: model.clone(),
                    commands: as_array(&message["slash_commands"]).iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    socket: string(&message["messaging_socket_path"]),
                    conversation_id: string(&message["session_id"]),
                    version: string(&message["claude_code_version"]),
                }));
                tell_fast_mode(line, message);
                line.emit(OfficeEvent::Init { model });
            }
            "status" if message["status"] == "compacting" => line.out.push(Output::Compacting),
            "compact_boundary" => {
                let metadata = &message["compact_metadata"];
                let after = as_number(&metadata["post_tokens"], 0.0);
                line.emit(OfficeEvent::Compact { auto: metadata["trigger"] == "auto", before: Num(as_number(&metadata["pre_tokens"], 0.0)), after: Num(after), idle: false });
                self.compacted = true;
                if after != 0.0 {
                    line.out.push(Output::Context { used: Some(after), max: None });
                }
            }
            "bridge_state" => line.out.push(Output::RemoteState(string(&message["state"]))),
            // the whole list each time (fixtures/bash-background.jsonl, 2.1.304)
            "background_tasks_changed" => {
                let tasks = as_array(&message["tasks"])
                    .iter()
                    .filter(|task| !as_string(&task["task_id"], "").is_empty() && !as_string(&task["task_type"], "").contains("agent"))
                    .map(background_task)
                    .collect();
                line.out.push(Output::Background(tasks));
            }
            "agent_touched" => line.out.extend(as_array(&message["paths"]).iter().map(|path| Output::File(string(path)))),
            "options_changed" => line.out.push(Output::Options(stored_options(&message["options"]))),
            "commands_changed" => {
                let filled = |text: String| (!text.is_empty()).then_some(text);
                let commands = as_array(&message["commands"])
                    .iter()
                    .filter(|command| !as_string(&command["name"], "").is_empty())
                    .map(|command| SlashCommand {
                        name: string(&command["name"]),
                        description: filled(cut(as_string(&command["description"], ""), 200)),
                        argument_hint: filled(string(&command["argumentHint"])),
                        aliases: None,
                    })
                    .collect();
                line.out.push(Output::Commands(commands));
            }
            "task_started" => self.revive(line, message),
            // a workflow's agents: Claude Code streams none of their messages, only how each one stands, all of them in each
            // progress (fixtures/workflow.jsonl, 2.1.322; a big workflow's rows lose their agentId and previews)
            "task_progress" => {
                let call = as_string(&message["tool_use_id"], "");
                for row in as_array(&message["workflow_progress"]) {
                    let index = as_number(&row["index"], 0.0);
                    if row["type"] == "workflow_agent" && !call.is_empty() && index != 0.0 {
                        self.workflow_agent(line, &format!("{call}:{}", text::number(index)), as_string(&message["summary"], ""), row);
                    }
                }
            }
            "task_notification" => self.task_ended(line, message),
            _ => {}
        }
    }

    /// A sub-agent woken up again by a SendMessage call, after its end or after the process that launched it stopped: its
    /// messages carry the id of the Agent call that first started it, its end the id of the SendMessage call
    /// (fixtures/subagent-revived.jsonl, 2.1.303).
    fn revive(&mut self, line: &mut Line, message: &Value) {
        let via = as_string(&message["tool_use_id"], "");
        if message["task_type"] != "local_agent" {
            return;
        }
        let Some(prompt) = self.sent_messages.iter().find(|(id, _)| id == via).map(|(_, said)| said.clone()) else { return };
        let agent = as_string(&message["task_id"], "");
        let launch = line.host.agent_launch(agent);
        let call = self.agent_tasks.get(agent).cloned().or_else(|| launch.as_ref().map(|launch| launch.call.clone()));
        let Some(call) = call.filter(|call| !call.is_empty() && !self.present.contains(call)) else { return };
        self.revived.insert(via.to_owned(), call.clone());
        self.agent_tasks.insert(agent.to_owned(), call.clone());
        let kind = launch.map(|launch| launch.r#type).unwrap_or_default();
        self.hire(line, &call, &kind, as_string(&message["description"], ""), &prompt, None);
    }

    /// The end of a task, sub-agents included (in the background or not, it comes before the Task call's result). The report
    /// is in handback_report when the sub-agent handed it back; the summary then only says so.
    fn task_ended(&mut self, line: &mut Line, message: &Value) {
        let raw = as_string(&message["tool_use_id"], "");
        let id = self.revived.get(raw).map_or(raw, String::as_str).to_owned();
        if id.is_empty() || !truthy(&message["status"]) {
            return;
        }
        let done = message["status"] == "completed";
        // a workflow's end: the agents it still listed as working will not say more (stopped, or it failed)
        let prefix = format!("{raw}:");
        let agents: Vec<String> = self.present.iter().filter(|each| each.starts_with(&prefix)).cloned().collect();
        for agent in agents {
            self.leave(line, &agent, done, &Value::Null);
        }
        let report = as_string(&message["handback_report"]["text"], "");
        let report = if report.is_empty() { as_string(&message["summary"], "") } else { report };
        if self.present.contains(&id) {
            self.report(line, &id, report);
        }
        self.leave(line, &id, done, &message["usage"]);
    }

    /// A sub-agent's report, told once; an empty one is not.
    fn report(&mut self, line: &mut Line, who: &str, report: &str) {
        if !js::trim(report).is_empty() && self.reported.insert(who.to_owned()) {
            line.emit(OfficeEvent::Report { who: who.to_owned(), text: js::head(report, 20000), provider: None });
        }
    }

    fn hire(&mut self, line: &mut Line, id: &str, kind: &str, task: &str, prompt: &str, workflow: Option<&str>) {
        if !self.present.iter().any(|each| each == id) {
            self.present.push(id.to_owned());
        }
        self.hired.insert(id.to_owned());
        let title = cut(if task.is_empty() { kind } else { task }, 48);
        line.emit(OfficeEvent::Hire {
            id: id.to_owned(),
            r#type: kind.to_owned(),
            name: title.clone(),
            task: title,
            prompt: cut(prompt, 2000),
            workflow: workflow.map(|workflow| cut(workflow, 90)),
            worker: None,
        });
    }

    /// One agent of a workflow, as its row stands: hired when first listed, gone once done or failed, with its result.
    fn workflow_agent(&mut self, line: &mut Line, id: &str, workflow: &str, row: &Value) {
        // ponytail: an agent the workflow runs again after a failure (same index) stays failed; re-hire it if retries show up
        if !self.hired.contains(id) {
            self.hire(line, id, as_string(&row["agentType"], ""), as_string(&row["label"], ""), as_string(&row["promptPreview"], ""), Some(workflow));
        }
        if (row["state"] != "done" && row["state"] != "error") || !self.present.iter().any(|each| each == id) {
            return;
        }
        let report = as_string(&row["resultPreview"], "");
        self.report(line, id, if report.is_empty() { as_string(&row["error"], "") } else { report });
        let usage = serde_json::json!({ "total_tokens": row["tokens"], "tool_uses": row["toolCalls"], "duration_ms": row["durationMs"] });
        self.leave(line, id, row["state"] == "done", &usage);
    }

    /// Claude Code repeats an answer's usage on each of its blocks: it is counted once, by the answer's id.
    fn spend(&mut self, line: &mut Line, answer: &Value) {
        let id = as_string(&answer["id"], "");
        if line.host.settles() || id.is_empty() || as_json(&answer["usage"]).is_empty() || self.spent.iter().any(|told| told == id) {
            return;
        }
        self.mark_spent(id.to_owned());
        charge(line, as_string(&answer["model"], ""), &answer_usage(&answer["usage"]).0, None);
    }

    /// An answer of the session's own agent, told once by its id: its request was sent at the last input before it (a
    /// message, a tool result), else when the answer came (a turn Claude Code started by itself).
    fn answer(&mut self, line: &mut Line, answer: &Value) {
        let id = as_string(&answer["id"], "");
        let model = as_string(&answer["model"], "");
        if id.is_empty() || model.is_empty() || model == "<synthetic>" || as_json(&answer["usage"]).is_empty() || self.answered.iter().any(|told| told == id) {
            return;
        }
        self.answered.push_back(id.to_owned());
        if self.answered.len() > TRAIL_IDS {
            self.answered.pop_front();
        }
        self.answered_in_turn = true;
        let at = self.asked_at.take().unwrap_or_else(|| line.host.now());
        let (tokens, fast) = answer_usage(&answer["usage"]);
        line.out.push(Output::Answer { request: cache_request(model, &tokens, at, fast), compacted: std::mem::take(&mut self.compacted) });
    }

    fn leave(&mut self, line: &mut Line, id: &str, ok: bool, usage: &Value) {
        let Some(at) = self.present.iter().position(|each| each == id) else { return };
        self.present.remove(at);
        self.writing.remove(id);
        let count = |key: &str| Num(as_number(&usage[key], 0.0));
        line.emit(OfficeEvent::Leave { who: id.to_owned(), ok, tokens: count("total_tokens"), tools: count("tool_uses"), ms: count("duration_ms"), failure: None });
    }

    /// Tells the turn stopped on the usage limit, once per turn.
    fn tell_limit(&mut self, line: &mut Line) {
        if !self.limit_told {
            self.limit_told = true;
            line.out.push(Output::LimitHit(self.last_limit.take().unwrap_or(NO_LIMIT)));
        }
    }

    fn assistant(&mut self, line: &mut Line, message: &Value) {
        let who = who_of(message);
        let answer = &message["message"];
        if who == "chef" && message["error"] == "rate_limit" && is_limit_text(&text_of(&answer["content"])) {
            self.tell_limit(line);
        }
        if who == "chef" && message["error"] == "authentication_failed" {
            self.sign_in_refused = true;
        }
        self.spend(line, answer);
        // what this answer was given to read is the context as it stands (cache included); a sub-agent has its own
        if who == "chef" {
            self.answer(line, answer);
            let used: f64 =
                ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"].iter().map(|key| as_number(&answer["usage"][*key], 0.0)).sum();
            if used != 0.0 {
                line.out.push(Output::Context { used: Some(used), max: None });
            }
        }
        for block in as_array(&answer["content"]) {
            match as_string(&block["type"], "") {
                "thinking" => line.emit(OfficeEvent::Think { who: who.to_owned() }),
                "text" if !js::trim(as_string(&block["text"], "")).is_empty() => {
                    line.emit(OfficeEvent::Say { who: who.to_owned(), text: string(&block["text"]), provider: None, renamed: None, relay: None });
                }
                "tool_use" => self.tool_use(line, who, block),
                _ => {}
            }
        }
    }

    fn tool_use(&mut self, line: &mut Line, who: &str, block: &Value) {
        let id = as_string(&block["id"], "");
        let name = as_string(&block["name"], "");
        let input = &block["input"];
        // how a sub-agent hands its report back: the report itself comes with its end
        if name == "SubagentHandback" {
            return;
        }
        let file = as_string(&input["file_path"], "");
        let file = if file.is_empty() { as_string(&input["notebook_path"], "") } else { file };
        if !file.is_empty() {
            line.out.push(Output::File(file.to_owned()));
        }
        if name == "Bash" {
            line.out.push(Output::Command(string(&input["command"])));
        }
        let key = || id.to_owned();
        self.who_of_tool.insert(key(), who.to_owned());
        self.tool_of.insert(key(), name.to_owned());
        // the files are shown with the call's result, no action line
        if name == "SendUserFile" {
            self.sending.insert(key(), string(&input["display"]));
            return;
        }
        if who == "chef"
            && let Some(schedule) = schedule_of(name, input)
        {
            self.scheduling.insert(key(), schedule);
        }
        // a page or an asset upload, not a read, list or delete
        let publishes = input["action"].is_null() || input["action"] == "publish";
        if name == "Artifact" && publishes && (truthy(&input["file_path"]) || truthy(&input["file_paths"])) {
            self.publishing.insert(key(), input.clone());
        }
        if ARTIFACT_MCP.contains(&name) {
            self.publishing_mcp.insert(key(), input.clone());
        }
        if DIFF_TOOLS.contains(&name) {
            self.editing.insert(key(), name.to_owned());
        }
        if name.starts_with(CHROME_TOOLS) {
            self.in_chrome.insert(key());
        }
        let act = |detail: String| OfficeEvent::Act { who: who.to_owned(), id: id.to_owned(), tool: name.to_owned(), detail };
        match name {
            "Agent" | "Task" => {
                self.hire(line, id, as_string(&input["subagent_type"], ""), as_string(&input["description"], ""), as_string(&input["prompt"], ""), None);
            }
            "TodoWrite" if who == "chef" => {
                let items = as_array(&input["todos"])
                    .iter()
                    .map(|todo| {
                        let text = if todo["content"].is_null() { &todo["activeForm"] } else { &todo["content"] };
                        let status = match as_string(&todo["status"], "") {
                            "completed" => PlanStatus::Completed,
                            "in_progress" => PlanStatus::InProgress,
                            _ => PlanStatus::Pending,
                        };
                        PlanItem { text: cut(as_string(text, ""), 90), status }
                    })
                    .collect();
                line.emit(OfficeEvent::Plan { items });
            }
            "SendMessage" => {
                let to = as_string(&input["to"], "");
                let recipient = line.host.peer_name(to).unwrap_or_else(|| to.to_owned());
                let recipient = if recipient.is_empty() { st().normalizer.recipient_unknown } else { &recipient };
                self.sent(id, as_string(&input["message"], ""));
                let summary = as_string(&input["summary"], "");
                let about = if summary.is_empty() { as_string(&input["message"], "") } else { summary };
                line.emit(act(cut(&(st().normalizer.sent_to)(recipient, about), 160)));
            }
            _ => line.emit(act(act_detail(name, input, st().normalizer.search_in))),
        }
    }

    fn sent(&mut self, id: &str, message: &str) {
        match self.sent_messages.iter_mut().find(|(own, _)| own == id) {
            Some((_, said)) => message.clone_into(said),
            None => self.sent_messages.push_back((id.to_owned(), message.to_owned())),
        }
        if self.sent_messages.len() > SENT_MESSAGES_KEPT {
            self.sent_messages.pop_front();
        }
    }

    fn user(&mut self, line: &mut Line, message: &Value) {
        let content = as_array(&message["message"]["content"]);
        let results = || content.iter().filter(|block| block["type"] == "tool_result");
        // a tool result for the session's own agent: its next request is sent now
        if !truthy(&message["parent_tool_use_id"]) && results().next().is_some() {
            self.asked_at = Some(line.host.now());
        }
        for block in results() {
            self.tool_result(line, message, block);
        }
    }

    fn tool_result(&mut self, line: &mut Line, message: &Value, block: &Value) {
        let id = as_string(&block["tool_use_id"], "");
        let Some(who) = self.who_of_tool.remove(id) else { return };
        let tool = self.tool_of.remove(id).unwrap_or_default();
        let result = &message["tool_use_result"];
        let failed = truthy(&block["is_error"]);
        if let Some(display) = self.sending.remove(id) {
            let files: Vec<SentPath> = as_array(&result["attachments"])
                .iter()
                .filter(|file| !as_string(&file["path"], "").is_empty() && file["pathValidated"] != false)
                .map(|file| SentPath { path: string(&file["path"]), size: as_number(&file["size"], 0.0), image: file["isImage"] == true })
                .collect();
            if !files.is_empty() {
                line.out.push(Output::Files(SentFiles { who, caption: string(&result["caption"]), files, display, generated: generated_of(&result["generated"]) }));
            }
            return;
        }
        if let Some(schedule) = self.scheduling.remove(id)
            && !failed
        {
            line.out.push(Output::Schedule(schedule));
        }
        if let Some(input) = self.publishing_mcp.remove(id)
            && !failed
        {
            published_mcp(line, &who, &input, &text_of(&block["content"]));
        }
        if let Some(input) = self.publishing.remove(id)
            && !failed
        {
            self.published(line, &who, &input, result);
        }
        if let Some(edited) = self.editing.remove(id)
            && !failed
            && let Some(diff) = file_diff(&edited, result, self.cwd.as_deref())
        {
            line.emit(OfficeEvent::Diff { who: who.clone(), id: id.to_owned(), diff });
        }
        if self.in_chrome.remove(id)
            && let Some(sight) = chrome_sight(&block["content"])
        {
            line.out.push(Output::Chrome(sight));
        }
        if self.present.iter().any(|each| each == id) {
            // a sub-agent's report comes back to the main agent as the tool result of the Task call
            let agent = as_string(&result["agentId"], "");
            if !agent.is_empty() {
                self.agent_tasks.insert(agent.to_owned(), id.to_owned());
            }
            // except for one sent to the background (or elsewhere): that result is a placeholder, and the sub-agent goes on
            // working until its task_notification
            if result["status"] == "async_launched" || result["status"] == "remote_launched" {
                self.who_of_tool.insert(id.to_owned(), who);
                self.tool_of.insert(id.to_owned(), tool);
                return;
            }
            let report = as_string(&result["handbackReport"]["text"], "");
            if report.is_empty() {
                self.report(line, id, &text_of(&block["content"]));
            } else {
                self.report(line, id, report);
            }
            let usage = if as_json(&result["usage"]).is_empty() {
                serde_json::json!({ "total_tokens": result["totalTokens"], "tool_uses": result["totalToolUseCount"], "duration_ms": result["totalDurationMs"] })
            } else {
                result["usage"].clone()
            };
            self.leave(line, id, !failed && result["status"] != "failed", &usage);
            return;
        }
        // the result of a Task call whose sub-agent already left with its task_notification
        if self.hired.contains(id) {
            return;
        }
        let picture = if tool == "Read" { picture_of(&block["content"]).and_then(|picture| line.host.save_image(&picture)) } else { None };
        let output = match picture {
            Some(name) => Some(ToolOutput { lines: vec![], total: Num(0.0), read: false, image: Some(name), end: None, tests: None }),
            None => tool_output(&tool, &block["content"], result),
        };
        let quiet = block["quiet"] == true && output.is_none();
        line.emit(OfficeEvent::ActDone { who, id: id.to_owned(), ok: !failed, output, quiet });
        let refusal = as_array(&message["tool_result_meta"]).iter().find(|meta| meta["id"] == id);
        if refusal.is_some_and(|refusal| refusal["refused_by"] == "rule") {
            line.emit(OfficeEvent::Note { text: (st().normalizer.refused_by_rule)(&tool) });
        }
    }

    /// Checked with the transcripts of 2.1.302: a page's result is { url, path, title, artifact_id, updated, … }; an upload's
    /// is { written: { url }, asset_upload: { url: "/_blob/<id>", … } } for one file,
    /// { …, asset_uploads: { results: [{ file_path, url }] } } for several.
    fn published(&mut self, line: &mut Line, who: &str, input: &Value, result: &Value) {
        if input["asset"] == true {
            let url = as_string(&result["written"]["url"], "");
            let url = if url.is_empty() { as_string(&input["url"], "") } else { url };
            let files = self.artifact_files.entry(url.to_owned()).or_default();
            let mut keep = |url: &str, file: &str| {
                if !url.is_empty() && !file.is_empty() {
                    files.insert(url.strip_prefix('/').unwrap_or(url).to_owned(), file.to_owned());
                }
            };
            keep(as_string(&result["asset_upload"]["url"], ""), as_string(&input["file_path"], ""));
            for upload in as_array(&result["asset_uploads"]["results"]) {
                keep(as_string(&upload["url"], ""), as_string(&upload["file_path"], ""));
            }
            return;
        }
        let url = as_string(&result["url"], "");
        let file = as_string(&result["path"], "");
        if !is_artifact_url(url) || !is_page(file) {
            return;
        }
        let files = self.artifact_files.entry(url.to_owned()).or_default();
        let cwd = self.cwd.as_deref().unwrap_or_default();
        let root = resolve(&Path::new(cwd).join(as_string(&input["root"], "")).to_string_lossy());
        // `files`: a list of paths published as they are, or a map from the published path to a source (another artifact's
        // file is left out)
        let listed: Vec<(&str, Value)> = match &input["files"] {
            Value::Array(entries) => entries
                .iter()
                .map(|entry| {
                    let path = as_string(&entry["path"], "");
                    let path = if path.is_empty() { as_string(entry, "") } else { path };
                    (path, Value::from(path))
                })
                .collect(),
            map => as_json(map).iter().map(|(published, source)| (published.as_str(), source.clone())).collect(),
        };
        for (published, source) in listed {
            let from = source.as_str().unwrap_or_else(|| as_string(&source["from"], ""));
            if source.is_null() {
                files.remove(published);
            } else if !published.is_empty() && !from.is_empty() {
                let name = published.strip_prefix("./").or_else(|| published.strip_prefix('/')).unwrap_or(published);
                files.insert(name.to_owned(), resolve(&root.join(from).to_string_lossy()).to_string_lossy().into_owned());
            }
        }
        let artifact = Artifact { url: url.to_owned(), path: file.to_owned(), title: js::head(as_string(&result["title"], ""), 200), files: files.clone() };
        line.out.push(Output::Artifact { who: who.to_owned(), artifact });
    }
}

/// A page published through the MCP server: its address and title; Open Space keeps a copy only of a page published from a
/// file.
fn published_mcp(line: &mut Line, who: &str, input: &Value, result: &str) {
    let Some(result) = json::parse(result) else { return };
    let url = as_string(&result["url"], "");
    if !is_artifact_url(url) {
        return;
    }
    let page = as_array(&input["files"]).iter().find(|file| file["as"] == "index.html");
    let file = page.map_or("", |page| as_string(&page["path"], ""));
    // path.isAbsolute: on Windows a path from the root of the current drive is one too
    let path = if Path::new(file).has_root() && is_page(file) { file } else { "" };
    let artifact = Artifact { url: url.to_owned(), path: path.to_owned(), title: js::head(as_string(&result["title"], ""), 200), files: Record::default() };
    line.out.push(Output::Artifact { who: who.to_owned(), artifact });
}

/// A page of claude.ai's artifacts, the only address an artifact card links to.
fn is_artifact_url(url: &str) -> bool {
    let Some(path) = url.strip_prefix("https://claude.ai/") else { return false };
    let path = path.strip_prefix("code/").unwrap_or(path);
    path.strip_prefix("artifact/").is_some_and(|id| js::is_id(id, 100))
}

fn is_page(file: &str) -> bool {
    let file = file.to_ascii_lowercase();
    file.ends_with(".html") || file.ends_with(".htm")
}

/// An ACP agent's meter: its context as it says it, and what it spent.
fn agent_usage(line: &mut Line, message: &Value) {
    let filled = |key: &str| Some(as_number(&message[key], 0.0)).filter(|number| *number != 0.0);
    let (used, max) = (filled("used"), filled("size"));
    if used.is_some() || max.is_some() {
        line.out.push(Output::Context { used, max });
    }
    let model = as_string(&message["model"], "");
    let dollars = as_number(&message["cost_usd"], 0.0);
    if dollars > 0.0 {
        line.out.push(Output::Spend { dollars, model: model.to_owned(), uncounted: false });
    }
    if message["tokens"].is_object() {
        let count = |key: &str| Num(as_number(&message["tokens"][key], 0.0));
        let tokens =
            Tokens { input: count("input"), output: count("output"), cache_write_5m: count("cacheWrite5m"), cache_write_1h: count("cacheWrite1h"), cache_read: count("cacheRead") };
        line.out.push(Output::Spend { dollars: cost_of(model, &tokens, false, Some(line.host.now())), model: model.to_owned(), uncounted: false });
    }
    let turn = as_number(&message["turn_input"], 0.0) + as_number(&message["turn_output"], 0.0);
    if turn > 0.0 {
        line.out.push(Output::TurnTokens(turn));
    }
}

/// Tells what tokens cost: the price the provider `said`, else the list price.
fn charge(line: &mut Line, model: &str, tokens: &Tokens, said: Option<f64>) {
    let (dollars, uncounted) = match said.filter(|said| said.is_finite() && *said >= 0.0) {
        Some(said) => (said, false),
        None => (cost_of(model, tokens, false, Some(line.host.now())), !model.is_empty() && model != "<synthetic>" && !is_priced(model)),
    };
    line.out.push(Output::Spend { dollars, model: model.to_owned(), uncounted });
}

/// fast_mode_state of an init or a result: 'on' serves; 'cooldown' after a rate limit; 'off' with its reason.
fn tell_fast_mode(line: &mut Line, message: &Value) {
    let blocked = match as_string(&message["fast_mode_state"], "") {
        "" => return,
        "on" => None,
        "cooldown" => Some("cooldown"),
        _ => Some(Some(as_string(&message["fast_mode_disabled_reason"], "")).filter(|reason| !reason.is_empty()).unwrap_or("unknown")),
    };
    line.out.push(Output::FastMode(blocked.map(str::to_owned)));
}

fn string(value: &Value) -> String {
    as_string(value, "").to_owned()
}

/// `if (value)` of JavaScript.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

fn who_of(message: &Value) -> &str {
    Some(as_string(&message["parent_tool_use_id"], "")).filter(|who| !who.is_empty()).unwrap_or("chef")
}

/// The window a rate limit event names (rate_limit_info.rateLimitType).
fn limit_kind(window: &str) -> LimitKind {
    if window == "five_hour" {
        LimitKind::FiveHour
    } else if window.starts_with("seven_day") {
        LimitKind::Weekly
    } else {
        LimitKind::Other
    }
}

/// What a turn stopped by the usage limit ends with ("You've hit your 5-hour limit · resets 7pm (Europe/Paris)",
/// 2.1.319): `/hit your .*limit/i`.
fn is_limit_text(text: &str) -> bool {
    text.split(is_line_end).any(|part| part.to_lowercase().split_once("hit your ").is_some_and(|(_, after)| after.contains("limit")))
}

/// Where a line ends for a regex of JavaScript.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn text_of(content: &Value) -> String {
    match content.as_str() {
        Some(text) => text.to_owned(),
        None => as_array(content).iter().map(|part| if part["type"] == "text" { as_string(&part["text"], "") } else { "" }).collect::<Vec<_>>().join("\n"),
    }
}

/// What a claude-in-chrome result says of the tab it worked on (checked with 2.1.318): its text ends with a "Tab Context"
/// that names the tab ("- Executed on tabId: N") among the group's (`• tabId N: "<title>" ("<url>")`); a screenshot comes
/// as an image block. None for a call on no tab (a closed one), or a tab still blank.
pub fn chrome_sight(content: &Value) -> Option<ChromeSight> {
    let blocks = as_array(content).iter().filter(|block| block["type"] == "text").map(|block| as_string(&block["text"], "")).collect::<Vec<_>>().join("\n");
    let tab = blocks.match_indices("Executed on tabId: ").find_map(|(at, said)| {
        let digits: String = blocks[at + said.len()..].chars().take_while(char::is_ascii_digit).collect();
        (!digits.is_empty()).then_some(digits)
    })?;
    let named = format!("tabId {tab}: \"");
    let (title, url) = blocks.split(is_line_end).find_map(|part| {
        let rest = &part[part.find(&named)? + named.len()..];
        rest.trim_end_matches(js::is_space).strip_suffix("\")")?.rsplit_once("\" (\"")
    })?;
    (!url.is_empty()).then(|| ChromeSight { url: url.to_owned(), title: title.to_owned(), picture: picture_of(content) })
}

/// What a session on an agent says of a picture its agent made, when it is well formed.
pub(crate) fn generated_of(value: &Value) -> Option<GeneratedPicture> {
    let by = as_string(&value["by"], "");
    if !is_worker_cli(by) {
        return None;
    }
    let (width, height) = (as_number(&value["width"], 0.0), as_number(&value["height"], 0.0));
    let sized = width > 0.0 && height > 0.0;
    Some(GeneratedPicture { by: WorkerCli::from(by), prompt: string(&value["prompt"]), width: sized.then_some(Num(width)), height: sized.then_some(Num(height)), run: None })
}

/// The first picture of a tool result (an image block in base64 of a type the thread shows), if any.
pub fn picture_of(content: &Value) -> Option<ImageUpload> {
    let source = as_array(content).iter().map(|block| &block["source"]).find(|source| source["type"] == "base64" && !as_string(&source["data"], "").is_empty())?;
    match ImageType::from(as_string(&source["media_type"], "")) {
        ImageType::Other(_) => None,
        media_type => Some(ImageUpload { media_type, data: string(&source["data"]) }),
    }
}

/// One model's tokens in a result's modelUsage.
fn model_tokens(used: &Value) -> Tokens {
    let count = |key: &str| as_number(&used[key], 0.0);
    let hour = count("cacheCreationEphemeral1hInputTokens");
    Tokens {
        input: Num(count("inputTokens")),
        output: Num(count("outputTokens")),
        cache_write_5m: Num((count("cacheCreationInputTokens") - hour).max(0.0)),
        cache_write_1h: Num(hour),
        cache_read: Num(count("cacheReadInputTokens")),
    }
}

fn kinds(tokens: &mut Tokens) -> [&mut Num; 5] {
    [&mut tokens.input, &mut tokens.output, &mut tokens.cache_write_5m, &mut tokens.cache_write_1h, &mut tokens.cache_read]
}

/// What a total adds to the one before; a total that went back started again from nothing.
fn tokens_since(now: Tokens, mut before: Tokens) -> Tokens {
    let mut since = now.clone();
    for (since, before) in kinds(&mut since).into_iter().zip(kinds(&mut before)) {
        if since.0 < before.0 {
            return now;
        }
        since.0 -= before.0;
    }
    since
}

/// Claude Code names the total of a long context "model[1m]", which the answers never say: `/\[\w+\]$/` taken off.
fn without_context(model: &str) -> &str {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match model.strip_suffix(']').and_then(|rest| rest.rsplit_once('[')) {
        Some((name, context)) if !context.is_empty() && context.chars().all(word) => name,
        _ => model,
    }
}

/// How close a total's model is to an answer's: the same, the one asked for of a dated answer, the other way round, 0.
fn closeness(total: &str, answer: &str) -> usize {
    let asked = without_context(&model_key(total)).to_owned();
    let given = model_key(answer);
    if asked == given {
        usize::MAX
    } else if given.starts_with(&asked) {
        1 + asked.len()
    } else {
        usize::from(asked.starts_with(&given))
    }
}

/// Takes an answer's counted tokens off the totals left, once: off its model's, else (a name no total matches, such as a
/// routing variant) off any, so that it is never counted twice.
fn take_off(left: &mut [(String, Tokens)], model: &str, counted: Tokens) {
    let scores: Vec<usize> = left.iter().map(|(name, _)| closeness(name, model)).collect();
    let mut near: Vec<usize> = (0..left.len()).filter(|at| scores[*at] > 0).collect();
    near.sort_by_key(|at| std::cmp::Reverse(scores[*at]));
    if near.is_empty() {
        near = (0..left.len()).collect();
    }
    let mut rest = counted;
    for at in near {
        for (total, rest) in kinds(&mut left[at].1).into_iter().zip(kinds(&mut rest)) {
            let taken = total.0.min(rest.0);
            total.0 -= taken;
            rest.0 -= taken;
        }
    }
}

/// The kinds Claude Code's own footer names, by task_type ("1 shell", "1 monitor"); any other type has none.
fn background_task(task: &Value) -> BackgroundTask {
    let kind = match as_string(&task["task_type"], "") {
        "local_bash" => Some(BackgroundKind::Shell),
        "monitor_mcp" | "monitor_ws" => Some(BackgroundKind::Monitor),
        _ => None,
    };
    BackgroundTask { id: string(&task["task_id"]), description: cut(as_string(&task["description"], ""), 90), kind }
}

fn schedule_of(tool: &str, input: &Value) -> Option<ScheduleChange> {
    match tool {
        "ScheduleWakeup" if input["stop"] == true => Some(ScheduleChange::WakeupStop),
        "ScheduleWakeup" => Some(ScheduleChange::Wakeup { seconds: as_number(&input["delaySeconds"], 0.0) }),
        "CronCreate" => Some(ScheduleChange::Cron { cron: string(&input["cron"]), recurring: input["recurring"] != false }),
        "CronDelete" => Some(ScheduleChange::CronDelete),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
