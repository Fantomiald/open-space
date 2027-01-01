//! list_pipelines, create_pipeline, update_pipeline, launch_pipeline and pipeline_run.

use serde_json::{Value, json};
use shared::automation::teams::default_team;
use shared::types::{Effort, LaunchChoice, OrEmpty, PermissionMode, Team};

use super::rights::{run_may_launch, team_needs_approval};
use super::team_save::{member_lock, shown_team, team_from_tool};
use super::{agent_for, calling, cap_mode, filed, folder, in_team, is_run, needs_approval, relayed, string, tool_account};
use crate::base::json::{Json, as_array, stringify};
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{Caller, Listing, OpenSpaceApi, ToolCall, ToolResult, changed_pipeline, json_text, list_answer, short_pipeline, text};

/// The longest name of a run, as said back.
const RUN_NAME: i64 = 60;

pub(super) fn list(call: &ToolCall<'_>) -> ToolResult {
    let (api, calling) = (call.api, calling(call));
    let approval = |team: &Team| team_needs_approval(calling.as_ref(), team) && !calling.as_ref().is_some_and(|calling| run_may_launch(api, &calling.id, &team.id));
    let sections = api.settings().automation_sections;
    let whole = |team: &Team| {
        let mut row = filed(shown_team(team, &api.team_runs()), sections.as_ref(), &team.id);
        if approval(team) {
            row["needsApproval"] = json!(true);
        }
        row
    };
    let listing = Listing {
        tool: "list_pipelines",
        filter: None,
        left_out: "cwd, lead, members, their prompts and waits, last run and the other settings",
        short: &|team| filed(short_pipeline(team, approval(team)), sections.as_ref(), &team.id),
        whole: &whole,
    };
    Ok(list_answer(&api.teams(), call.args, *call.caller == Caller::External, &listing))
}

/// A saved pipeline: whole for the external program, else what changed; a new one says its folder, mode and agents.
fn saved(api: &dyn OpenSpaceApi, caller: &Caller, before: Option<&Team>, team: &Team) -> Value {
    let whole = shown_team(team, &api.team_runs());
    if *caller == Caller::External {
        return json_text(&whole);
    }
    let answer = match before {
        Some(before) => json!({ "id": team.id, "name": team.input.name, "changed": changed_pipeline(&shown_team(before, &[]), &whole) }),
        None => {
            let agents: Vec<&String> = team.input.members.iter().map(|member| &member.name).collect();
            json!({ "id": team.id, "name": team.input.name, "cwd": team.input.cwd, "permissionMode": team.input.permission_mode, "agents": agents })
        }
    };
    text(stringify(&answer))
}

/// The agents as a tool gives them, each account named read, and each mode of a new pipeline kept within the session's.
fn members_of(call: &ToolCall<'_>, capped: bool, fallback: &PermissionMode) -> Result<Vec<Value>, String> {
    let calling = calling(call);
    let accounts = call.api.accounts().list;
    let asked = call.args.get("members").map_or(&[][..], as_array).iter().filter_map(Value::as_object);
    asked
        .map(|member| {
            let mut member = member.clone();
            if let Some(account) = tool_account(&accounts, member.get("account"))? {
                member.insert("account".to_owned(), account.into());
            }
            if capped && member.contains_key("permissionMode") {
                let agent = agent_for(call.api, &member);
                cap_mode(&mut member, calling.as_ref(), fallback, &agent);
            }
            Ok(Value::Object(member))
        })
        .collect()
}

pub(super) async fn save(call: ToolCall<'_>) -> ToolResult {
    let (api, caller, args) = (call.api, call.caller, call.args);
    let said = &st().teams.mcp;
    let calling = calling(&call);
    if is_run(api, calling.as_ref()) || in_team(api, calling.as_ref()) {
        return Err(said.not_from_team.to_owned());
    }
    let external = *caller == Caller::External;
    if !external && args.contains_key("spawned") {
        return Err(st().triggers.mcp.spawned_from_page.to_owned());
    }
    let update = call.name == "update_pipeline";
    let base = update.then(|| api.teams().into_iter().find(|team| team.id == string(args, "id"))).flatten();
    if update && base.is_none() {
        return Err(st().teams.unknown.to_owned());
    }
    let session = matches!(caller, Caller::Session(_));
    if let Some(base) = base.as_ref().filter(|_| session) {
        let moved = args.get("cwd").is_some_and(|cwd| *cwd != base.input.cwd);
        let other_mode = args.get("permissionMode").is_some_and(|mode| mode != base.input.permission_mode.as_str());
        if moved || other_mode {
            return Err(said.locked.to_owned());
        }
    }
    if let Some(words) = member_lock(args, base.as_ref(), session).filter(|_| !external) {
        return Err(words.to_owned());
    }
    let account = tool_account(&api.accounts().list, args.get("account"))?;
    let capped = base.is_none() && session;
    let fallback = default_team().permission_mode;
    let members = members_of(&call, capped, &fallback)?;
    let mut given: Json = args.clone();
    if capped {
        cap_mode(&mut given, calling.as_ref(), &fallback, &api.usual_agent());
    }
    if args.get("members").is_some_and(Value::is_array) {
        given.insert("members".to_owned(), members.into());
    }
    let mut team = team_from_tool(&given, folder(&call), base.as_ref())?;
    if let Some(account) = account {
        team.insert("account".to_owned(), account.into());
    }
    match api.save_team(base.as_ref().map(|base| base.id.as_str()), team).await? {
        Ok(team) => Ok(saved(api, caller, base.as_ref(), &team)),
        Err(error) => Err(st().teams.errors.get(error.as_str()).unwrap_or(error.as_str()).to_owned()),
    }
}

/// This run's own model, effort or account for some of the agents, by first name.
fn choices_of(call: &ToolCall<'_>) -> Result<Vec<LaunchChoice>, String> {
    let accounts = call.api.accounts().list;
    let asked = call.args.get("members").map_or(&[][..], as_array).iter().filter_map(Value::as_object);
    asked
        .map(|each| {
            let account = tool_account(&accounts, each.get("account"))?.filter(|account| !account.is_empty());
            let effort = each.contains_key("effort").then(|| string(each, "effort"));
            Ok(LaunchChoice {
                name: string(each, "name").to_owned(),
                model: each.contains_key("model").then(|| string(each, "model").to_owned()),
                effort: effort.map(|word| OrEmpty(Some(word).filter(|word| !word.is_empty()).map(Effort::from))),
                account,
            })
        })
        .collect()
}

pub(super) async fn launch(call: ToolCall<'_>) -> ToolResult {
    let (api, args) = (call.api, call.args);
    let calling = calling(&call);
    if in_team(api, calling.as_ref()) {
        return Err(st().teams.mcp.not_from_team.to_owned());
    }
    let id = string(args, "id");
    let by_run = calling.as_ref().filter(|_| is_run(api, calling.as_ref())).map(|run| run.id.as_str());
    if by_run.is_some() && calling.as_ref().is_some_and(|run| run.permission_mode == PermissionMode::Plan) {
        return Err(st().triggers.mcp.pipeline_from_plan_run.to_owned());
    }
    let launched = api.teams().into_iter().find(|team| team.id == id);
    let listed = calling.as_ref().is_some_and(|calling| run_may_launch(api, &calling.id, id));
    if let Some(team) = launched.filter(|team| !call.approved && team_needs_approval(calling.as_ref(), team) && !listed) {
        return Err(needs_approval(&call, &team.input.name));
    }
    let account = tool_account(&api.accounts().list, args.get("account"))?.filter(|account| !account.is_empty());
    let choices = choices_of(&call)?;
    let asked = string(args, "task");
    let task = if asked.is_empty() { String::new() } else { relayed(&call, asked) };
    let run = api.launch_team(id, &task, account.as_deref(), choices, by_run).await?;
    match run.error.filter(|error| !error.is_empty()) {
        Some(error) => Err(error),
        None => Ok(json_text(&json!({ "runId": run.id, "leadSessionId": run.lead_session_id }))),
    }
}

pub(super) async fn act_on_run(call: ToolCall<'_>) -> ToolResult {
    let (api, args) = (call.api, call.args);
    let said = &st().triggers.mcp;
    if in_team(api, calling(&call).as_ref()) {
        return Err(st().teams.mcp.not_from_team.to_owned());
    }
    let id = string(args, "runId");
    if !api.team_runs().iter().any(|run| run.id == id) {
        return Err((st().teams.mcp.no_run)(id));
    }
    let action = string(args, "action");
    let renamed = trim(string(args, "name"));
    let known = ["stop", "halt", "continue", "reopen"].contains(&action);
    if !(known || action.is_empty()) || (action.is_empty() && renamed.is_empty()) {
        return Err(said.bad_action.to_owned());
    }
    if !renamed.is_empty() {
        api.rename_team_run(id, renamed).await?;
    }
    let done = match action {
        "stop" => api.stop_team_run(id).await.map(|()| true)?,
        "halt" => api.halt_team_run(id).await?,
        "continue" => api.continue_team_run(id).await?,
        "reopen" => api.reopen_team_run(id).await.map(|()| true)?,
        _ => true,
    };
    if !done {
        return Err(said.pipeline_nothing.to_owned());
    }
    let mut answer = json!({ "runId": id });
    if !action.is_empty() {
        answer["done"] = action.into();
    }
    if !renamed.is_empty() {
        answer["name"] = slice(renamed, 0, Some(RUN_NAME)).into();
    }
    Ok(json_text(&answer))
}
