//! server/session-agent.ts: which agent, model and permission mode a session started through the MCP (create_session)
//! really gets, and what to tell the caller when it is not what it asked: an agent that cannot start is refused, a model
//! it does not offer falls back on its default with a note.

use fancy_regex::Regex;
use shared::types::{AccountInfo, Effort, PermissionMode, SessionInfo, WorkerCli, WorkerModel};
use std::sync::LazyLock;

use crate::base::text;
use crate::i18n::st;

/// An agent a session may run on besides Claude.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionAgent {
    pub cli: WorkerCli,
    pub name: String,
    /// why it cannot start one now, None when it can
    pub refusal: Option<String>,
    pub models: Vec<WorkerModel>,
    pub model: String,
    /// Claude Code's efforts its own effort option takes, as it last said (none: unknown, or it has no such option)
    pub efforts: Option<Vec<Effort>>,
}

/// The most models of one agent a tool's answer lists: OpenCode may offer hundreds.
const MODELS_LISTED: usize = 30;

/// Claude Code's own names for a model.
static CLAUDE_ALIAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:default|best|opusplan|opus|sonnet|haiku|fable)(?:\[1m\])?$").expect("a pattern"));
/// server/workers/registry.ts isModelName
static MODEL_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.:/-]{0,99}$").expect("a pattern"));

/// Whether a CLI can take this model name after its model flag: never read as an option of its own.
pub fn is_model_name(model: &str) -> bool {
    MODEL_NAME.is_match(model).unwrap_or(false)
}

fn same(one: &str, other: &str) -> bool {
    text::trim(one).to_lowercase() == text::trim(other).to_lowercase()
}

/// The agent a tool names by its id or its name; None for Claude. The error says who is ready.
pub fn find_session_agent<'a>(agents: &'a [SessionAgent], query: &str) -> Result<Option<&'a SessionAgent>, String> {
    if same(query, "claude") || same(query, "claude code") {
        return Ok(None);
    }
    if let Some(agent) = agents.iter().find(|agent| same(agent.cli.as_str(), query)) {
        return Ok(Some(agent));
    }
    let mut named = agents.iter().filter(|agent| same(&agent.name, query));
    match (named.next(), named.next()) {
        (Some(agent), None) => Ok(Some(agent)),
        _ => Err((st().triggers.mcp.unknown_agent)(query, &ready_agents(agents))),
    }
}

pub fn ready_agents(agents: &[SessionAgent]) -> Vec<String> {
    let ready = agents.iter().filter(|agent| agent.refusal.is_none()).map(|agent| agent.cli.as_str().to_owned());
    std::iter::once("claude".to_owned()).chain(ready).collect()
}

/// What to ask for, and what to tell the caller about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelPick {
    pub model: Option<String>,
    pub note: Option<String>,
}

impl ModelPick {
    fn model(model: &str) -> Self {
        Self { model: Some(model.to_owned()), note: None }
    }
    fn note(note: String) -> Self {
        Self { model: None, note: Some(note) }
    }
}

pub fn listed_models(models: &[WorkerModel]) -> Vec<String> {
    models.iter().take(MODELS_LISTED).map(|model| model.id.clone()).collect()
}

/// The model asked of an agent: by its id or name, its default when it does not offer it; kept as asked while its list
/// is unknown.
pub fn agent_model_pick(agent: &SessionAgent, asked: &str) -> ModelPick {
    if asked.is_empty() {
        return ModelPick::default();
    }
    let found = agent.models.iter().find(|model| same(&model.id, asked)).or_else(|| agent.models.iter().find(|model| same(&model.name, asked)));
    if let Some(found) = found {
        return ModelPick::model(&found.id);
    }
    if !agent.models.is_empty() || !is_model_name(asked) {
        return ModelPick::note((st().triggers.mcp.agent_model_fallback)(&agent.name, asked, &agent.model, &listed_models(&agent.models)));
    }
    ModelPick { model: Some(asked.to_owned()), note: Some((st().triggers.mcp.agent_model_unchecked)(&agent.name, asked)) }
}

/// The model asked of Claude Code: an alias, one it lists or a Claude model's name; else the default. An API account's
/// service has its own names, kept as asked.
pub fn claude_model_pick(asked: &str, known: &[String], account: Option<&AccountInfo>) -> ModelPick {
    if asked.is_empty() {
        return ModelPick::default();
    }
    let api = account.and_then(|account| Some((account, account.api.as_ref()?)));
    let of_api = api.iter().flat_map(|(_, api)| [&api.models.opus, &api.models.sonnet, &api.models.haiku]);
    if let Some(found) = known.iter().chain(of_api).find(|model| !model.is_empty() && same(model, asked)) {
        return ModelPick::model(found);
    }
    if CLAUDE_ALIAS.is_match(asked).unwrap_or(false) || asked.to_ascii_lowercase().contains("claude") {
        return ModelPick::model(asked);
    }
    if let Some((account, api)) = api {
        let name = if account.name.is_empty() { api.provider.as_str() } else { &account.name };
        return ModelPick { model: Some(asked.to_owned()), note: Some((st().triggers.mcp.agent_model_unchecked)(name, asked)) };
    }
    ModelPick::note((st().triggers.mcp.claude_model_fallback)(asked, known))
}

/// Whether a session comes from an automaton's run or a pipeline, itself or through the sessions they started.
pub fn from_automation(session: Option<&SessionInfo>) -> bool {
    session.is_some_and(|session| session.trigger.is_some() || session.team.is_some() || session.from_run)
}

pub fn mode_note(asked: &str, given: &PermissionMode) -> Option<String> {
    (!asked.is_empty() && asked != given.as_str()).then(|| (st().triggers.mcp.mode_lowered)(asked, given.as_str()))
}
