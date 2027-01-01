//! Tools: triggers, pipelines, agents.
//!
//! The part of `callTool` for the triggers (and `with_approval`), the pipelines and their own agents, the
//! library's agents and roles, and the bots' `notify`, `follow_session` and `set_model`. Every other tool is in
//! `mcp/sessions`.
//!
//! What holds for all of them: a tool never widens rights, never writes, changes or moves a script, and what would start
//! with more rights than its caller's asks the user first ([`rights`]). A refusal is the `Err` of the tool, as what a method
//! threw is: both are answered to the agent as an error.

mod agents;
mod pipelines;
mod rights;
mod team_save;
mod teammates;
mod triggers;

#[cfg(test)]
mod tests;

use std::future::ready;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::automation::triggers::{APPROVED_TOOLS, WITH_APPROVAL};
use shared::lists::list_sections::section_holding;
use shared::types::{AccountInfo, ListSections, PermissionMode, SessionInfo};

use crate::agents::specs::agents::mode_from_session;
use crate::base::json::{Json, as_json, as_string};
use crate::i18n::st;
use crate::mcp::server::{Caller, OpenSpaceApi, ToolCall, ToolGroup, ToolResult, calling_session, find_account, mode_rank, names_claude, on_agent, spawned_mode};

pub struct AutomationTools;

impl ToolGroup for AutomationTools {
    fn call<'a>(&'a self, call: ToolCall<'a>) -> Option<LocalBoxFuture<'a, ToolResult>> {
        let done = |answer: ToolResult| ready(answer).boxed_local();
        Some(match call.name {
            "list_triggers" => done(triggers::list(&call)),
            "create_trigger" | "update_trigger" => triggers::save(call).boxed_local(),
            "delete_trigger" => triggers::delete(call).boxed_local(),
            "run_trigger" => triggers::run(call).boxed_local(),
            "list_pipelines" => done(pipelines::list(&call)),
            "create_pipeline" | "update_pipeline" => pipelines::save(call).boxed_local(),
            "launch_pipeline" => pipelines::launch(call).boxed_local(),
            "pipeline_run" => pipelines::act_on_run(call).boxed_local(),
            "pipeline_status" => done(teammates::status(&call)),
            "pipeline_say" => teammates::say(call).boxed_local(),
            "start_pipeline_agent" => teammates::start(call).boxed_local(),
            "pipeline_send_back" => teammates::send_back(call).boxed_local(),
            "pipeline_rename" => teammates::rename(call).boxed_local(),
            "pipeline_tag" => teammates::tag(call).boxed_local(),
            "pipeline_verdict" => teammates::verdict(call).boxed_local(),
            "pipeline_recruit" => teammates::recruit(call).boxed_local(),
            "list_agents" => done(agents::list(&call)),
            "create_agent" => agents::create(call).boxed_local(),
            "list_roles" => agents::roles(call).boxed_local(),
            "notify" => agents::notify(call).boxed_local(),
            "follow_session" => done(agents::follow(&call)),
            "set_model" => done(agents::set_model(&call)),
            WITH_APPROVAL => with_approval(call).boxed_local(),
            _ => return None,
        })
    }
}

/// Runs run_trigger, launch_pipeline or create_trigger, the user's yes given: Claude Code asks them before this tool runs,
/// showing the name, which must be the one of what the arguments are for.
async fn with_approval(call: ToolCall<'_>) -> ToolResult {
    let ToolCall { server, api, caller, name, args, .. } = call;
    if !matches!(caller, Caller::Session(_)) || on_agent(api, caller) {
        return Err(unknown_tool(name));
    }
    let wanted = APPROVED_TOOLS.into_iter().find(|known| args.get("tool").is_some_and(|tool| tool == known));
    let given = as_json(args.get("arguments").unwrap_or(&Value::Null));
    let id = |key: &str| given.get(key).and_then(Value::as_str);
    let target = wanted.and_then(|wanted| {
        if wanted == "run_trigger" {
            api.triggers().into_iter().find(|trigger| id("id") == Some(&trigger.id)).map(|trigger| trigger.input.name)
        } else {
            let team = if wanted == "create_trigger" { id("team") } else { id("id") };
            api.teams().into_iter().find(|each| team == Some(&each.id)).map(|team| team.input.name)
        }
    });
    let shown = args.get("name").and_then(Value::as_str);
    let (Some(wanted), Some(_)) = (wanted, target.filter(|target| shown == Some(target))) else {
        return Err(st().triggers.mcp.approval_fields.to_owned());
    };
    server.call_tool(caller, wanted, given, true).await
}

/// A row of a list with the user's section it is in.
fn filed(mut row: Value, sections: Option<&ListSections>, id: &str) -> Value {
    if let Some(section) = sections.and_then(|sections| section_holding(sections, id)) {
        row["section"] = json!(section.name);
    }
    row
}

fn unknown_tool(name: &str) -> String {
    (st().triggers.mcp.unknown_tool)(name)
}

/// `asString(args[key])`.
fn string<'a>(args: &'a Json, key: &str) -> &'a str {
    args.get(key).map_or("", |value| as_string(value, ""))
}

/// Whether two values say the same, `30` and `30.0` being one number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b))),
        _ => a == b,
    }
}

fn is_run(api: &dyn OpenSpaceApi, calling: Option<&SessionInfo>) -> bool {
    calling.is_some_and(|session| held_by(api, session, |held| held.trigger.is_some()))
}

fn in_team(api: &dyn OpenSpaceApi, calling: Option<&SessionInfo>) -> bool {
    calling.is_some_and(|session| held_by(api, session, |held| held.team.is_some()))
}

fn held_by(api: &dyn OpenSpaceApi, session: &SessionInfo, held: impl Fn(&SessionInfo) -> bool) -> bool {
    let known = api.sessions();
    let mut at = Some(session);
    for _ in 0..=known.len() {
        match at {
            Some(session) if session.trigger.is_some() || session.team.is_some() => return held(session),
            Some(session) if !session.from_run => return false,
            Some(session) => at = session.spawned_by.as_ref().and_then(|by| known.iter().find(|each| each.id == *by)),
            None => return true,
        }
    }
    true
}

/// The folder asked, else the calling session's.
fn folder(call: &ToolCall<'_>) -> String {
    let asked = string(call.args, "cwd");
    if asked.is_empty() { call.api.caller_folder(call.caller).unwrap_or_default() } else { asked.to_owned() }
}

/// A bot's words as its relay passes them on.
fn relayed(call: &ToolCall<'_>, words: &str) -> String {
    match call.caller {
        Caller::Messenger(bot) => call.api.relay(bot, words),
        _ => words.to_owned(),
    }
}

/// The words for a call that only the user's yes lets through, said as the calling session can get it.
fn needs_approval(call: &ToolCall<'_>, name: &str) -> String {
    let said = &st().triggers.mcp;
    if on_agent(call.api, call.caller) { (said.approval_in_app)(name) } else { (said.needs_approval)(name) }
}

/// The agent what a session creates works on: Claude when it names something of its own, else the user's.
fn agent_for(api: &dyn OpenSpaceApi, fields: &Json) -> String {
    if names_claude(fields) && api.claude_found() { "claude".to_owned() } else { api.usual_agent() }
}

/// A permission mode a session gives what it creates, capped at its own, and lower on an agent that does more in it; left
/// out when the default is within it.
fn cap_mode(fields: &mut Json, calling: Option<&SessionInfo>, fallback: &PermissionMode, agent: &str) {
    let Ok(asked) = fields.get("permissionMode").map_or(Ok(""), |asked| asked.as_str().ok_or(())).map(str::to_owned) else { return };
    let capped = spawned_mode(&asked, calling, fallback);
    let in_effect = if capped.is_empty() { fallback.clone() } else { PermissionMode::from(capped.as_str()) };
    let lowered = Some(mode_from_session(agent, in_effect.clone())).filter(|mode| agent != "claude" && mode_rank(&in_effect).is_some() && *mode != in_effect);
    let mode = lowered.map_or(capped, |mode| mode.as_str().to_owned());
    if mode.is_empty() {
        fields.shift_remove("permissionMode");
    } else {
        fields.insert("permissionMode".to_owned(), mode.into());
    }
}

/// An account as a tool gives it: "" (the default one) as is, else "main" or an added account's id; None when not given.
fn tool_account(accounts: &[AccountInfo], query: Option<&Value>) -> Result<Option<String>, String> {
    match query {
        None => Ok(None),
        Some(Value::String(word)) if word.is_empty() => Ok(Some(String::new())),
        query => {
            let found = find_account(accounts, query)?;
            Ok(Some(if found.id.is_empty() { "main".to_owned() } else { found.id }))
        }
    }
}

/// The session that calls, when the caller is one.
fn calling(call: &ToolCall<'_>) -> Option<SessionInfo> {
    calling_session(call.api, call.caller)
}
