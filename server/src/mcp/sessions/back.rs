//! Going back in a conversation (what Fork, Rewind, Retry and the unread mark do in Snowkite), and the other computers this
//! one drives. A session acts on itself or on what it started, never on the user's own.

use serde_json::{Value, json};
use shared::types::{Effort, PermissionMode, SessionInfo, SessionOptions, SessionState};

use crate::automation::watch::session_agent::{from_automation, mode_note};
use crate::base::json::as_string;
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, mode_rank, spawned_mode, text};

/// how much of a message session_messages gives
const MAX_SHOWN_MESSAGE: i64 = 300;

/// The session a tool reads: the caller's own when none is named; one that runs without the user reads only it and those
/// it started.
fn readable(call: &ToolCall<'_>) -> Result<SessionInfo, String> {
    let mcp = &st().triggers.mcp;
    let asked = call.string("sessionId");
    let Some(target) = call.session_of(call.target_id()) else {
        return Err(if asked.is_empty() { mcp.no_target.to_owned() } else { (mcp.no_session)(asked) });
    };
    if call.runs_alone() && call.of_another(&target) {
        return Err(mcp.only_own.to_owned());
    }
    Ok(target)
}

/// The session a tool copies: one the caller may read, that is its own or that it started; any for the external program.
fn own_or_started(call: &ToolCall<'_>) -> Result<SessionInfo, String> {
    let target = readable(call)?;
    if call.of_another(&target) {
        return Err(st().triggers.mcp.only_own.to_owned());
    }
    Ok(target)
}

fn planning(calling: Option<&SessionInfo>) -> bool {
    calling.is_some_and(|session| session.permission_mode == PermissionMode::Plan)
}

/// The `before` asked, a whole number.
fn before_of(value: &Value) -> Option<f64> {
    value.as_f64().filter(|before| before.fract() == 0.0)
}

pub(super) async fn messages(call: ToolCall<'_>) -> ToolResult {
    let target = readable(&call)?;
    let messages = call.api.messages(&target.id).await?;
    let shown: Vec<Value> = messages
        .into_iter()
        .map(|(seq, at, said)| {
            let cut = slice(&said, 0, Some(MAX_SHOWN_MESSAGE));
            let text = if cut.len() < said.len() { format!("{cut}…") } else { said };
            let at = jiff::Timestamp::from_millisecond(at as i64).ok().map(|at| at.strftime("%Y-%m-%dT%H:%M:%S.%3fZ").to_string());
            json!({ "seq": seq as i64, "at": at, "text": text })
        })
        .collect();
    Ok(json_text(&shown))
}

pub(super) async fn fork(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let calling = call.calling();
    if from_automation(calling.as_ref()) {
        return Ok(failure(mcp.not_from_automation));
    }
    if planning(calling.as_ref()) {
        return Ok(failure(mcp.planning));
    }
    let target = own_or_started(&call)?;
    let before = match call.args.get("before") {
        None => None,
        Some(asked) => match before_of(asked) {
            Some(before) => Some(before),
            None => return Ok(failure(mcp.no_before)),
        },
    };
    let forked = call.api.fork(&target.id, before).await?;
    let prompt = trim(call.string("prompt"));
    if !prompt.is_empty() {
        call.api.send(&forked.id, prompt, call.caller)?;
    }
    Ok(json_text(&json!({ "id": forked.id, "name": forked.title.unwrap_or(forked.name) })))
}

/// rewind_session and retry_session: only on a session the caller started.
fn rewindable(call: &ToolCall<'_>) -> Result<SessionInfo, String> {
    let mcp = &st().triggers.mcp;
    let target = call.session(call.string("sessionId"))?;
    if call.own_id().is_some_and(|own| target.spawned_by.as_deref() != Some(own)) {
        return Err(mcp.not_yours.to_owned());
    }
    if planning(call.calling().as_ref()) && call.arg("preview").as_bool() != Some(true) {
        return Err(mcp.planning.to_owned());
    }
    Ok(target)
}

pub(super) async fn retry(call: ToolCall<'_>) -> ToolResult {
    let target = rewindable(&call)?;
    let model = Some(trim(call.string("model"))).filter(|model| !model.is_empty());
    call.api.retry(&target.id, model).await?;
    Ok(text("asked again"))
}

pub(super) async fn rewind(call: ToolCall<'_>) -> ToolResult {
    let target = rewindable(&call)?;
    if call.arg("undo").as_bool() == Some(true) {
        call.api.undo_rewind(&target.id).await?;
        return Ok(text("undone"));
    }
    let Some(before) = before_of(call.arg("before")) else { return Ok(failure(st().triggers.mcp.no_before)) };
    if call.arg("preview").as_bool() == Some(true) {
        let preview = call.api.preview_rewind(&target.id, before).await?;
        let mut shown = json!({ "exchanges": preview.exchanges, "files": preview.files });
        if let Some(why) = preview.why {
            shown["why"] = json!(why);
        }
        return Ok(json_text(&shown));
    }
    call.api.rewind(&target.id, before, call.arg("files").as_bool() == Some(true)).await?;
    Ok(text("rewound; undo: true takes it back until its next message"))
}

pub(super) async fn unread(call: ToolCall<'_>) -> ToolResult {
    let target = call.target_id();
    if call.session_of(target).is_none() {
        let mcp = &st().triggers.mcp;
        return Ok(failure(if target.is_empty() { mcp.no_target.to_owned() } else { (mcp.no_session)(target) }));
    }
    call.api.mark_unread(target);
    Ok(text("unread"))
}

pub(super) async fn machines(call: ToolCall<'_>) -> ToolResult {
    if from_automation(call.calling().as_ref()) {
        return Ok(failure(st().triggers.mcp.not_from_automation));
    }
    let shown: Vec<Value> = call
        .api
        .machines()
        .into_iter()
        .map(|machine| {
            let sessions: Vec<Value> = machine
                .sessions
                .into_iter()
                .filter(|session| session.state != SessionState::Closed)
                .map(|session| json!({ "id": session.id, "name": session.title.unwrap_or(session.name), "cwd": session.cwd, "state": session.state }))
                .collect();
            let mut shown = json!({ "id": machine.info.id, "name": machine.info.name, "state": machine.info.state });
            if let Some(version) = machine.info.version.filter(|version| !version.is_empty()) {
                shown["version"] = json!(version);
            }
            shown["sessions"] = json!(sessions);
            shown
        })
        .collect();
    Ok(json_text(&shown))
}

pub(super) async fn start_on_machine(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let calling = call.calling();
    // a session whose caller is not listed could be anything
    if from_automation(calling.as_ref()) || (call.own_id().is_some() && calling.is_none()) {
        return Ok(failure(mcp.not_from_automation));
    }
    let wanted = trim(call.string("machine")).to_lowercase();
    let machines = call.api.machines();
    let matches: Vec<_> =
        machines.iter().filter(|machine| !wanted.is_empty() && [&machine.info.id, &machine.info.name].iter().any(|known| known.to_lowercase() == wanted)).collect();
    let [machine] = matches[..] else {
        let names: Vec<String> = machines.iter().map(|machine| machine.info.name.clone()).collect();
        return Ok(failure((mcp.no_machine)(as_string(call.arg("machine"), ""), &names)));
    };
    let (cwd, prompt) = (trim(call.string("cwd")), trim(call.string("prompt")));
    if cwd.is_empty() || prompt.is_empty() {
        return Ok(failure(mcp.no_start));
    }
    let effort = call.args.get("effort").and_then(Value::as_str).map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_)));
    if effort.is_none() && call.args.get("effort").is_some_and(|asked| asked.as_str() != Some("")) {
        return Ok(failure(mcp.bad_effort));
    }
    let asked_mode = call.string("permissionMode");
    let fallback = call.api.settings().permission_mode;
    let within = spawned_mode(asked_mode, calling.as_ref(), &fallback);
    let mode = if within.is_empty() { fallback.as_str().to_owned() } else { within };
    if mode_rank(&PermissionMode::from(mode.as_str())).is_none() {
        return Ok(failure(st().triggers.errors.mode));
    }
    let mut options: SessionOptions =
        serde_json::from_value(json!({ "cwd": cwd, "text": prompt, "permissionMode": mode, "provider": "claude" })).map_err(|error| error.to_string())?;
    options.name = Some(trim(call.string("name")).to_owned()).filter(|name| !name.is_empty());
    options.model = Some(trim(call.string("model")).to_owned()).filter(|model| !model.is_empty());
    options.effort = effort;
    if call.arg("isolate").as_bool() == Some(true) {
        options.isolate = Some(serde_json::from_value(json!({})).map_err(|error| error.to_string())?);
    }
    let started = call.api.start_on_machine(&machine.info.id, options).await?;
    let mut shown =
        json!({ "id": started.id, "name": started.name, "machine": machine.info.name, "cwd": started.cwd, "provider": "claude", "permissionMode": started.permission_mode });
    let on_claude = (call.api.usual_agent() != "claude").then(|| mcp.machine_on_claude.to_owned());
    let notes: Vec<String> = mode_note(asked_mode, &started.permission_mode).into_iter().chain(on_claude).collect();
    if !notes.is_empty() {
        shown["notes"] = json!(notes);
    }
    Ok(json_text(&shown))
}
