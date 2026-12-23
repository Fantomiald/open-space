//! External agents (workers/registry.ts `parseDelegate`), pull requests and files.

use serde_json::{Value, json};
use shared::accounts::providers::is_worker_cli;
use shared::types::{WorkerCli, WorkerKind};

use crate::agents::acp::types::WorkerScope;
use crate::automation::watch::session_agent::is_model_name;
use crate::base::text::trim;
use crate::i18n::st;
use crate::mcp::server::{Caller, DelegateRequest, PullRequestAsked, ToolCall, ToolResult, chosen_bot, failure, json_text, text};

/// server/workers/git.ts `isGitRef`: `^[A-Za-z0-9][\w./-]{0,99}(?:[~^]\d{0,4})*$`, and no "..".
fn is_git_ref(value: &str) -> bool {
    let mut steps = value.split(['~', '^']);
    let name = steps.next().unwrap_or_default();
    name.len() <= 100
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
        && steps.all(|step| step.len() <= 4 && step.bytes().all(|byte| byte.is_ascii_digit()))
        && !value.contains("..")
}

fn parse_scope(value: Option<&Value>) -> Result<WorkerScope, String> {
    let refuse = &st().workers.refuse;
    let Some(value) = value else { return Ok(WorkerScope::Uncommitted) };
    if value.as_object().is_none() {
        return Err(refuse.scope.to_owned());
    }
    if value["uncommitted"] == json!(true) {
        return Ok(WorkerScope::Uncommitted);
    }
    let base = value["base"].as_str();
    let named = base.or_else(|| value["commit"].as_str()).ok_or_else(|| refuse.scope.to_owned())?;
    if !is_git_ref(named) {
        return Err((refuse.r#ref)(named));
    }
    Ok(if base.is_some() { WorkerScope::Base(named.to_owned()) } else { WorkerScope::Commit(named.to_owned()) })
}

/// Checks the arguments of the `delegate` tool; the scope defaults to the work not committed yet.
fn parse_delegate(call: &ToolCall<'_>) -> Result<DelegateRequest, String> {
    let refuse = &st().workers.refuse;
    let worker = call.arg("worker").as_str().filter(|worker| is_worker_cli(worker)).ok_or_else(|| refuse.worker.to_owned())?;
    let kind = match call.string("kind") {
        "review" => WorkerKind::Review,
        "task" => WorkerKind::Task,
        _ => return Err(refuse.kind.to_owned()),
    };
    let task = trim(call.string("task"));
    if task.is_empty() {
        return Err(refuse.task.to_owned());
    }
    let model = match call.args.get("model") {
        None => None,
        Some(model) => Some(model.as_str().map(trim).filter(|model| is_model_name(model)).ok_or_else(|| refuse.model.to_owned())?.to_owned()),
    };
    let scope = parse_scope(call.args.get("scope"))?;
    Ok(DelegateRequest { worker: WorkerCli::from(worker), kind, task: task.to_owned(), model, scope })
}

/// Hands work to an external agent for the calling session.
fn hand_over(call: &ToolCall<'_>, own: &str, request: DelegateRequest) -> ToolResult {
    Ok(json_text(&call.api.delegate(own, request)?))
}

pub(super) async fn delegate(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let request = parse_delegate(&call)?;
    hand_over(&call, own, request)
}

pub(super) async fn generate_image(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let refuse = &st().workers.refuse;
    let Some(worker) = call.api.image_workers().into_iter().next() else { return Ok(failure(refuse.no_image_agent)) };
    let prompt = trim(call.string("prompt"));
    if prompt.is_empty() {
        return Ok(failure(refuse.prompt));
    }
    let model = trim(call.string("model"));
    if !model.is_empty() && !is_model_name(model) {
        return Ok(failure(refuse.model));
    }
    let model = Some(model.to_owned()).filter(|model| !model.is_empty());
    hand_over(&call, own, DelegateRequest { worker, kind: WorkerKind::Image, task: prompt.to_owned(), model, scope: WorkerScope::Uncommitted })
}

pub(super) async fn list_workers(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    Ok(json_text(&call.api.list_workers(own)))
}

pub(super) async fn stop_worker(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let id = call.string("id");
    Ok(if call.api.stop_worker(own, id) { text("stopped") } else { failure((st().workers.refuse.no_worker)(id)) })
}

/// The number a tool gives, as a number or as the words of one ("#12").
fn pull_request_number(value: &Value) -> Option<u64> {
    let number = value.as_f64().or_else(|| trim(value.as_str()?.strip_prefix('#').unwrap_or(value.as_str()?)).parse().ok())?;
    (number.fract() == 0.0 && number > 0.0).then_some(number as u64)
}

pub(super) async fn link(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let url = trim(call.string("url"));
    let asked = if url.is_empty() { pull_request_number(call.arg("number")).map(PullRequestAsked::Number) } else { Some(PullRequestAsked::Url(url.to_owned())) };
    let Some(asked) = asked else { return Ok(failure(st().forges.no_target)) };
    Ok(json_text(&call.api.link_pull_request(own, asked, call.arg("watch").as_bool() != Some(false)).await?))
}

pub(super) async fn watch(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let url = trim(call.string("url"));
    if url.is_empty() {
        return Ok(failure(st().forges.not_apull_request));
    }
    match call.api.watch_pull_request(own, url, true) {
        Some(watched) if !watched.watched => Ok(failure(st().forges.ended)),
        Some(watched) => Ok(json_text(&watched)),
        // not linked yet: linked to be watched
        None => Ok(json_text(&call.api.link_pull_request(own, PullRequestAsked::Url(url.to_owned()), true).await?)),
    }
}

pub(super) async fn unwatch(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let stopped = call.api.watch_pull_request(own, trim(call.string("url")), false).is_some();
    Ok(if stopped { text(st().forges.unwatched) } else { failure(st().forges.not_linked) })
}

pub(super) async fn send_file(call: ToolCall<'_>) -> ToolResult {
    let bot = match call.caller {
        Caller::Messenger(bot) => bot.clone(),
        _ => chosen_bot(call.api, call.args.get("bot"))?,
    };
    call.api.send_file(&bot, call.string("path"), call.string("caption")).await?;
    Ok(text("sent"))
}
