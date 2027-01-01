//! shared/triggers.ts, the pure parts that read a trigger: what an edit sends is checked here as the server checks it.

use serde_json::{Map, Value};

use super::cron::is_cron;
use super::js;
use super::once;
use super::providers::is_worker_cli;
use super::scripts::parse_trigger_script;
use super::teams::is_team_id;
use crate::protocol::{AccountsBrowser, Effort, PermissionMode, RunPlace, SpawnedPolicy, TriggerInput, TriggerKind, TriggerRestrict, TriggerScript, WorkerCli};

/// Why a trigger does not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerError {
    Invalid,
    Name,
    Folder,
    Prompt,
    Cron,
    Role,
    Model,
    Effort,
    Mode,
    Rules,
    MayStart,
    Team,
    Restrict,
    OwnServer,
    Script,
}

impl TriggerError {
    /// The word the page's texts are filed under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Name => "name",
            Self::Folder => "folder",
            Self::Prompt => "prompt",
            Self::Cron => "cron",
            Self::Role => "role",
            Self::Model => "model",
            Self::Effort => "effort",
            Self::Mode => "mode",
            Self::Rules => "rules",
            Self::MayStart => "mayStart",
            Self::Team => "team",
            Self::Restrict => "restrict",
            Self::OwnServer => "ownServer",
            Self::Script => "script",
        }
    }
}

/// The MCP servers Snowkite gives its sessions itself, their testers' aside.
const OWN_SERVERS: [&str; 4] = ["open-space", "playwright", "shared-browser", "claude-in-chrome"];
const DEFAULT_SPAWNED: &str = "close";

pub const MAX_TRIGGERS: usize = 200;

pub const MAX_TRIGGER_NAME: usize = 60;

pub const MAX_TRIGGER_PROMPT: usize = 20_000;

pub const MAX_HOOK_RUNS: u32 = 20;

pub const MAX_ALLOW_RULES: usize = 40;

/// The highest caps a trigger takes: a run's dollars and minutes.
pub const MAX_RUN_COST: f64 = 1000.0;

pub const MAX_RUN_MINUTES: f64 = 24.0 * 60.0;

/// In `TriggerRestrict.plugins`: every plugin turned on in the user's ~/.claude/settings.json, read when a run starts.
pub const ALL_PLUGINS: &str = "*";

/// The most names a restriction list takes.
pub const MAX_RESTRICTED: usize = 50;

/// The fields compared between two versions, in the order they are listed; `enabled` is not one.
const COMPARED: [&str; 28] = [
    "name",
    "cwd",
    "prompt",
    "kind",
    "cron",
    "role",
    "model",
    "effort",
    "permissionMode",
    "remote",
    "browser",
    "account",
    "allowedTools",
    "mayStart",
    "launchChoices",
    "team",
    "messengers",
    "notifyDone",
    "maxCost",
    "maxMinutes",
    "catchUp",
    "once",
    "spawned",
    "restrict",
    "provider",
    "script",
    "atOnce",
    "runIn",
];

shape! {
    /// A role's name as Claude Code names its file: nothing that leaves the folder.
    pub fn is_role_name = r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,63}$"
}

shape!(fn is_rule_shape = r"^[A-Za-z][A-Za-z0-9_-]{0,99}(\([^()\n]{1,200}\))?$");

shape! {
    /// A model of Claude Code: an alias, a full id, or a local model's "name:tag" (an Ollama or LM Studio account).
    fn is_model_name = r"^[A-Za-z0-9][A-Za-z0-9._:\[\]-]{0,79}$"
}

shape! {
    /// A model of another agent: its own ids, such as "provider/model" or "name:tag".
    pub(super) fn is_agent_model_name = r"^[A-Za-z0-9][A-Za-z0-9._:/@\[\]-]{0,79}$"
}

shape!(fn is_plugin_name = r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}@[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$");

shape! {
    /// An MCP server's name: "jira", "plugin:ecc:chrome-devtools", "claude.ai Gmail".
    fn is_server_name = r"^[A-Za-z0-9_.:@-](?:[A-Za-z0-9_ .:@-]{0,98}[A-Za-z0-9_.:@-])?$"
}

shape! {
    /// A CLAUDE.md to leave out: an absolute path or glob, or a glob of any folder ("**/CLAUDE.md"), on one line.
    fn is_claude_md = r"^(?:/|[A-Za-z]:[\\/]|\*\*/)\P{Cc}{1,499}$"
}

shape! {
    /// A skill's name as Claude Code lists it: "deploy", or with its namespace, "anthropic-skills:pdf".
    fn is_skill_name = r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}(?::[A-Za-z0-9_][A-Za-z0-9_.-]{0,99})?$"
}

shape! {
    /// A built-in tool's name ("Workflow"): no rule ("Bash(rm *)"), glob, list nor MCP tool.
    fn is_tool_name = r"^[A-Z][A-Za-z0-9]{0,99}$"
}
shape!(fn is_tester_server = r"^tester-(browser|shared)-[0-9]+$");

pub fn spawned_policy_of(value: &Value) -> Option<SpawnedPolicy> {
    value.as_str().filter(|word| matches!(*word, "close" | "hide" | "keep")).map(SpawnedPolicy::from)
}

fn object_of(input: &TriggerInput) -> Map<String, Value> {
    match serde_json::to_value(input) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// The fields of two versions that differ, `enabled` aside (turning a trigger on or off is no new version).
pub fn changed_fields(before: &TriggerInput, after: &TriggerInput) -> Vec<&'static str> {
    let (before, after) = (object_of(before), object_of(after));
    COMPARED.into_iter().filter(|&key| before.get(key) != after.get(key)).collect()
}

/// A Claude Code permission rule: a tool, and what it applies to between brackets.
pub fn is_allow_rule(rule: &str) -> bool {
    // the 200 between the brackets are UTF-16 units
    is_rule_shape(rule) && rule.split_once('(').is_none_or(|(_, inside)| js::len(inside) <= 201)
}

/// `text.split(/\n|,(?![^(]*\))/)`: at each new line, and at each comma that is not between brackets.
fn split_rules(text: &str) -> impl Iterator<Item = &str> {
    let between_brackets = |rest: &str| rest.find(['(', ')']).is_some_and(|at| rest[at..].starts_with(')'));
    let mut start = 0;
    let cuts = text.match_indices(['\n', ',']).filter(move |&(at, mark)| mark == "\n" || !between_brackets(&text[at + 1..])).map(|(at, _)| at);
    cuts.chain([text.len()]).map(move |end| {
        let piece = &text[start..end];
        start = end + 1;
        piece
    })
}

/// The rules from a list or from text (one per line or separated by commas), without repeats; `None` when one does not fit.
pub fn parse_allow_rules(raw: &Value) -> Option<Vec<String>> {
    let items: Vec<&str> = match raw {
        Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
        Value::String(text) => split_rules(text).collect(),
        _ => return None,
    };
    let rules = once(items.into_iter().map(js::trim).filter(|rule| !rule.is_empty()).map(str::to_owned));
    (rules.len() <= MAX_ALLOW_RULES && rules.iter().all(|rule| is_allow_rule(rule))).then_some(rules)
}

pub fn no_restrict() -> TriggerRestrict {
    TriggerRestrict { plugins: Vec::new(), mcp_servers: Vec::new(), claude_md: Vec::new(), skills: Vec::new(), auto_memory_off: false, tools: Vec::new() }
}

/// The MCP servers Snowkite gives its sessions itself (its own, their browsers, their testers'): a run needs them.
pub fn is_own_server(name: &str) -> bool {
    OWN_SERVERS.contains(&name) || is_tester_server(name)
}

/// Whether a restriction turns anything off.
pub fn is_restricted(restrict: &TriggerRestrict) -> bool {
    let TriggerRestrict { plugins, mcp_servers, claude_md, skills, auto_memory_off, tools } = restrict;
    !(plugins.is_empty() && mcp_servers.is_empty() && claude_md.is_empty() && skills.is_empty() && tools.is_empty()) || *auto_memory_off
}

/// A trigger's restrictions from outside, over `base` for a key left out; the error when one does not fit: an unknown key,
/// a wrong type, a name empty, malformed or too long, too many names, a server of Snowkite's own.
pub fn parse_restrict(raw: &Value, base: &TriggerRestrict) -> Result<TriggerRestrict, TriggerError> {
    const KEYS: [&str; 6] = ["plugins", "mcpServers", "claudeMd", "skills", "autoMemoryOff", "tools"];
    let raw = raw.as_object().filter(|raw| raw.keys().all(|key| KEYS.contains(&key.as_str()))).ok_or(TriggerError::Restrict)?;
    let list = |key: &str, kept: &[String], fits: fn(&str) -> bool| {
        let Some(given) = raw.get(key) else { return Ok(kept.to_vec()) };
        let given = given.as_array().filter(|given| given.len() <= MAX_RESTRICTED).ok_or(TriggerError::Restrict)?;
        let names: Option<Vec<String>> = given.iter().map(|name| name.as_str().filter(|name| fits(name)).map(str::to_owned)).collect();
        names.map(once).ok_or(TriggerError::Restrict)
    };
    let restrict = TriggerRestrict {
        plugins: list("plugins", &base.plugins, |name| name == ALL_PLUGINS || is_plugin_name(name))?,
        mcp_servers: list("mcpServers", &base.mcp_servers, is_server_name)?,
        claude_md: list("claudeMd", &base.claude_md, is_claude_md)?,
        skills: list("skills", &base.skills, is_skill_name)?,
        auto_memory_off: raw.get("autoMemoryOff").map_or(Some(base.auto_memory_off), Value::as_bool).ok_or(TriggerError::Restrict)?,
        tools: list("tools", &base.tools, is_tool_name)?,
    };
    if restrict.mcp_servers.iter().any(|name| is_own_server(name)) {
        return Err(TriggerError::OwnServer);
    }
    Ok(restrict)
}

/// What a new trigger starts from.
pub fn default_trigger() -> TriggerInput {
    TriggerInput {
        name: String::new(),
        cwd: String::new(),
        prompt: String::new(),
        kind: TriggerKind::Cron,
        cron: "0 8 * * 1-5".to_owned(),
        enabled: true,
        role: String::new(),
        model: String::new(),
        effort: Effort::default(),
        permission_mode: PermissionMode::Auto,
        remote: true,
        browser: AccountsBrowser::default(),
        account: String::new(),
        allowed_tools: Vec::new(),
        may_start: Vec::new(),
        launch_choices: false,
        team: String::new(),
        at_once: None,
        run_in: None,
        messengers: Vec::new(),
        notify_done: true,
        max_cost: 0.0,
        max_minutes: 0,
        catch_up: false,
        once: false,
        spawned: SpawnedPolicy::from(DEFAULT_SPAWNED),
        restrict: no_restrict(),
        provider: None,
        script: None,
    }
}

/// `^[a-z0-9-]{0,24}$`: `ACCOUNT_ID` of shared/protocol.ts.
pub(super) fn is_account_id(id: &str) -> bool {
    id.len() <= 24 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// `EFFORTS` of shared/protocol.ts; `None` when the word is none of them.
pub(super) fn effort_word(word: &str) -> Option<Effort> {
    Some(Effort::from(word)).filter(|effort| !matches!(effort, Effort::Other(_)))
}

/// `isPermissionMode` of shared/protocol.ts.
pub(super) fn permission_mode(word: &str) -> Option<PermissionMode> {
    Some(PermissionMode::from(word)).filter(|mode| !matches!(mode, PermissionMode::Other(_)))
}

/// `Number(text)`, for a text already trimmed; NaN for what is no number, infinite ones included.
fn number_of(text: &str) -> f64 {
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => {
            let decimal = text.bytes().all(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte));
            return if decimal { text.parse().unwrap_or(f64::NAN) } else { f64::NAN };
        }
    };
    let digits = &text[2..];
    let number = digits.chars().try_fold(0.0, |number, digit| digit.to_digit(radix).map(|digit| number * f64::from(radix) + f64::from(digit)));
    number.filter(|_| !digits.is_empty()).unwrap_or(f64::NAN)
}

/// A number, or a text holding one, when it is finite.
fn finite(raw: &Value) -> Option<f64> {
    let number = match raw {
        Value::String(text) if !js::trim(text).is_empty() => number_of(js::trim(text)),
        other => other.as_f64()?,
    };
    number.is_finite().then_some(number)
}

/// A trigger's input from outside (the page, the MCP server, the file), over `base` for what is left out: the reason when
/// something does not fit. The folder is checked against the roots by the server, not here.
pub fn parse_trigger_input(raw: &Value, base: &TriggerInput) -> Result<TriggerInput, TriggerError> {
    use TriggerError as E;
    let raw = raw.as_object().ok_or(E::Invalid)?;
    let text = |key: &str, fallback: &str, max: usize| raw.get(key).and_then(Value::as_str).map_or_else(|| fallback.to_owned(), |text| js::head(js::trim(text), max));
    let flag = |key: &str, fallback: bool| raw.get(key).and_then(Value::as_bool).unwrap_or(fallback);
    // a cap given as text ("2.5") is taken too; anything else, or below zero, leaves it as it was
    let cap = |key: &str, fallback: f64, max: f64, step: f64| {
        let given = raw.get(key).and_then(finite).filter(|&number| number >= 0.0);
        given.map_or(fallback, |number| (js::round(number / step) * step).min(max))
    };
    let kind = raw.get("kind").and_then(Value::as_str).filter(|kind| matches!(*kind, "cron" | "webhook")).map_or_else(|| base.kind.clone(), TriggerKind::from);
    let mode = raw.get("permissionMode").map_or(Some(base.permission_mode.as_str()), Value::as_str);
    let mode = mode.and_then(permission_mode).ok_or(E::Mode)?;
    let allowed_tools = raw.get("allowedTools").map_or_else(|| Some(base.allowed_tools.clone()), parse_allow_rules).ok_or(E::Rules)?;
    let may_start = raw.get("mayStart").map_or_else(|| Some(base.may_start.clone()), parse_trigger_ids).ok_or(E::MayStart)?;
    let team = raw.get("team").map_or(Some(base.team.as_str()), Value::as_str);
    let team = team.filter(|team| team.is_empty() || is_team_id(team)).ok_or(E::Team)?;
    let messengers = raw.get("messengers").map_or_else(|| Some(base.messengers.clone()), parse_messenger_ids).ok_or(E::Invalid)?;
    // a trigger saved before efforts runs at the settings' one
    let effort = raw.get("effort").map_or(Some(base.effort.as_str()), Value::as_str).ok_or(E::Effort)?;
    let effort = if effort.is_empty() { Effort::default() } else { effort_word(effort).ok_or(E::Effort)? };
    let restrict = raw.get("restrict").map_or_else(|| Ok(base.restrict.clone()), |raw| parse_restrict(raw, &base.restrict))?;
    let provider = raw.get("provider").map_or_else(|| Ok(base.provider.clone()), provider_of)?;
    let script = script_of(raw.get("script"), base.script.as_ref())?;
    let browser = match raw.get("browser").and_then(Value::as_str) {
        Some(word @ ("shared" | "chrome")) => AccountsBrowser::from(word),
        Some("") => AccountsBrowser::default(),
        _ => base.browser.clone(),
    };
    let input = TriggerInput {
        name: text("name", &base.name, MAX_TRIGGER_NAME),
        cwd: text("cwd", &base.cwd, 1000),
        prompt: raw.get("prompt").and_then(Value::as_str).map_or_else(|| base.prompt.clone(), |prompt| js::head(prompt, MAX_TRIGGER_PROMPT)),
        cron: if kind == TriggerKind::Webhook {
            String::new()
        } else {
            let kept = if base.cron.is_empty() { &default_trigger().cron } else { &base.cron };
            js::squeeze(&text("cron", kept, 100))
        },
        kind,
        enabled: flag("enabled", base.enabled),
        role: text("role", &base.role, 64),
        model: text("model", &base.model, 80),
        effort,
        permission_mode: mode,
        remote: flag("remote", base.remote),
        browser,
        account: raw.get("account").and_then(Value::as_str).filter(|id| *id == "main" || is_account_id(id)).map_or_else(|| base.account.clone(), str::to_owned),
        allowed_tools,
        may_start,
        launch_choices: flag("launchChoices", base.launch_choices),
        team: team.to_owned(),
        messengers,
        notify_done: flag("notifyDone", base.notify_done),
        max_cost: cap("maxCost", base.max_cost, MAX_RUN_COST, 0.01),
        max_minutes: cap("maxMinutes", base.max_minutes as f64, MAX_RUN_MINUTES, 1.0) as u64,
        catch_up: flag("catchUp", base.catch_up),
        once: flag("once", base.once),
        spawned: raw.get("spawned").and_then(spawned_policy_of).unwrap_or_else(|| base.spawned.clone()),
        restrict,
        provider: provider.filter(|provider| !provider.is_empty()),
        script,
        at_once: at_once_of(raw.get("atOnce"), base.at_once),
        run_in: run_in_of(raw.get("runIn"), base.run_in.as_ref()),
    };
    let model_fits = if input.provider.is_some() { is_agent_model_name } else { is_model_name };
    // a script run alone starts no agent: it needs no first message, and a pipeline would be one
    let only = input.script.as_ref().is_some_and(|script| script.only);
    let checks = [
        (input.name.is_empty(), E::Name),
        (input.cwd.is_empty() && input.team.is_empty(), E::Folder),
        (only && !input.team.is_empty(), E::Script),
        (js::trim(&input.prompt).is_empty() && !only, E::Prompt),
        (input.kind == TriggerKind::Cron && !is_cron(&input.cron), E::Cron),
        (!input.role.is_empty() && !is_role_name(&input.role), E::Role),
        (!input.model.is_empty() && !model_fits(&input.model), E::Model),
    ];
    match checks.into_iter().find(|(failed, _)| *failed) {
        Some((_, error)) => Err(error),
        None => Ok(input),
    }
}

/// The bots a trigger reports to (`parseMessengerIds`, shared/messengers.ts): ten at most, each once.
fn parse_messenger_ids(raw: &Value) -> Option<Vec<String>> {
    let given = raw.as_array().filter(|ids| ids.len() <= 10)?;
    let ids: Option<Vec<String>> = given.iter().map(|id| id.as_str().filter(|id| is_team_id(id)).map(str::to_owned)).collect();
    ids.map(once)
}

/// Trigger ids from outside, without repeats (whether each names a trigger is the server's to check); `None` when one
/// does not fit.
fn parse_trigger_ids(raw: &Value) -> Option<Vec<String>> {
    let given = raw.as_array().filter(|ids| ids.len() <= MAX_TRIGGERS)?;
    let ids: Option<Vec<String>> = given.iter().map(|id| id.as_str().filter(|id| is_trigger_id(id)).map(str::to_owned)).collect();
    ids.map(once)
}

/// `^[a-z0-9]{8,32}$`, as the ids of the pipelines.
pub fn is_trigger_id(id: &str) -> bool {
    is_team_id(id)
}

/// Where each run works from outside, `new` being the plain one; else `kept`.
fn run_in_of(raw: Option<&Value>, kept: Option<&RunPlace>) -> Option<RunPlace> {
    match raw.and_then(Value::as_str) {
        Some("worktree") => Some(RunPlace::Worktree),
        Some("same") => Some(RunPlace::Same),
        Some("new") => None,
        _ => kept.cloned(),
    }
}

/// A webhook trigger's runs at once from outside, a number or text holding one, kept within bounds; else `kept`.
fn at_once_of(raw: Option<&Value>, kept: Option<u64>) -> Option<u64> {
    let given = raw.and_then(finite).map(|number| js::round(number).clamp(1.0, f64::from(MAX_HOOK_RUNS)) as u64);
    given.or(kept).filter(|at_once| *at_once != 0)
}

/// A trigger's script from outside: left out, `kept`; null removes it; the error when it does not fit.
fn script_of(raw: Option<&Value>, kept: Option<&TriggerScript>) -> Result<Option<TriggerScript>, TriggerError> {
    match raw {
        None => Ok(kept.cloned()),
        Some(Value::Null) => Ok(None),
        Some(raw) => parse_trigger_script(raw).map(Some).ok_or(TriggerError::Script),
    }
}

/// The agent a run works on from outside: '' or "claude" for Claude Code (`None`), an agent of shared/providers.ts, or
/// the error when it names none.
pub fn provider_of(raw: &Value) -> Result<Option<WorkerCli>, TriggerError> {
    match raw {
        Value::Null => Ok(None),
        Value::String(cli) if cli.is_empty() || cli == "claude" => Ok(None),
        Value::String(cli) if is_worker_cli(cli) => Ok(Some(cli.clone())),
        _ => Err(TriggerError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn hook() -> TriggerInput {
        TriggerInput { name: "Hook".into(), cwd: "/work/app".into(), prompt: "Handle it.".into(), kind: TriggerKind::Webhook, ..default_trigger() }
    }

    fn json_of<T: serde::Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("JSON")
    }

    /// `hook` as JSON, with these fields over it.
    fn hook_with(fields: Value) -> Value {
        let mut raw = json_of(&hook());
        for (key, value) in fields.as_object().expect("fields") {
            raw[key] = value.clone();
        }
        raw
    }

    fn at_once(value: Value, base: &TriggerInput) -> Option<u64> {
        parse_trigger_input(&hook_with(json!({ "atOnce": value })), base).expect("a trigger").at_once
    }

    /// is a number, or text holding one, rounded and kept between 1 and 20
    #[test]
    fn at_once_is_a_number_kept_within_bounds() {
        let read: Vec<_> =
            [json!(5), json!("7"), json!(" 12 "), json!(1.5), json!(0), json!(-4), json!(21), json!(1000)].into_iter().map(|value| at_once(value, &hook())).collect();
        assert_eq!(read, [5, 7, 12, 2, 1, 1, 20, 20].map(Some));
    }

    /// keeps what the trigger had for anything else, and stays absent when it had none
    #[test]
    fn at_once_keeps_what_the_trigger_had_for_anything_else() {
        let eight = TriggerInput { at_once: Some(8), ..hook() };
        // NaN and Infinity are null in JSON
        for value in [json!("x"), json!(""), json!("  "), json!(null), json!(true), json!([4]), json!("Infinity"), json!("nan")] {
            assert_eq!(at_once(value.clone(), &eight), Some(8), "{value}");
            assert_eq!(at_once(value.clone(), &hook()), None, "{value}");
        }
        assert_eq!(parse_trigger_input(&json_of(&hook()), &eight).expect("a trigger").at_once, Some(8), "left out");
        assert!(!json_of(&parse_trigger_input(&json_of(&hook()), &default_trigger()).expect("a trigger")).as_object().expect("an object").contains_key("atOnce"));
    }

    /// where each run works: a known word, the plain one being no word, else what the trigger had
    #[test]
    fn a_run_works_where_the_trigger_says() {
        let read = |value: Value, base: &TriggerInput| parse_trigger_input(&hook_with(json!({ "runIn": value })), base).expect("a trigger").run_in;
        let same = TriggerInput { run_in: Some(RunPlace::Same), ..hook() };
        assert_eq!((read(json!("worktree"), &hook()), read(json!("same"), &hook())), (Some(RunPlace::Worktree), Some(RunPlace::Same)));
        assert_eq!((read(json!("new"), &same), read(json!("elsewhere"), &same)), (None, Some(RunPlace::Same)));
        assert!(!json_of(&hook()).as_object().expect("an object").contains_key("runIn"));
        assert_eq!(changed_fields(&hook(), &same), ["runIn"]);
    }

    /// is a change like the others, kept in the history
    #[test]
    fn a_change_of_at_once_is_kept_in_the_history() {
        assert_eq!(changed_fields(&hook(), &TriggerInput { at_once: Some(5), ..hook() }), ["atOnce"]);
    }

    #[test]
    fn leaves_turning_on_or_off_out_of_the_changes_and_lists_the_others_in_order() {
        let other = TriggerInput { enabled: false, name: "Other".into(), max_cost: 2.0, restrict: TriggerRestrict { auto_memory_off: true, ..no_restrict() }, ..hook() };
        assert_eq!(changed_fields(&hook(), &other), ["name", "maxCost", "restrict"]);
    }

    /// A field added to a trigger must be compared too, or its change is not kept in the history.
    #[test]
    fn compares_every_field_of_a_trigger_but_enabled() {
        let script = parse_trigger_script(&json!({ "command": "x" }));
        let full = TriggerInput { provider: Some("codex".into()), at_once: Some(2), run_in: Some(RunPlace::Same), script, ..hook() };
        let mut fields: Vec<String> = object_of(&full).keys().filter(|key| *key != "enabled").cloned().collect();
        let mut compared = COMPARED.map(str::to_owned).to_vec();
        fields.sort();
        compared.sort();
        assert_eq!(fields, compared);
    }

    fn input(fields: Value) -> Result<TriggerInput, TriggerError> {
        let mut raw = json!({ "name": "News", "cwd": "/work/app", "prompt": "Read them." });
        for (key, value) in fields.as_object().expect("fields") {
            raw[key] = value.clone();
        }
        parse_trigger_input(&raw, &default_trigger())
    }

    fn parsed(fields: Value) -> TriggerInput {
        input(fields.clone()).unwrap_or_else(|error| panic!("{fields}: {error:?}"))
    }

    #[test]
    fn fills_a_new_trigger_with_the_defaults() {
        assert_eq!(
            json_of(&parsed(json!({ "unknown": 1 }))),
            json!({ "name": "News", "cwd": "/work/app", "prompt": "Read them.", "kind": "cron", "cron": "0 8 * * 1-5", "enabled": true, "role": "", "model": "", "effort": "",
                "permissionMode": "auto", "remote": true, "browser": "", "account": "", "allowedTools": [], "mayStart": [], "launchChoices": false, "team": "", "messengers": [],
                "notifyDone": true, "maxCost": 0.0, "maxMinutes": 0, "catchUp": false, "once": false, "spawned": "close",
                "restrict": { "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false } })
        );
    }

    #[test]
    fn keeps_what_is_left_out_or_of_the_wrong_type() {
        let base = TriggerInput { account: "work".into(), browser: AccountsBrowser::Chrome, remote: false, spawned: SpawnedPolicy::Hide, max_cost: 3.0, ..hook() };
        let read =
            parse_trigger_input(&json!({ "name": 3, "account": "Not One", "browser": "safari", "remote": "yes", "spawned": "other", "maxCost": -1, "kind": "daily" }), &base)
                .expect("a trigger");
        let base = TriggerInput { cron: String::new(), ..base }; // a webhook has no line of its own
        assert_eq!(read, base);
        assert_eq!(
            parse_trigger_input(&json!({ "browser": "", "account": "" }), &base).expect("a trigger"),
            TriggerInput { browser: AccountsBrowser::default(), account: String::new(), ..base }
        );
    }

    #[test]
    fn trims_cuts_and_rounds_what_is_typed() {
        let read = parsed(
            json!({ "name": format!("  {}  ", "n".repeat(70)), "prompt": "  as written  ", "cron": " 0\t8  * *\n1 ", "maxCost": " 2.555 ", "maxMinutes": 2.5, "model": " opus[1m] " }),
        );
        assert_eq!((read.name.len(), read.prompt.as_str(), read.cron.as_str(), read.model.as_str()), (MAX_TRIGGER_NAME, "  as written  ", "0 8 * * 1", "opus[1m]"));
        assert_eq!((read.max_cost, read.max_minutes), ((256.0 * 0.01), 3));
        assert_eq!(parsed(json!({ "maxCost": 1e9, "maxMinutes": "0x10" })).max_cost, MAX_RUN_COST);
        assert_eq!(parsed(json!({ "maxMinutes": "0x10" })).max_minutes, 16);
        assert_eq!(parsed(json!({ "kind": "webhook", "cron": "* * * * *" })).cron, "");
    }

    #[test]
    fn says_why_a_trigger_does_not_fit() {
        use TriggerError as E;
        let refused = [
            (json!({ "permissionMode": "bypassPermissions" }), E::Mode),
            (json!({ "permissionMode": null }), E::Mode),
            (json!({ "allowedTools": ["Bash(a\nb)"] }), E::Rules),
            (json!({ "allowedTools": null }), E::Rules),
            (json!({ "mayStart": ["short"] }), E::MayStart),
            (json!({ "team": "Nope" }), E::Team),
            (json!({ "team": 1 }), E::Team),
            (json!({ "messengers": "x" }), E::Invalid),
            (json!({ "effort": "huge" }), E::Effort),
            (json!({ "effort": null }), E::Effort),
            (json!({ "restrict": { "other": [] } }), E::Restrict),
            (json!({ "restrict": { "mcpServers": ["playwright"] } }), E::OwnServer),
            (json!({ "provider": "other" }), E::Invalid),
            (json!({ "script": "ls" }), E::Script),
            (json!({ "name": "  " }), E::Name),
            (json!({ "cwd": "" }), E::Folder),
            (json!({ "prompt": " \n" }), E::Prompt),
            (json!({ "cron": "* * *" }), E::Cron),
            (json!({ "role": "../x" }), E::Role),
            (json!({ "model": "a b" }), E::Model),
            (json!({ "model": "openai/x" }), E::Model),
        ];
        for (fields, error) in refused {
            assert_eq!(input(fields.clone()), Err(error), "{fields}");
        }
        for raw in [json!(null), json!([]), json!("x")] {
            assert_eq!(parse_trigger_input(&raw, &hook()), Err(E::Invalid), "{raw}");
        }
        assert_eq!(parsed(json!({ "provider": "codex", "model": "openai/x" })).provider.as_deref(), Some("codex"));
        assert_eq!(parsed(json!({ "cwd": "", "team": "abcdefgh12" })).team, "abcdefgh12");
        let base = TriggerInput { provider: Some("codex".into()), ..hook() };
        assert_eq!(parse_trigger_input(&json!({ "provider": "claude" }), &base).map(|read| read.provider), Ok(None));
    }

    #[test]
    fn reads_permission_rules_from_a_list_or_from_text() {
        assert_eq!(parse_allow_rules(&json!("Edit, Bash(git add a,b)\n\n Read ,Edit")), Some(vec!["Edit".into(), "Bash(git add a,b)".into(), "Read".into()]));
        assert_eq!(parse_allow_rules(&json!(["  Edit ", 3, "", "mcp__open-space__run_trigger"])), Some(vec!["Edit".into(), "mcp__open-space__run_trigger".into()]));
        assert_eq!(parse_allow_rules(&json!([])), Some(Vec::new()));
        for bad in [
            json!(1),
            json!(null),
            json!({}),
            json!(["1Edit"]),
            json!("Bash()"),
            json!(format!("Bash({})", "😀".repeat(101))),
            json!(["Bash((a))"]),
            json!((0..41).map(|at| format!("R{at}")).collect::<Vec<_>>()),
        ] {
            assert_eq!(parse_allow_rules(&bad), None, "{bad}");
        }
        assert!(parse_allow_rules(&json!(format!("Bash({})", "😀".repeat(100)))).is_some());
    }

    #[test]
    fn reads_restrictions_over_those_it_had() {
        let excluded = |tools: Value, base: &TriggerRestrict| parse_restrict(&json!({ "tools": tools }), base);
        let with = excluded(json!(["Workflow", "CronCreate", "Workflow"]), &no_restrict()).expect("tools");
        assert_eq!(with.tools, ["Workflow", "CronCreate"]);
        assert!(is_restricted(&with), "tools alone restrict");
        assert_eq!(parse_restrict(&json!({}), &with).map(|read| read.tools), Ok(with.tools.clone()), "left out keeps them");
        assert_eq!(excluded(json!([]), &with), Ok(no_restrict()), "an empty list clears them");
        for bad in [
            json!(["Bash(rm *)"]),
            json!(["mcp__x__y"]),
            json!(["Cron*"]),
            json!(["A,B"]),
            json!([""]),
            json!(["workflow"]),
            json!([format!("A{}", "a".repeat(100))]),
            json!(vec!["Bash"; MAX_RESTRICTED + 1]),
            json!("Bash"),
            json!(null),
        ] {
            assert_eq!(excluded(bad.clone(), &no_restrict()), Err(TriggerError::Restrict), "{bad}");
        }
        // a restriction saved before tools reads and is written back as it was
        let saved = json!({ "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": true });
        let read: TriggerRestrict = serde_json::from_value(saved.clone()).expect("saved before tools");
        assert_eq!(serde_json::to_value(&read).expect("JSON"), saved);
        let base = TriggerRestrict { plugins: vec!["a@b".into()], auto_memory_off: true, ..no_restrict() };
        let read = parse_restrict(&json!({ "claudeMd": ["/a/CLAUDE.md", "**/CLAUDE.md", "C:\\x", "/a/CLAUDE.md"], "skills": ["pdf", "anthropic-skills:pdf"], "mcpServers": ["claude.ai Gmail", "plugin:ecc:chrome-devtools"] }), &base).expect("restrictions");
        assert_eq!((read.plugins.clone(), read.claude_md.len(), read.auto_memory_off), (vec!["a@b".to_owned()], 3, true));
        assert_eq!(
            parse_restrict(&json!({ "plugins": ["*"], "autoMemoryOff": false }), &base).map(|read| (read.plugins, read.auto_memory_off)),
            Ok((vec![ALL_PLUGINS.to_owned()], false))
        );
        for bad in [
            json!(null),
            json!([]),
            json!({ "other": [] }),
            json!({ "plugins": "a@b" }),
            json!({ "plugins": ["a"] }),
            json!({ "plugins": null }),
            json!({ "claudeMd": ["relative/CLAUDE.md"] }),
            json!({ "claudeMd": ["/a\nb"] }),
            json!({ "skills": ["é"] }),
            json!({ "autoMemoryOff": 1 }),
            json!({ "mcpServers": ["x "] }),
            json!({ "skills": vec!["s"; MAX_RESTRICTED + 1] }),
        ] {
            assert_eq!(parse_restrict(&bad, &base), Err(TriggerError::Restrict), "{bad}");
        }
        for own in ["open-space", "playwright", "shared-browser", "claude-in-chrome", "tester-browser-1", "tester-shared-12"] {
            assert_eq!(parse_restrict(&json!({ "mcpServers": [own] }), &base), Err(TriggerError::OwnServer), "{own}");
        }
        assert!(!is_own_server("tester-browser-") && !is_own_server("tester-other-1"));
        assert!(is_restricted(&base) && !is_restricted(&no_restrict()));
    }

    /// is kept when left out, removed with null, and refused when it does not fit
    #[test]
    fn a_script_is_kept_when_left_out_and_removed_with_null() {
        let with_script = parsed(json!({ "script": { "command": "check-news", "give": true } }));
        assert_eq!(json_of(&with_script.script), json!({ "command": "check-news", "minutes": 10, "keys": [], "cwd": "", "give": true }));
        assert_eq!(parse_trigger_input(&json!({}), &with_script).expect("a trigger").script, with_script.script);
        assert_eq!(parse_trigger_input(&json!({ "script": null }), &with_script).expect("a trigger").script, None);
        assert_eq!(parsed(json!({})).script, None);
        for script in [json!("check-news"), json!({ "command": "" }), json!({ "command": "x", "only": "yes" })] {
            assert_eq!(input(json!({ "script": script })), Err(TriggerError::Script), "{script}");
        }
    }

    /// alone needs no first message, and starts no pipeline
    #[test]
    fn a_script_alone_needs_no_first_message() {
        let only = json!({ "command": "backup", "only": true });
        assert_eq!(parsed(json!({ "prompt": "", "script": only })).prompt, "");
        assert_eq!(input(json!({ "prompt": "", "script": { "command": "backup" } })), Err(TriggerError::Prompt));
        assert_eq!(input(json!({ "script": only, "team": "abcdefgh12" })), Err(TriggerError::Script));
    }

    /// counts among the changed fields
    #[test]
    fn a_script_counts_among_the_changed_fields() {
        assert_eq!(changed_fields(&parsed(json!({})), &parsed(json!({ "script": { "command": "x" } }))), ["script"]);
    }
}
