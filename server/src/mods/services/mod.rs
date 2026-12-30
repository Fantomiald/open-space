//! What a mod's page asks of the service the user connected it to (the kit's OpenSpace.call): only the operations named
//! by each service, never an address or a query of the page's own. Jira by a key goes over https to the one site the user
//! gave, because Jira refuses a browser's calls. Linear and Sentry answer directly the page of a mod with a key of its own:
//! nothing of that goes through here. A mod given a connection of the Tools page has no key: its calls go through the tool.

mod asker;
pub mod fields;
pub mod github;
pub mod jira;
pub mod jira_account;
pub mod linear;
mod moves;
pub mod sentry;
#[cfg(test)]
mod tests;
mod work;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::Value;
use shared::accounts::mods::{GH_ACCOUNT, GLAB_ACCOUNT};
use shared::types::{Forge, ModAnswer, ModInfo, ModRefusal, ModService, WorkFailure, WorkItem};
use tokio::time::timeout;

use self::fields::TicketField;
use crate::base::json::Json;
use crate::git::changes::run::CliResult;
use crate::i18n::st;
use crate::tools::calls::{Reason, ToolCallError, ToolCalls};
use crate::tools::http::Web;

/// Why a call did not go through: nobody is connected (or the service refuses who asks), or anything else.
#[derive(Debug, Clone)]
pub struct ServiceError {
    pub reason: ModRefusal,
    pub message: String,
    /// the ids of the fields the service named in its refusal
    pub named: Vec<String>,
    /// what to fill before asking again
    pub fields: Vec<TicketField>,
    /// the HTTP status of a service asked directly
    pub status: Option<u16>,
}

impl ServiceError {
    pub fn failed(message: impl Into<String>) -> Self {
        Self { reason: ModRefusal::Failed, message: message.into(), named: Vec::new(), fields: Vec::new(), status: None }
    }

    pub fn disconnected() -> Self {
        Self { reason: ModRefusal::Disconnected, ..Self::failed(st().mods.services.disconnected) }
    }

    pub fn unreachable() -> Self {
        Self::failed(st().mods.services.unreachable)
    }

    pub fn unknown(operation: &str) -> Self {
        Self::failed((st().mods.services.unknown)(operation))
    }
}

/// What an operation gives, or why not.
pub type Answered = Result<Value, ServiceError>;

/// The connection's calls to its tool (tools/calls.rs).
pub(crate) trait ToolAccess {
    async fn names(&self) -> Result<Vec<String>, ToolCallError>;
    /// whether its tool `name` takes this argument
    async fn takes(&self, name: &str, argument: &str) -> Result<bool, ToolCallError>;
    async fn call(&self, name: &str, args: Value) -> Result<Value, ToolCallError>;
    /// like `call`, for what changes something: words back are no refusal
    async fn act(&self, name: &str, args: Value) -> Result<Value, ToolCallError>;
    /// what the tool allows is read again: the user may have signed in again since
    fn forget(&self);
}

/// A connection of the Tools page, for the services that ask their tool.
pub struct Connected {
    /// None while the Tools page is not ready
    pub calls: Option<ToolCalls>,
    pub connection: String,
}

impl Connected {
    fn ready(&self) -> Result<&ToolCalls, ToolCallError> {
        self.calls.as_ref().ok_or(ToolCallError { reason: Reason::Unreachable, message: String::new() })
    }
}

impl ToolAccess for Connected {
    async fn names(&self) -> Result<Vec<String>, ToolCallError> {
        self.ready()?.names(&self.connection).await
    }

    async fn takes(&self, name: &str, argument: &str) -> Result<bool, ToolCallError> {
        self.ready()?.takes(&self.connection, name, argument).await
    }

    async fn call(&self, name: &str, args: Value) -> Result<Value, ToolCallError> {
        self.ready()?.call(&self.connection, name, args, false).await
    }

    async fn act(&self, name: &str, args: Value) -> Result<Value, ToolCallError> {
        self.ready()?.call(&self.connection, name, args, true).await
    }

    fn forget(&self) {
        if let Some(calls) = &self.calls {
            calls.forget(&self.connection);
        }
    }
}

/// The request did not reach the service, or it did not answer whole.
#[derive(Debug, Clone, Copy)]
pub struct Unreachable;

pub struct Fetched {
    pub status: u16,
    /// Jira's `x-seraph-loginreason`
    pub login_reason: String,
    pub body: Option<Vec<u8>>,
}

/// One request over https, no redirect followed.
pub(crate) trait Fetch {
    async fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<Fetched, Unreachable>;
}

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ANSWER: usize = 8 * 1024 * 1024;

/// Over the server's own client, which follows no redirect and checks the certificate; no wait for ever, no answer too
/// large.
impl Fetch for Rc<Web> {
    async fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Result<Fetched, Unreachable> {
        let asked = async {
            let answer = Web::send(self, method, url, headers, body).await.map_err(|_| Unreachable)?;
            let (status, login_reason) = (answer.status, answer.header("x-seraph-loginreason").to_owned());
            let body = answer.read(MAX_ANSWER).await.ok_or(Unreachable)?;
            Ok(Fetched { status, login_reason, body: Some(body) })
        };
        timeout(TIMEOUT, asked).await.unwrap_or(Err(Unreachable))
    }
}

/// The `gh` command, when GitHub is on in the settings.
pub(crate) trait Gh {
    async fn run(&self, args: &[String]) -> Result<CliResult, ServiceError>;
}

/// What is read once in a while from a service and kept: the site of a Jira account, the fields that hold its points.
#[derive(Default)]
pub struct Kept {
    places: RefCell<HashMap<String, (Instant, jira_account::Place)>>,
    points: RefCell<HashMap<String, (Instant, Vec<String>)>>,
}

/// What the services are reached with.
pub(crate) trait Deps {
    type Tool: ToolAccess;
    type Web: Fetch;
    type Cli: Gh;

    fn env_of(&self, id: &str) -> Vec<(String, String)>;
    fn tool(&self, connection: &str) -> Self::Tool;
    fn web(&self) -> Self::Web;
    fn gh(&self) -> Self::Cli;
    /// what waits for the user on a forge; None when it is off in the settings
    async fn work(&self, forge: &Forge) -> Option<Result<(Vec<WorkItem>, Vec<WorkFailure>), String>>;
    fn kept(&self) -> Rc<Kept>;
}

async fn run(mod_: Option<&ModInfo>, operation: &str, args: &Json, deps: &impl Deps) -> Answered {
    let mod_ = mod_.filter(|mod_| mod_.connected).ok_or_else(ServiceError::disconnected)?;
    let connection = mod_.manifest.connection.as_ref();
    if let Some(uses) = &mod_.uses {
        match connection {
            Some(ModService::Github) if uses == GH_ACCOUNT && operation == work::WORK => return work::read(&Forge::Github, deps).await,
            Some(ModService::Gitlab) if uses == GLAB_ACCOUNT && operation == work::WORK => return work::read(&Forge::Gitlab, deps).await,
            Some(ModService::Gitlab) if uses == GLAB_ACCOUNT => return Err(ServiceError::unknown(operation)),
            Some(ModService::Github) if uses == GH_ACCOUNT => return github::Github::new(deps.gh()).run(operation, args).await,
            Some(ModService::Sentry) => return sentry::Sentry::new(deps.tool(uses)).run(operation, args).await,
            Some(ModService::Jira) => return jira_account::JiraAccount::new(uses, deps.tool(uses), deps.kept()).run(operation, args).await,
            Some(ModService::Linear) => return linear::Linear::new(deps.tool(uses)).run(operation, args).await,
            _ => {}
        }
    }
    match connection {
        Some(ModService::Jira) => jira::Jira::new(&deps.env_of(&mod_.id), deps.web(), deps.kept()).run(operation, args).await,
        _ => Err(ServiceError::disconnected()),
    }
}

/// What a mod's page or an agent is answered when it asks `operation` of the mod's service.
pub(crate) async fn call_service(mod_: Option<&ModInfo>, operation: &str, args: &Json, deps: &impl Deps) -> ModAnswer {
    match run(mod_, operation, args, deps).await {
        Ok(value) => ModAnswer { ok: true, value: Some(value), reason: None, message: None, fields: None },
        Err(error) => {
            let fields = error.fields.iter().filter_map(|field| serde_json::to_value(field).ok()).collect::<Vec<_>>();
            ModAnswer { ok: false, value: None, reason: Some(error.reason), message: Some(error.message), fields: (!fields.is_empty()).then_some(fields) }
        }
    }
}

// ── reading what a page gives and what a service answers ──

macro_rules! matches_pattern {
    ($pattern:literal, $text:expr) => {{
        static PATTERN: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| fancy_regex::Regex::new($pattern).expect("a pattern"));
        PATTERN.is_match($text).unwrap_or(false)
    }};
}
pub(crate) use matches_pattern;

/// A text field of an object, "" without it.
pub(crate) fn said<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A field of an object, null without it.
pub(crate) fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(crate) fn objects(value: &Value) -> impl Iterator<Item = &Value> {
    list(value).iter().filter(|each| each.is_object())
}

/// `text || null`
pub(crate) fn or_null(text: &str) -> Value {
    if text.is_empty() { Value::Null } else { text.into() }
}

/// A number as JavaScript writes it: no ".0" on a whole one.
pub(crate) fn number(value: f64) -> Value {
    serde_json::to_value(shared::types::Num(value)).unwrap_or_default()
}

/// The start of a text, `max` UTF-16 units at most: `slice(0, max)`.
pub(crate) fn start(text: &str, max: usize) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, char)| {
        units += char.len_utf16();
        units > max
    });
    end.map_or(text, |(at, _)| &text[..at])
}

/// Its spaces folded into one.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A text the page gave under `name`, of `max` units at most, trimmed; None when it is not one.
pub(crate) fn written<'a>(args: &'a Json, name: &str, max: usize) -> Option<&'a str> {
    let value = args.get(name)?.as_str()?;
    (!value.trim().is_empty() && value.encode_utf16().count() <= max).then(|| value.trim())
}

/// `args.text`, "" when none is given; None when it is not a text of `max` units at most.
pub(crate) fn optional_text(args: &Json, max: usize) -> Option<&str> {
    match args.get("text") {
        None => Some(""),
        Some(Value::String(text)) if text.is_empty() => Some(""),
        Some(_) => written(args, "text", max),
    }
}

/// The points asked for a ticket: a number from 0 to 10000, or null.
pub(crate) fn points(args: &Json) -> Option<Value> {
    let points = args.get("points")?;
    let fits = points.is_null() || points.as_f64().is_some_and(|points| (0.0..=10_000.0).contains(&points));
    fits.then(|| points.clone())
}
