//! Following the sessions, answering them, and tidying them.

use serde_json::{Value, json};
use shared::automation::teams::LEAD;
use shared::lists::pending::MAX_PENDING;
use shared::lists::tags::{MAX_TAG, MAX_TAGS, with_tags, without_tag};
use shared::types::{Effort, OrEmpty, PermissionDecision, PermissionMode, PermissionPrompt, SessionInfo, SessionSender, SessionState, TuneChange};

use super::{merged, one_tag, squeezed};
use crate::automation::watch::session_agent::from_automation;
use crate::automation::watch::spawned::{RestRefusal, rest_refusal};
use crate::base::json::{as_array, as_boolean, as_json};
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{Caller, Filter, Listing, ToolCall, ToolResult, address_beside, failure, json_text, list_answer, mode_rank, name_on_screen, short_session, text};

/// A wait as the external program sees it; a request for keys only says so, it is answered from the page.
fn shown_wait(wait: &PermissionPrompt) -> Value {
    if wait.secrets.is_some() {
        return json!({ "requestId": wait.request_id, "kind": "keys", "note": st().triggers.mcp.keys_in_page });
    }
    if let Some(questions) = &wait.questions {
        let questions: Vec<Value> = questions
            .iter()
            .map(|question| {
                let options: Vec<&str> = question.options.iter().map(|option| option.label.as_str()).collect();
                json!({ "question": question.question, "options": options, "multiSelect": question.multi_select })
            })
            .collect();
        return json!({ "requestId": wait.request_id, "kind": "question", "questions": questions });
    }
    let mut shown = json!({ "requestId": wait.request_id, "kind": "permission", "tool": wait.tool, "detail": wait.detail, "canAlways": wait.can_always });
    if let Some(cause) = wait.cause.as_ref().filter(|cause| !cause.is_empty()) {
        shown["cause"] = json!(cause);
    }
    shown
}

/// `new Date(ms).toISOString()`.
fn iso(ms: f64) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(ms as i64).ok()?;
    Some(at.strftime("%Y-%m-%dT%H:%M:%S.%3fZ").to_string())
}

pub(super) async fn list(call: ToolCall<'_>) -> ToolResult {
    let asks = |session: &SessionInfo| matches!(session.state, SessionState::Perm | SessionState::Error);
    let of_a_session = call.own_id().is_some();
    let seen: Vec<SessionInfo> =
        call.api.sessions().into_iter().filter(|session| session.state != SessionState::Closed && (!of_a_session || !session.hidden || asks(session))).collect();
    let short = |session: &SessionInfo| {
        let waits: Vec<Value> = session.permissions.iter().map(shown_wait).collect();
        let kinds: Vec<&str> = waits.iter().filter_map(|wait| wait["kind"].as_str()).collect();
        short_session(session, call.api.address(&session.id).as_deref(), &kinds)
    };
    let whole = |session: &SessionInfo| {
        let mut row = json!({ "id": session.id, "name": name_on_screen(session) });
        if let Some(address) = address_beside(session, call.api.address(&session.id).as_deref()) {
            row["address"] = json!(address);
        }
        row["cwd"] = json!(session.cwd);
        row["state"] = json!(session.state);
        row["since"] = json!(iso(session.state_since.0));
        if let Some(trigger) = &session.trigger {
            row["trigger"] = json!(trigger.name);
        }
        row["remote"] = json!(session.remote_session.as_ref().is_some_and(|remote| !remote.is_empty()));
        row["account"] = json!(session.account.as_deref().filter(|account| !account.is_empty()).unwrap_or("main"));
        if let Some(provider) = session.provider.as_ref().filter(|provider| !provider.is_empty()) {
            row["provider"] = json!(provider);
        }
        if !session.active_model.is_empty() {
            row["model"] = json!(session.active_model);
        }
        row["waitsFor"] = session.permissions.iter().map(shown_wait).collect();
        row["lastWords"] = json!(slice(&call.api.last_words(&session.id), 0, Some(2000)));
        row
    };
    let listing = Listing {
        tool: "list_sessions",
        filter: Some(Filter::State),
        left_out: "since when, trigger, account, agent, model, what they wait for in detail and what they said last",
        short: &short,
        whole: &whole,
    };
    Ok(list_answer(&seen, call.args, *call.caller == Caller::External, &listing))
}

pub(super) async fn send(call: ToolCall<'_>) -> ToolResult {
    let words = trim(call.string("text"));
    if words.is_empty() {
        return Ok(failure(st().triggers.mcp.no_text));
    }
    let session = call.session(call.string("sessionId"))?;
    let Some(own) = call.own_id() else {
        let words = match call.caller {
            Caller::Messenger(bot) => call.api.relay(bot, words),
            _ => words.to_owned(),
        };
        call.api.send(&session.id, &words, call.caller)?;
        return Ok(text("sent"));
    };
    let Some(calling) = call.calling() else { return Ok(failure((st().triggers.mcp.no_session)(own))) };
    if let Some(refusal) = write_refusal(&calling, &session) {
        return Ok(failure(refusal));
    }
    let name = calling.title.as_deref().unwrap_or(&calling.name).to_owned();
    call.api.send_from(&session.id, SessionSender { id: own.to_owned(), name }, words)?;
    Ok(text("sent: its answer, if any, comes back to you as a message"))
}

/// Why a session may not write to another: what runs without the user never reaches a session of theirs, nor does a
/// session have one do what its own permission mode would not let it.
fn write_refusal(from: &SessionInfo, to: &SessionInfo) -> Option<String> {
    let mcp = &st().triggers.mcp;
    if to.id == from.id {
        return Some(mcp.send_self.to_owned());
    }
    if to.spawned_by.as_deref() == Some(&from.id) {
        return None;
    }
    if from_automation(Some(from)) {
        return Some(mcp.send_from_run.to_owned());
    }
    if to.team.as_ref().is_some_and(|team| team.member != LEAD) {
        return Some(mcp.send_to_lead.to_owned());
    }
    let freer = mode_rank(&to.permission_mode) > mode_rank(&from.permission_mode);
    freer.then(|| (mcp.send_freer)(to.title.as_deref().unwrap_or(&to.name)))
}

pub(super) async fn answer(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let session = call.session(call.string("sessionId"))?;
    let Some(wait) = session.permissions.iter().find(|wait| wait.request_id == call.string("requestId")) else { return Ok(failure(mcp.no_wait)) };
    if wait.secrets.is_some() {
        return Ok(failure(mcp.keys_in_page));
    }
    if wait.questions.is_some() {
        let mut answers = as_json(call.arg("answers")).clone();
        answers.retain(|_, answer| answer.is_string());
        if answers.is_empty() {
            return Ok(failure(mcp.no_answers));
        }
        call.api.reply(&session.id, &wait.request_id, answers)?;
        return Ok(text("answered"));
    }
    let decision = match call.string("decision") {
        "allow" => PermissionDecision::Allow,
        "deny" => PermissionDecision::Deny,
        "always" if wait.can_always => PermissionDecision::Always,
        _ => return Ok(failure(mcp.no_decision)),
    };
    let word = decision.as_str().to_owned();
    call.api.answer(&session.id, &wait.request_id, decision)?;
    Ok(text(word))
}

pub(super) async fn stop(call: ToolCall<'_>) -> ToolResult {
    let session = call.session(call.string("sessionId"))?;
    call.api.interrupt(&session.id)?;
    Ok(text("stopped: the session keeps its place among the live ones (rest_session frees it)"))
}

pub(super) async fn rest(call: ToolCall<'_>) -> ToolResult {
    let id = call.string("sessionId");
    if let Some(own) = call.own_id() {
        match rest_refusal(own, call.runs_alone(), call.session_of(id).as_ref()) {
            Some(RestRefusal::Unknown) => return Ok(failure((st().triggers.mcp.no_session)(id))),
            Some(RestRefusal::NotYours) => return Ok(failure(st().triggers.mcp.not_your_session)),
            Some(RestRefusal::Busy) => return Ok(failure(st().triggers.mcp.rest_busy)),
            None => {}
        }
    }
    let session = call.session(id)?;
    call.api.rest(&session.id).await?;
    Ok(text("resting"))
}

pub(super) async fn remote(call: ToolCall<'_>) -> ToolResult {
    let Some(enabled) = as_boolean(call.arg("enabled")) else { return Ok(failure(st().triggers.mcp.no_enabled)) };
    let session = call.session(call.string("sessionId"))?;
    call.api.remote(&session.id, enabled)?;
    Ok(text(if enabled { "on" } else { "off" }))
}

pub(super) async fn tag(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let target = call.session(call.target_id())?;
    if call.arg("dismissSuggested").as_bool() == Some(true) {
        call.api.dismiss_suggested_tag(&target.id)?;
        return Ok(text("dismissed"));
    }
    let current = target.tags.unwrap_or_default();
    let tag = one_tag(call.string("tag"));
    let removes = call.arg("remove").as_bool() == Some(true);
    let tags = if removes { without_tag(&current, &tag) } else { with_tags(&current, &tag) };
    if removes && tags.len() == current.len() {
        return Ok(failure((mcp.no_such_tag)(&current)));
    }
    if tags.len() == current.len() {
        return Ok(failure(if tags.len() >= MAX_TAGS { (mcp.too_many_tags)(MAX_TAGS as f64) } else { mcp.no_tag.to_owned() }));
    }
    call.api.set_tags(&target.id, &tags)?;
    Ok(json_text(&json!({ "tags": tags })))
}

pub(super) async fn rename_tag(call: ToolCall<'_>) -> ToolResult {
    let cut = |key: &str| slice(trim(call.string(key)), 0, Some(MAX_TAG as i64));
    let (from, to) = (cut("from"), cut("to"));
    if from.is_empty() || to.is_empty() || from == to {
        return Ok(failure(st().triggers.mcp.no_tag_names));
    }
    call.api.rename_tag(&from, &to).await?;
    Ok(json_text(&json!({ "renamed": { "from": from, "to": to } })))
}

/// What tune_session asks to change; the error is the refusal.
fn tune_change(call: &ToolCall<'_>, target: &SessionInfo) -> Result<TuneChange, String> {
    let mcp = &st().triggers.mcp;
    let nothing = TuneChange { model: None, effort: None, ultracode: None, fast_mode: None, permission_mode: None, options: None };
    let mut change = nothing.clone();
    let model = trim(call.string("model"));
    if !model.is_empty() {
        change.model = Some(model.to_owned());
    }
    if let Some(asked) = call.args.get("effort") {
        let effort = asked.as_str().map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_)));
        if effort.is_none() && asked.as_str() != Some("") {
            return Err(mcp.bad_effort.to_owned());
        }
        change.effort = Some(OrEmpty(effort));
    }
    if let Some(asked) = call.args.get("permissionMode") {
        let mode = asked.as_str().map(PermissionMode::from).filter(|mode| mode_rank(mode).is_some()).ok_or_else(|| st().triggers.errors.mode.to_owned())?;
        if call.own_id().is_some() && mode_rank(&mode) > mode_rank(&target.permission_mode).or(Some(0)) {
            return Err(mcp.session_mode_up.to_owned());
        }
        change.permission_mode = Some(mode);
    }
    if change == nothing {
        return Err(mcp.no_tune.to_owned());
    }
    Ok(change)
}

/// The session a call tunes or copies: any from outside, only one it started from a session.
fn started_target(call: &ToolCall<'_>) -> Result<SessionInfo, String> {
    let target = call.session(call.string("sessionId"))?;
    if call.own_id().is_some_and(|own| target.spawned_by.as_deref() != Some(own)) {
        return Err(st().triggers.mcp.not_yours.to_owned());
    }
    Ok(target)
}

pub(super) async fn tune(call: ToolCall<'_>) -> ToolResult {
    let target = started_target(&call)?;
    let change = tune_change(&call, &target)?;
    let shown = merged(json!({ "id": target.id }), as_json(&json!(change)));
    call.api.tune(&target.id, change).await?;
    Ok(json_text(&shown))
}

pub(super) async fn duplicate(call: ToolCall<'_>) -> ToolResult {
    let target = started_target(&call)?;
    let copy = call.api.duplicate(&target.id).await?;
    Ok(json_text(&json!({ "id": copy.id, "name": copy.name })))
}

pub(super) async fn rename(call: ToolCall<'_>) -> ToolResult {
    let named = squeezed(call.string("name"));
    if named.is_empty() {
        return Ok(failure(st().triggers.mcp.no_name));
    }
    let run = call.string("runId");
    if !run.is_empty() {
        if !call.api.team_runs().iter().any(|each| each.id == run) {
            return Ok(failure((st().teams.mcp.no_run)(run)));
        }
        call.api.rename_team_run(run, &named).await?;
        return Ok(text("renamed"));
    }
    let target = call.target_id();
    if target.is_empty() {
        return Ok(failure(st().triggers.mcp.no_target));
    }
    if !call.string("sessionId").is_empty() {
        call.session(target)?;
    }
    call.api.rename(target, &named)?;
    Ok(text("renamed"))
}

pub(super) async fn set_pending(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    // a call made before Claude Code has the tool's schema comes without arguments: never read that as clearing the list
    if !call.arg("items").is_array() {
        return Ok(failure(st().triggers.mcp.no_items));
    }
    let items = as_array(call.arg("items"));
    let removed = call.api.set_pending(own, items)?;
    let saved = if items.len() > MAX_PENDING { format!("saved the first {MAX_PENDING} lines") } else { "saved".to_owned() };
    Ok(text(if removed.is_empty() { saved } else { format!("{saved}; left out, the user removed them and does not want them again: {}", removed.join(" | ")) }))
}

pub(super) async fn finish(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let mcp = &st().triggers.mcp;
    if call.calling().is_none_or(|session| session.trigger.is_none()) {
        return Ok(failure(mcp.not_arun));
    }
    let quiet = call.arg("quiet").as_bool() == Some(true);
    call.api.finish(own, quiet);
    Ok(text(if quiet { mcp.finishing_quietly } else { mcp.finishing }))
}
