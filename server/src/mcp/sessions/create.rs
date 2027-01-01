//! create_session, and the accounts and agents it may name.

use serde_json::{Value, json};
use shared::accounts::app::KEPT_PLACES;
use shared::accounts::providers::is_built_in;
use shared::lists::list_sections::{place_session, section_name};
use shared::lists::tags::with_tags;
use shared::types::{AccountInfo, Effort, PermissionMode, Quota, SessionInfo};

use super::{find_section, known, no_such_section, one_tag};
use crate::agents::specs::agents::mode_from_session;
use crate::automation::watch::session_agent::{ModelPick, agent_model_pick, claude_model_pick, find_session_agent, from_automation, listed_models, mode_note, ready_agents};
use crate::automation::watch::spawned::spawned_policy;
use crate::base::json::{as_array, as_boolean};
use crate::base::text::trim;
use crate::i18n::st;
use crate::mcp::server::{Caller, SessionAgent, StartOptions, ToolCall, ToolResult, failure, find_account, json_text, mode_rank, said, spawned_mode, text};
use crate::sessions::session::Hold;
use crate::sessions::store::conversations::is_conversation_id;

/// The effort asked: none when left out or "".
fn asked_effort(call: &ToolCall<'_>) -> Result<Option<Effort>, String> {
    match call.args.get("effort") {
        None => Ok(None),
        Some(Value::String(asked)) if asked.is_empty() => Ok(None),
        Some(asked) => asked.as_str().map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_))).map(Some).ok_or_else(|| st().triggers.mcp.bad_effort.to_owned()),
    }
}

/// The agent of a call that names none, None for Claude: the user's default, or the caller's own from a run or a pipeline,
/// which chooses no other. What names something of Claude's stays on Claude while it is here.
fn usual_agent(call: &ToolCall<'_>, calling: Option<&SessionInfo>) -> Result<Option<SessionAgent>, String> {
    let (api, model) = (call.api, trim(call.string("model")));
    let of_claude = ["account", "resumeId"].iter().any(|key| !call.string(key).is_empty()) || claude_model_pick(model, &api.claude_models(), None).model.is_some();
    let on = match calling.filter(|_| from_automation(calling)) {
        Some(calling) => calling.provider.clone().unwrap_or_else(|| "claude".to_owned()),
        None if api.claude_found() && (of_claude || matches!(call.caller, Caller::Messenger(_))) => return Ok(None),
        None => api.usual_agent(),
    };
    let agents = api.session_agents();
    let Some(agent) = agents.iter().find(|agent| agent.cli == on) else { return Ok(None) };
    match &agent.refusal {
        Some(refusal) => Err((st().triggers.mcp.agent_not_ready)(refusal, &ready_agents(&agents))),
        None if !call.string("resumeId").is_empty() => Err((st().triggers.mcp.agent_no_resume)(&agent.name)),
        None => Ok(Some(agent.clone())),
    }
}

/// The agent `provider` names, None for Claude; the error says why it cannot start.
fn asked_agent(call: &ToolCall<'_>, calling: Option<&SessionInfo>) -> Result<Option<SessionAgent>, String> {
    let mcp = &st().triggers.mcp;
    let Some(provider) = call.args.get("provider").filter(|provider| provider.as_str() != Some("")) else { return usual_agent(call, calling) };
    if matches!(call.caller, Caller::Messenger(_)) || from_automation(calling) {
        return Err(mcp.session_provider_from_page.to_owned());
    }
    let agents = call.api.session_agents();
    let Some(agent) = find_session_agent(&agents, &said(Some(provider)))? else { return Ok(None) };
    if let Some(refusal) = &agent.refusal {
        return Err((mcp.agent_not_ready)(refusal, &ready_agents(&agents)));
    }
    if !call.string("resumeId").is_empty() {
        return Err((mcp.agent_no_resume)(&agent.name));
    }
    Ok(Some(agent.clone()))
}

/// What of the call only Claude Code takes, and `agent` leaves aside.
fn claude_only(call: &ToolCall<'_>, agent: &SessionAgent, effort: Option<&Effort>) -> Vec<String> {
    let given = |key: &str| call.args.get(key).is_some_and(|value| value.as_str() != Some("") && value.as_bool() != Some(false));
    let takes_it = effort.is_some_and(|effort| agent.efforts.as_ref().is_some_and(|efforts| efforts.contains(effort)));
    ["account", "effort", "remote"].into_iter().filter(|key| given(key) && !(*key == "effort" && takes_it)).map(str::to_owned).collect()
}

/// The tags asked, one or two words each.
fn asked_tags(call: &ToolCall<'_>) -> Vec<String> {
    let each: Vec<String> = as_array(call.arg("tags")).iter().filter_map(Value::as_str).map(one_tag).collect();
    with_tags(&[], &each.join(","))
}

fn non_empty(words: &str) -> Option<String> {
    Some(words.to_owned()).filter(|words| !words.is_empty())
}

pub(super) async fn create(call: ToolCall<'_>) -> ToolResult {
    let api = call.api;
    let calling = call.calling();
    let calling = calling.as_ref();
    let wanted = call.arg("section").as_str().map(section_name).unwrap_or_default();
    let sections = call.sections();
    let filed_in = find_section(&sections, &wanted);
    if !wanted.is_empty() && filed_in.is_none() {
        return no_such_section(&sections, &wanted);
    }
    let effort = asked_effort(&call)?;
    let agent = asked_agent(&call, calling)?;
    // a conversation's id names its files in the logs: anything else could name one outside them
    let resume_id = non_empty(call.string("resumeId"));
    if resume_id.as_deref().is_some_and(|id| !is_conversation_id(id)) {
        return Ok(failure((st().computer.bad_arguments)("create_session")));
    }
    let accounts = api.accounts();
    let chosen = match call.args.get("account").filter(|account| agent.is_none() && account.as_str() != Some("")) {
        Some(asked) => Some(find_account(&accounts.list, Some(asked))?),
        None => None,
    };
    let asked_model = trim(call.string("model"));
    let pick = match (&agent, call.own_id()) {
        (Some(agent), _) => agent_model_pick(agent, asked_model),
        (None, Some(_)) => {
            let account = chosen.as_ref().map_or(&accounts.default_id, |chosen| &chosen.id);
            claude_model_pick(asked_model, &api.claude_models(), accounts.list.iter().find(|each: &&AccountInfo| each.id == *account))
        }
        (None, None) => ModelPick { model: non_empty(asked_model), note: None },
    };
    let asked_mode = call.string("permissionMode");
    let fallback = api.settings().permission_mode;
    let within = spawned_mode(asked_mode, calling, &fallback);
    let mode = if within.is_empty() { fallback.as_str() } else { &within }.to_owned();
    let known_mode = Some(PermissionMode::from(mode.as_str())).filter(|mode| mode_rank(mode).is_some());
    let permission_mode = match (&agent, calling, known_mode) {
        (Some(agent), Some(_), Some(mode)) => mode_from_session(agent.cli.as_str(), mode).as_str().to_owned(),
        _ => within,
    };
    let claude_only = agent.as_ref().map(|agent| claude_only(&call, agent, effort.as_ref())).unwrap_or_default();
    let automated = from_automation(calling);
    // the last places are the user's: what a run starts stops short of them, as the runs do
    if automated && !api.place_for_run() {
        return Ok(failure((st().triggers.mcp.no_place_for_run)(f64::from(KEPT_PLACES))));
    }
    let afterwards = calling.map(|calling| {
        spawned_policy(Some(calling), &|id| api.triggers().into_iter().find(|each| each.id == id).map(|trigger| trigger.input.spawned), &|id| {
            api.team_runs().into_iter().find(|each| each.id == id)?.spawned
        })
    });
    let prompt = call.string("prompt");
    let prompt = match call.caller {
        Caller::Messenger(bot) => api.relay(bot, prompt),
        _ => prompt.to_owned(),
    };
    let cwd = non_empty(call.string("cwd")).or_else(|| api.caller_folder(call.caller)).unwrap_or_default();
    let session = api
        .start_session(StartOptions {
            account: chosen.map(|chosen| chosen.id),
            provider: agent.as_ref().map(|agent| agent.cli.clone()),
            from_run: automated,
            cwd,
            prompt,
            remote: as_boolean(call.arg("remote")) == Some(true),
            spawned_by: calling.map(|calling| calling.id.clone()),
            afterwards,
            name: non_empty(call.string("name")),
            model: pick.model.clone().filter(|model| !model.is_empty()),
            permission_mode: non_empty(&permission_mode),
            role: non_empty(call.string("role")),
            effort,
            isolate: call.arg("isolate").as_bool() == Some(true),
            resume_id,
        })
        .await?;
    let tags = asked_tags(&call);
    if !tags.is_empty() {
        api.set_tags(&session.id, &tags)?;
    }
    let filed_in = filed_in.map(|section| (section.id.clone(), section.name.clone()));
    if let Some((id, _)) = &filed_in {
        api.save_list_sections(place_session(&sections, &session.id, Some(id))).await?;
    }
    let asked_of_it = if asked_mode.is_empty() && agent.is_some() && calling.is_some() { &mode } else { asked_mode };
    let notes: Vec<String> = [
        pick.note,
        mode_note(asked_of_it, &session.permission_mode),
        agent.as_ref().filter(|_| !claude_only.is_empty()).map(|agent| (st().triggers.mcp.agent_ignored)(&agent.name, &claude_only)),
        agent.as_ref().filter(|agent| calling.is_some() && !is_built_in(agent.cli.as_str())).map(|agent| (st().triggers.mcp.agent_may_refuse)(&agent.name)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let provider = session.provider.as_ref().filter(|provider| !provider.is_empty());
    let model = match provider {
        Some(provider) => {
            let own = session.provider_models.as_ref().and_then(|models| models.get(provider.as_str())).filter(|model| !model.is_empty());
            own.cloned().or_else(|| agent.map(|agent| agent.model)).unwrap_or_default()
        }
        None => session.model.clone(),
    };
    Ok(json_text(&known(json!({
        "id": session.id,
        "name": session.name,
        "cwd": session.cwd,
        "provider": provider.map_or("claude", |provider| provider.as_str()),
        "model": if model.is_empty() { "default" } else { &model },
        "permissionMode": session.permission_mode,
        "account": provider.is_none().then(|| session.account.as_deref().filter(|account| !account.is_empty()).unwrap_or("main")),
        "notes": Some(notes).filter(|notes| !notes.is_empty()),
        "tags": Some(tags).filter(|tags| !tags.is_empty()),
        "section": filed_in.map(|(_, name)| name),
        "restsWhenDone": session.rest_when_done.then_some(true),
        "hidden": session.hidden.then_some(true),
    }))))
}

/// An account's last usage as an agent reads it: its five hours (null on a plan without them) and its fullest week.
fn usage_of(quota: Option<&Quota>) -> (Option<String>, Option<String>) {
    let percent = |utilization: f64| format!("{} %", (utilization * 100.0 + 0.5).floor());
    let weeks = quota.into_iter().flat_map(|quota| &quota.windows).filter(|window| window.name.starts_with("seven_day"));
    let week = weeks.map(|window| window.utilization.0).reduce(f64::max);
    (quota.and_then(|quota| quota.five_hour).map(|five| percent(five.0)), week.map(percent))
}

/// An agent of list_accounts, whose models are known once a session ran on it.
fn shown_agent(agent: &SessionAgent) -> Value {
    let mut shown = json!({ "kind": "agent", "id": agent.cli, "name": agent.name, "ready": agent.refusal.is_none() });
    match &agent.refusal {
        Some(refusal) => shown["why"] = json!(refusal),
        None => {
            let listed = listed_models(&agent.models);
            shown["defaultModel"] = json!(Some(&agent.model).filter(|model| !model.is_empty()));
            let more = agent.models.len() - listed.len();
            shown["models"] = json!(listed);
            if more > 0 {
                shown["moreModels"] = json!(more);
            }
        }
    }
    shown
}

pub(super) async fn accounts(call: ToolCall<'_>) -> ToolResult {
    let accounts = call.api.accounts();
    let sees_agents = *call.caller == Caller::External || call.calling().is_some_and(|calling| !from_automation(Some(&calling)));
    let agents = if sees_agents { call.api.session_agents() } else { Vec::new() };
    let row = |each: &AccountInfo| {
        let (five_hours, week) = usage_of(each.quota.as_ref());
        let mut row = json!({
            "id": if each.id.is_empty() { "main" } else { &each.id },
            "name": if each.name.is_empty() { "main" } else { &each.name },
            "email": each.account.email,
            "plan": each.account.plan,
            "signedIn": each.account.logged_in,
            "default": each.id == accounts.default_id,
            "fiveHourUsage": five_hours,
            "weekUsage": week,
        });
        if let Some(api) = &each.api {
            row["provider"] = json!(api.provider);
            row["models"] = json!(api.models);
            row["spentThisMonth"] = json!(each.spent.map_or(json!(0), |spent| json!(spent)));
            row["monthlyBudget"] = json!(Some(api.budget).filter(|budget| budget.0 != 0.0));
        }
        row
    };
    let rows: Vec<Value> = accounts.list.iter().map(row).chain(agents.iter().map(shown_agent)).collect();
    Ok(json_text(&rows))
}

pub(super) async fn switch_account(call: ToolCall<'_>) -> ToolResult {
    let account = find_account(&call.api.accounts().list, call.args.get("account"))?;
    let target = call.session(call.target_id())?;
    if call.of_another(&target) {
        return Ok(failure(st().triggers.mcp.not_yours));
    }
    if !call.api.set_account(&target.id, &account.id)? {
        return Ok(failure(st().sessions.other_models));
    }
    let Some(held) = call.api.account_waits(&target.id) else { return Ok(text(format!("switching to {}: the next message starts on it", account.label))) };
    let what = match held {
        Hold::Subagents => "its sub-agents",
        Hold::Background => "its background work",
        Hold::Wakeup => "its planned wake-up",
    };
    Ok(text(format!("switching to {}: it waits for {what} to end, until then its messages go to the account it was on", account.label)))
}
