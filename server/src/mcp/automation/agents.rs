//! The library's agents and the roles of a folder (list_agents, create_agent, list_roles), and what a bot is asked:
//! notify, follow_session, set_model.

use serde_json::{Value, json};
use shared::accounts::agents::parse_agent_fields;
use shared::accounts::messengers::{FOLLOW_MODES, MESSENGER_MODELS};
use shared::types::LibraryAgent;

use super::{calling, folder, in_team, is_run, string, unknown_tool};
use crate::base::text::trim;
use crate::i18n::st;
use crate::mcp::server::{Caller, ToolCall, ToolResult, chosen_bot, json_text, text};

/// An agent of the library as a tool shows it: not how it works.
fn shown(entry: &LibraryAgent) -> Value {
    let agent = &entry.agent;
    json!({ "id": agent.id, "name": agent.name, "role": agent.role, "model": agent.model, "skills": agent.skills, "preset": entry.preset })
}

pub(super) fn list(call: &ToolCall<'_>) -> ToolResult {
    Ok(json_text(&call.api.agents().iter().map(shown).collect::<Vec<_>>()))
}

pub(super) async fn create(call: ToolCall<'_>) -> ToolResult {
    let calling = calling(&call);
    if is_run(call.api, calling.as_ref()) || in_team(call.api, calling.as_ref()) {
        return Err(st().teams.mcp.not_from_team.to_owned());
    }
    let fields = parse_agent_fields(&Value::Object(call.args.clone())).ok_or_else(|| st().triggers.mcp.no_member.to_owned())?;
    match call.api.create_agent(fields).await? {
        Some(made) => Ok(json_text(&shown(&made))),
        None => Err(st().agents.too_many.to_owned()),
    }
}

pub(super) async fn roles(call: ToolCall<'_>) -> ToolResult {
    Ok(json_text(&call.api.roles(&folder(&call)).await?))
}

pub(super) async fn notify(call: ToolCall<'_>) -> ToolResult {
    let session = match call.caller {
        Caller::Session(id) => Some(id.as_str()),
        Caller::External => None,
        Caller::Messenger(_) => return Err(unknown_tool(call.name)),
    };
    let words = trim(string(call.args, "text"));
    if words.is_empty() {
        return Err(st().triggers.mcp.no_text.to_owned());
    }
    let bot = chosen_bot(call.api, call.args.get("bot"))?;
    call.api.notify(&bot, session, words).await?;
    Ok(text(if session.is_some() { "sent: their reply comes back to you as a message" } else { "sent" }))
}

pub(super) fn follow(call: &ToolCall<'_>) -> ToolResult {
    let Caller::Messenger(bot) = call.caller else { return Err(unknown_tool(call.name)) };
    let said = &st().triggers.mcp;
    let mode = FOLLOW_MODES.into_iter().find(|known| call.args.get("mode").is_some_and(|mode| mode == known.as_str())).ok_or_else(|| said.no_mode.to_owned())?;
    let id = string(call.args, "sessionId");
    if !call.api.sessions().iter().any(|session| session.id == id) {
        return Err((said.no_session)(id));
    }
    let answer = text(mode.as_str());
    call.api.follow(bot, id, mode);
    Ok(answer)
}

pub(super) fn set_model(call: &ToolCall<'_>) -> ToolResult {
    let Caller::Messenger(bot) = call.caller else { return Err(unknown_tool(call.name)) };
    let model = MESSENGER_MODELS.into_iter().find(|known| call.args.get("model").is_some_and(|model| model == known));
    let model = model.ok_or_else(|| st().triggers.mcp.unknown_model.to_owned())?;
    call.api.set_bot_model(bot, model);
    Ok(text(format!("{model} from the next message on")))
}
