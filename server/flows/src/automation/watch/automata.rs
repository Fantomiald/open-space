//! The external runs, without I/O: what another program's run files say, what the page is told of
//! them, and a run's thread read from its Claude Code transcript. watcher.rs reads the files.
//!
//! The contract (shared `AutomatonRun`) is written by someone else: every field may be missing, and what does not fit is
//! left out rather than refused. A transcript is Claude Code's own format, close to the stream-json one: its records are
//! turned into stream messages and read by the same Normalizer as a session's.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde_json::{Value, json};
use shared::automation::automata::{is_run_id, role_label};
use shared::types::{AgentRole, AutomataFolder, AutomataState, AutomatonAgent, AutomatonRun, LoggedEvent, Num, OfficeEvent, Record, RunStatus};

use crate::base::json::{self, as_array, as_json, as_number, as_string};
use crate::base::{now_ms, order, text};
use crate::claude::stream::normalizer::{Host, Normalizer, Output, Tally};

/// The ended runs the page is told about, newest first.
pub const RECENT_RUNS: usize = 30;
/// The events of a run's thread kept: older ones are dropped (the transcript stays whole on the disk).
pub const MAX_RUN_EVENTS: usize = 600;

fn cut(value: &Value, max: i64) -> String {
    text::slice(text::trim(as_string(value, "")), 0, Some(max))
}

/// An ISO date (or ms) as ms, 0 when there is none.
// ponytail: the ISO 8601 forms programs write; Date.parse also reads dates written in words
fn time_of(value: &Value) -> f64 {
    if let Some(ms) = value.as_f64() {
        return if ms > 0.0 { ms } else { 0.0 };
    }
    value.as_str().and_then(date_ms).map_or(0.0, |ms| ms as f64)
}

fn date_ms(date: &str) -> Option<i64> {
    if let Ok(at) = date.parse::<Timestamp>() {
        return Some(at.as_millisecond());
    }
    // without an offset: a date alone is UTC's, a date and a time are this computer's, as Date.parse reads them
    let zone = if date.len() == 10 { TimeZone::UTC } else { TimeZone::system() };
    date.parse::<DateTime>().ok()?.to_zoned_datetime(zone).ok().map(|at| at.timestamp().as_millisecond())
}

/// A run's file, read as its program wrote it: None when it is not a run at all. `file_id`: its file name without ".json".
pub fn parse_run(raw: &Value, file_id: &str) -> Option<AutomatonRun> {
    if !raw.is_object() || !is_run_id(file_id) {
        return None;
    }
    let id = Some(as_string(&raw["id"], "")).filter(|id| is_run_id(id)).unwrap_or(file_id);
    let status = match as_string(&raw["status"], "") {
        "running" => RunStatus::Running,
        "done" => RunStatus::Done,
        "failed" => RunStatus::Failed,
        _ => return None,
    };
    let pid = as_number(&raw["pid"], -1.0);
    let session = as_string(&raw["sessionId"], "").to_ascii_lowercase();
    // 36 characters of hex and dashes are kept; a transcript is only looked for under a conversation id
    let known = session.len() == 36 && session.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
    let ended = time_of(&raw["endedAt"]);
    Some(AutomatonRun {
        id: id.to_owned(),
        session_id: if known { session } else { String::new() },
        cwd: cut(&raw["cwd"], 1000),
        status,
        pid: (pid > 0.0 && pid.fract() == 0.0).then_some(Num(pid)),
        started_at: Num(time_of(&raw["startedAt"])),
        ended_at: (ended != 0.0).then_some(Num(ended)),
        role: cut(&raw["role"], 80),
        task: cut(&raw["task"], 200),
    })
}

/// A run that says it runs but whose process is gone was interrupted (`alive`: whether a process id still exists).
pub fn with_liveness(run: AutomatonRun, alive: impl Fn(u32) -> bool) -> AutomatonRun {
    // a number no process can have is one that is gone
    let gone = |pid: Num| !(pid.0 <= f64::from(u32::MAX) && alive(pid.0 as u32));
    if run.status == RunStatus::Running && run.pid.is_some_and(gone) { AutomatonRun { status: RunStatus::Interrupted, ..run } } else { run }
}

/// What the page is told, from what was read (the runs already checked by with_liveness).
pub fn automata_state(runs: Vec<AutomatonRun>, mut roles: Vec<AgentRole>) -> AutomataState {
    let (mut running, mut recent): (Vec<_>, Vec<_>) = runs.into_iter().partition(|run| run.status == RunStatus::Running);
    running.sort_by(|a, b| a.started_at.0.total_cmp(&b.started_at.0));
    let last = |run: &AutomatonRun| run.ended_at.unwrap_or(run.started_at).0;
    recent.sort_by(|a, b| last(b).total_cmp(&last(a)));
    recent.truncate(RECENT_RUNS);
    roles.sort_by(|a, b| order::compare(&a.name, &b.name));
    AutomataState { folder: AutomataFolder::Ok, running, recent, roles, agents: Record::default() }
}

/// The sub-agents at work, by run, kept only for the runs at work that have some.
pub fn agents_at_work(running: &[AutomatonRun], agents: &HashMap<String, Vec<AutomatonAgent>>) -> Record<Vec<AutomatonAgent>> {
    running.iter().filter_map(|run| Some((run.id.clone(), agents.get(&run.id).filter(|agents| !agents.is_empty())?.clone()))).collect()
}

/// What stands between `<name>` and `</name>`, "" when it is not there.
fn tag<'a>(body: &'a str, name: &str) -> &'a str {
    body.split_once(&format!("<{name}>")).and_then(|(_, after)| after.split_once(&format!("</{name}>"))).map_or("", |(inside, _)| text::trim(inside))
}

/// A task-notification Claude Code adds to a transcript when a sub-agent sent to the background ends (checked with 2.1.304).
pub fn task_notification(body: &str) -> Option<Value> {
    if !body.starts_with("<task-notification>") {
        return None;
    }
    let call = Some(tag(body, "tool-use-id")).filter(|call| !call.is_empty())?;
    let number = |name: &str| Num(tag(body, name).parse().ok().filter(|number: &f64| number.is_finite()).unwrap_or(0.0));
    let or = |first: &str, second: &str| Some(tag(body, first)).filter(|found| !found.is_empty()).unwrap_or_else(|| tag(body, second)).to_owned();
    let status = Some(tag(body, "status")).filter(|status| !status.is_empty()).unwrap_or("completed");
    Some(json!({
        "type": "system", "subtype": "task_notification", "tool_use_id": call, "status": status,
        "summary": or("result", "summary"),
        "usage": { "total_tokens": number("subagent_tokens"), "tool_uses": number("tool_uses"), "duration_ms": number("duration_ms") },
    }))
}

/// What a transcript record says as a stream-json message of `claude -p`, or None for what is not shown (hooks, requests,
/// notes).
fn stream_message(record: &Value, parent: Option<&str>) -> Option<Value> {
    let message = &record["message"];
    let mut said = match record["type"].as_str()? {
        "assistant" => json!({ "type": "assistant", "message": as_json(message) }),
        "user" if record["isMeta"] != true => {
            if let Some(content) = message["content"].as_str() {
                return task_notification(text::trim(content));
            }
            if !as_array(&message["content"]).iter().any(|block| block["type"] == "tool_result") {
                return None;
            }
            let mut said = json!({ "type": "user", "message": message });
            if let Some(result) = record.get("toolUseResult") {
                said["tool_use_result"] = result.clone();
            }
            said
        }
        _ => return None,
    };
    if let Some(parent) = parent {
        said["parent_tool_use_id"] = parent.into();
    }
    Some(said)
}

/// What the user (here, the program that launched the run) asked in a record, or None for anything else (tool results,
/// notifications, notes).
pub fn prompt_of(record: &Value) -> Option<String> {
    if record["type"] != "user" || record["isMeta"] == true || record["isSidechain"] == true {
        return None;
    }
    let content = &record["message"]["content"];
    let said = content
        .as_str()
        .map_or_else(|| as_array(content).iter().filter(|part| part["type"] == "text").map(|part| as_string(&part["text"], "")).collect::<Vec<_>>().join("\n"), str::to_owned);
    let clean = text::trim(&said);
    (!clean.is_empty() && !clean.starts_with('<')).then(|| text::slice(clean, 0, Some(20_000)))
}

/// A transcript asks its reader nothing.
struct Reading;
impl Host for Reading {}

/// A run's thread, built from its transcript as it grows: the main conversation's records, and each sub-agent's
/// (subagents/agent-<id>.jsonl) under the Agent call that launched it. Only the last MAX_RUN_EVENTS are kept.
pub struct RunThread {
    events: Vec<LoggedEvent>,
    truncated: bool,
    seq: f64,
    at: f64,
    fresh: Vec<LoggedEvent>,
    normalizer: Normalizer,
    max: usize,
    /// the sub-agents seen launched, by the id of their Agent call
    hired: HashSet<String>,
    /// the sub-agents at work, oldest first
    at_work: Vec<AutomatonAgent>,
}

impl RunThread {
    pub fn new(cwd: &str) -> Self {
        Self::keeping(cwd, MAX_RUN_EVENTS)
    }

    /// One that keeps its last `max` events.
    pub fn keeping(cwd: &str, max: usize) -> Self {
        Self {
            events: Vec::new(),
            truncated: false,
            seq: 0.0,
            at: 0.0,
            fresh: Vec::new(),
            normalizer: Normalizer::new(Some(cwd.to_owned()), Rc::new(RefCell::new(Tally::default()))),
            max,
            hired: HashSet::new(),
            at_work: Vec::new(),
        }
    }

    fn push(&mut self, mut ev: OfficeEvent) {
        match &mut ev {
            // a sub-agent is named after its type, the role it plays (its .claude/agents/<role>.md)
            OfficeEvent::Hire { id, r#type, name, task, .. } => {
                let role = Some(r#type.as_str()).filter(|role| !role.is_empty()).unwrap_or("agent").to_owned();
                *name = role_label(&role);
                // told once: by its own transcript first, or by the Agent call (the one read first wins)
                if !self.hired.insert(id.clone()) {
                    return;
                }
                self.at_work.push(AutomatonAgent { id: id.clone(), role, task: task.clone() });
            }
            OfficeEvent::Leave { who, .. } => self.at_work.retain(|agent| agent.id != *who),
            _ => {}
        }
        self.seq += 1.0;
        let at = if self.at == 0.0 { now_ms() as f64 } else { self.at };
        let event = LoggedEvent { seq: Num(self.seq), at: Num(at), ev };
        self.events.push(event.clone());
        self.fresh.push(event);
        if self.events.len() > self.max {
            self.events.drain(..self.events.len() - self.max);
            self.truncated = true;
        }
        if self.fresh.len() > self.max {
            self.fresh.drain(..self.fresh.len() - self.max);
        }
    }

    /// A record of the run's own transcript, or of a sub-agent's (`parent`: the id of the Agent call that launched it).
    pub fn add(&mut self, record: &Value, parent: Option<&str>) {
        let at = time_of(&record["timestamp"]);
        if at != 0.0 {
            self.at = at;
        }
        if parent.is_none()
            && let Some(prompt) = prompt_of(record)
        {
            self.push(OfficeEvent::Start { text: prompt, images: None, files: None, handoff: false, quiet: false, sender: None, steered: false });
            return;
        }
        let Some(message) = stream_message(record, parent) else { return };
        for output in self.normalizer.handle(&Reading, &message).out {
            if let Output::Event(ev) = output {
                self.push(ev);
            }
        }
    }

    /// A sub-agent found by its own transcript (subagents/agent-<id>.jsonl and its .meta.json): when the Agent call that
    /// launched it is older than the part of the run's transcript read, it is told here, so its thread still has a tab.
    pub fn subagent(&mut self, call: &str, kind: &str, description: &str) {
        if self.hired.contains(call) {
            return;
        }
        let task = Some(text::slice(description, 0, Some(48))).filter(|task| !task.is_empty()).unwrap_or_else(|| kind.to_owned());
        self.push(OfficeEvent::Hire { id: call.to_owned(), r#type: kind.to_owned(), name: String::new(), task, prompt: String::new(), workflow: None, worker: None });
    }

    /// The sub-agents launched and not back yet, oldest first.
    pub fn working(&self) -> Vec<AutomatonAgent> {
        self.at_work.clone()
    }

    /// The events added since the last call.
    pub fn take(&mut self) -> Vec<LoggedEvent> {
        std::mem::take(&mut self.fresh)
    }

    pub fn events(&self) -> &[LoggedEvent] {
        &self.events
    }

    /// Whether older events were dropped.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

/// The records of a piece of JSONL text, the unreadable lines left out.
pub fn records_of(piece: &str) -> Vec<Value> {
    piece.split('\n').filter_map(json::parse).filter(Value::is_object).collect()
}
