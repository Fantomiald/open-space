//! Running a tool: what a group of tools is given and answers, and the rules of server/src/mcp/ the groups share.

use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use serde_json::{Value, json};
use shared::types::{AccountInfo, PermissionMode, SessionInfo};

use super::{Caller, McpServer, OpenSpaceApi};
use crate::base::json::{Json, stringify_pretty};
use crate::base::text::trim;
use crate::i18n::st;

/// The whole result of a tool call (`content`, `isError`), or the words of what a method threw, answered as an error.
pub type ToolResult = Result<Value, String>;

/// One call of a tool the caller is given.
pub struct ToolCall<'a> {
    /// for a tool that runs another (with_approval)
    pub server: &'a McpServer,
    pub api: &'a dyn OpenSpaceApi,
    pub caller: &'a Caller,
    pub name: &'a str,
    pub args: &'a Json,
    /// the user said yes to it
    pub approved: bool,
}

/// The tools of one folder beside this one.
pub trait ToolGroup {
    /// Runs the tool when it is one of this group's; None lets the next group look.
    fn call<'a>(&'a self, call: ToolCall<'a>) -> Option<LocalBoxFuture<'a, ToolResult>>;
}

/// A tool's answer in words.
pub fn text(words: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": words.into() }] })
}

/// A tool's answer as indented JSON.
pub fn json_text(value: &impl Serialize) -> Value {
    text(stringify_pretty(value))
}

/// Errors a tool meets are answered as a tool result with isError, as MCP wants.
pub fn failure(message: impl Into<String>) -> Value {
    let mut answer = text(message);
    answer["isError"] = Value::Bool(true);
    answer
}

/// The session that calls, when the caller is one.
pub fn calling_session(api: &dyn OpenSpaceApi, caller: &Caller) -> Option<SessionInfo> {
    let Caller::Session(id) = caller else { return None };
    api.sessions().into_iter().find(|session| session.id == *id)
}

/// Whether the caller is a session running on another agent than Claude.
pub fn on_agent(api: &dyn OpenSpaceApi, caller: &Caller) -> bool {
    calling_session(api, caller).is_some_and(|session| session.provider.is_some_and(|provider| !provider.is_empty()))
}

/// What a session or a trigger's runs do, from the most cautious mode to the freest (None: a mode not known).
pub fn mode_rank(mode: &PermissionMode) -> Option<u8> {
    match mode {
        PermissionMode::Plan => Some(0),
        PermissionMode::Manual => Some(1),
        PermissionMode::AcceptEdits => Some(2),
        PermissionMode::Auto => Some(3),
        PermissionMode::Other(_) => None,
    }
}

/// The mode of a session another starts: as asked ("": the default, `fallback`), but never above the caller's own.
pub fn spawned_mode(asked: &str, calling: Option<&SessionInfo>, fallback: &PermissionMode) -> String {
    let known = mode_rank(&PermissionMode::from(asked));
    let Some(calling) = calling.filter(|_| asked.is_empty() || known.is_some()) else { return asked.to_owned() };
    let wanted = known.or_else(|| mode_rank(fallback));
    if wanted > mode_rank(&calling.permission_mode) { calling.permission_mode.as_str().to_owned() } else { asked.to_owned() }
}

/// Whether what a tool was given names something of Claude Code's: a model, an account, what its runs start without.
pub fn names_claude(fields: &Json) -> bool {
    ["model", "account"].iter().any(|key| fields.get(*key).and_then(Value::as_str).is_some_and(|word| !word.is_empty()))
        || fields.get("restrict").is_some_and(Value::is_object)
        || fields.get("ultracode").and_then(Value::as_bool) == Some(true)
}

/// The number of live sessions and of a webhook's runs at once are the user's: a session they talk to and the external
/// program change them, never what runs without them, nor what that started.
pub fn places_refusal(calling: Option<&SessionInfo>) -> Option<&'static str> {
    let without_the_user = calling.is_some_and(|session| session.trigger.is_some() || session.from_run || session.team.is_some());
    without_the_user.then(|| st().triggers.mcp.places_from_user)
}

#[derive(Debug, Clone, PartialEq)]
pub struct FoundAccount {
    pub id: String,
    pub label: String,
}

/// `String(value)`, for an error that names what was asked.
pub fn said(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::String(words)) => words.clone(),
        Some(Value::Array(items)) => items.iter().map(|item| if item.is_null() { String::new() } else { said(Some(item)) }).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
        Some(other) => other.to_string(),
    }
}

/// The account a tool names, by its id, name or email (any case), "main" for the main one; refused when it is not signed
/// in, or names none or several.
pub fn find_account(accounts: &[AccountInfo], query: Option<&Value>) -> Result<FoundAccount, String> {
    let wanted = query.and_then(Value::as_str).map(|query| trim(query).to_lowercase()).unwrap_or_default();
    let email = |account: &AccountInfo| account.account.email.clone().filter(|email| !email.is_empty());
    let label = |account: &AccountInfo| if account.name.is_empty() { email(account).unwrap_or_else(|| "main".to_owned()) } else { account.name.clone() };
    let is_wanted = |account: &&AccountInfo| {
        let id = if account.id.is_empty() { "main" } else { &account.id };
        !wanted.is_empty() && [Some(id), Some(account.name.as_str()), account.account.email.as_deref()].into_iter().flatten().any(|each| each.to_lowercase() == wanted)
    };
    let matches: Vec<&AccountInfo> = accounts.iter().filter(is_wanted).collect();
    let [found] = matches[..] else {
        let known: Vec<String> = accounts
            .iter()
            .map(|account| match email(account).filter(|_| !account.name.is_empty()) {
                Some(email) => format!("{} ({email})", label(account)),
                None => label(account),
            })
            .collect();
        let how = if matches.is_empty() { "No such account" } else { "Several accounts match" };
        return Err(format!("{how} \"{}\". Accounts: {}", said(query), known.join(", ")));
    };
    if !found.account.logged_in {
        return Err(format!("{} is not signed in: the user signs it in from Settings > Accounts", label(found)));
    }
    Ok(FoundAccount { id: found.id.clone(), label: label(found) })
}

/// A list's bots, named as the user knows them (name, @username) or by id; what is no list is left as it is. `Err`: the
/// name no bot goes by.
pub fn bot_ids(api: &dyn OpenSpaceApi, names: &Value) -> Result<Value, String> {
    let Value::Array(names) = names else { return Ok(names.clone()) };
    let bots = api.bots();
    let found = |name: &Value| {
        let typed = name.as_str().map(trim).unwrap_or_default();
        let wanted = typed.strip_prefix('@').unwrap_or(typed).to_lowercase();
        bots.iter()
            .find(|bot| name.as_str() == Some(&bot.id) || bot.name.to_lowercase() == wanted || bot.username.as_ref().is_some_and(|username| username.to_lowercase() == wanted))
            .map(|bot| Value::from(bot.id.clone()))
            .ok_or_else(|| said(Some(name)))
    };
    names.iter().map(found).collect::<Result<Vec<_>, _>>().map(Value::from)
}

/// The bot a session sends a file or a text to: the one named, or the only one. `Err`: the words of the refusal.
pub fn chosen_bot(api: &dyn OpenSpaceApi, name: Option<&Value>) -> Result<String, String> {
    let bots = api.bots();
    let known: Vec<String> = bots.iter().map(|bot| bot.name.clone()).collect();
    let Some(name) = name.filter(|name| name.as_str().is_some_and(|name| !name.is_empty())) else {
        return match &bots[..] {
            [only] => Ok(only.id.clone()),
            [] => Err(st().triggers.mcp.no_bot.to_owned()),
            _ => Err((st().triggers.mcp.which_bot)(&known)),
        };
    };
    match bot_ids(api, &json!([name])) {
        Ok(ids) => Ok(ids[0].as_str().unwrap_or_default().to_owned()),
        Err(unknown) => Err((st().triggers.mcp.unknown_bot)(&unknown, &known)),
    }
}
