//! External agents, pull requests and files.

use serde_json::Value;
use shared::types::{CheckStatus, WorkerKind};

use crate::agents::acp::types::WorkerScope;
use crate::agents::tasks::registry::parse_delegate;
use crate::automation::watch::session_agent::is_model_name;
use crate::base::text::trim;
use crate::claude::stream::result_card::{ResultRefusal, read_result};
use crate::git::words::words as git_words;
use crate::i18n::st;
use crate::mcp::server::{Caller, CardRefused, DelegateRequest, PullRequestAsked, ToolCall, ToolResult, chosen_bot, failure, json_text, text};

/// Hands work to an external agent for the calling session.
fn hand_over(call: &ToolCall<'_>, own: &str, request: DelegateRequest) -> ToolResult {
    Ok(json_text(&call.api.delegate(own, request)?))
}

pub(super) async fn delegate(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let request = parse_delegate(call.args)?;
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

/// What the agent is told of a card not shown.
fn card_refusal(why: &ResultRefusal) -> &'static str {
    let words = &st().triggers.mcp.result;
    match why {
        ResultRefusal::NoTitle => words.no_title,
        ResultRefusal::NoItems => words.no_items,
        ResultRefusal::TooMany => words.too_many,
        ResultRefusal::NotVisual => words.not_visual,
        ResultRefusal::OneCard => words.one_card,
        ResultRefusal::NotFound => words.not_found,
        ResultRefusal::NoProof => words.no_proof,
        ResultRefusal::SameImage => words.same_image,
    }
}

pub(super) async fn show_result(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let request = match read_result(&Value::Object(call.args.clone())) {
        Ok(request) => request,
        Err(why) => return Ok(failure(card_refusal(&why))),
    };
    let shown = match call.api.show_result(own, request).await? {
        Ok(shown) => shown,
        Err(CardRefused::Refused(why)) => return Ok(failure(card_refusal(&why))),
        Err(CardRefused::Missing(files)) => return Ok(failure(format!("{} {}", st().triggers.mcp.result.not_found, files.join(", ")))),
    };
    let doubtful: Vec<String> = shown.iter().filter(|check| check.status != CheckStatus::Passed).map(|check| format!("{} ({})", check.command, check.status.as_str())).collect();
    Ok(text(if doubtful.is_empty() {
        "shown".to_owned()
    } else {
        format!("shown; checks not passed: {}. unseen: not run by you, or its exit code was hidden by a pipe or \";\"; stale: files changed since", doubtful.join(", "))
    }))
}

pub(super) async fn pull_request_points(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let url = trim(call.string("url"));
    if url.is_empty() {
        return Ok(failure(git_words().points.no_url));
    }
    let kept = call.api.report_points(own, url, call.arg("points"))?;
    Ok(if kept == 0 { failure(git_words().points.none) } else { text((git_words().points.kept)(kept)) })
}

pub(super) async fn review_points(call: ToolCall<'_>) -> ToolResult {
    let Some(own) = call.own_id() else { return call.unknown() };
    let kept = call.api.report_review(own, trim(call.string("url")), call.arg("points")).await?;
    Ok(text((git_words().points.kept)(kept)))
}
