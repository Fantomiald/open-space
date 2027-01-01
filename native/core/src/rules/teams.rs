//! shared/teams.ts, the pure parts that read a pipeline and keep its scripts: what an edit sends is checked here as the
//! server checks it. Where a pipeline run stands is with the state of the pipelines.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::js;
use super::once;
use super::providers::is_worker_cli;
use super::scripts::{parse_script, same_script};
use super::triggers::{
    effort_word, is_account_id, is_agent_model_name, is_restricted, is_role_name, no_restrict, parse_allow_rules, parse_restrict, permission_mode, spawned_policy_of,
};
use crate::protocol::{
    Effort, Finish, KoPolicy, LateAction, MemberStep, PermissionMode, PullRequestEvent, TeamInput, TeamLead, TeamLimit, TeamMember, TeamRecruit, TeamRunMember, TeamSpot, TeamWait,
    TriggerRestrict, WorkerCli,
};

pub const MAX_MEMBERS: usize = 12;
/// The most agents one member adds to its run, and how many when nothing is said.
pub const MAX_RECRUITS: u64 = 8;
pub const DEFAULT_RECRUITS: u64 = 4;
pub const MAX_RECRUIT_KOS: u64 = 3;
pub const MAX_TEAM_NAME: usize = 60;
pub const MAX_TEAM_PROMPT: usize = 8000;

/// Why a pipeline does not fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamError {
    Invalid,
    Name,
    Folder,
    Lead,
    Member,
    After,
    Cycle,
    Model,
    Effort,
    Mode,
    Command,
    TooMany,
    Role,
    Rules,
    Restrict,
    Script,
}

impl TeamError {
    /// The word the page's texts are filed under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Name => "name",
            Self::Folder => "folder",
            Self::Lead => "lead",
            Self::Member => "member",
            Self::After => "after",
            Self::Cycle => "cycle",
            Self::Model => "model",
            Self::Effort => "effort",
            Self::Mode => "mode",
            Self::Command => "command",
            Self::TooMany => "tooMany",
            Self::Role => "role",
            Self::Rules => "rules",
            Self::Restrict => "restrict",
            Self::Script => "script",
        }
    }
}

/// `^[a-z0-9]{8,32}$`, as the ids of the bots.
pub fn is_team_id(id: &str) -> bool {
    (8..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// `^[a-z0-9]{1,16}$`
pub fn is_member_id(id: &str) -> bool {
    (1..=16).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

shape!(pub fn is_command = r"^[A-Za-z0-9_-]+(?::[A-Za-z0-9_-]+)?$");
shape!(pub fn is_model_name = r"^[A-Za-z0-9][A-Za-z0-9._\[\]-]{0,79}$");

const DEFAULT_KO: &str = "halt";
pub const MAX_WAIT_MINUTES: u64 = 7 * 24 * 60;

/// `value[key]` as a trimmed text of `max` units at most; '' for anything else.
fn text_of(value: Option<&Value>, max: usize) -> String {
    value.and_then(Value::as_str).map_or_else(String::new, |text| js::head(js::trim(text), max))
}

fn optional(text: String) -> Option<String> {
    Some(text).filter(|text| !text.is_empty())
}

/// The effort asked: `Some(None)` when none is, `None` when the word is no effort.
fn effort_of(value: Option<&Value>) -> Option<Option<Effort>> {
    match value {
        None => Some(None),
        Some(Value::String(word)) if word.is_empty() => Some(None),
        Some(value) => value.as_str().and_then(effort_word).map(Some),
    }
}

pub fn ko_policy_of(value: Option<&Value>) -> KoPolicy {
    let word = value.and_then(Value::as_str);
    match word {
        Some(word @ ("halt" | "lead" | "continue")) => KoPolicy::from(word),
        _ => KoPolicy::from(DEFAULT_KO),
    }
}

fn spot_of(value: Option<&Value>) -> Option<TeamSpot> {
    let value = value?;
    let at = |key| value.get(key).and_then(Value::as_f64).map(|each| js::round(each.clamp(-20_000.0, 20_000.0)));
    Some(TeamSpot { x: at("x")?, y: at("y")? })
}

/// The strings of a list, each once.
fn ids(value: Option<&Value>) -> Vec<String> {
    once(value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned))
}

/// Whole minutes, from 1 to `MAX_WAIT_MINUTES`; `None` for what is no number.
fn minutes_of(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_f64).map(|minutes| js::round(minutes).clamp(1.0, MAX_WAIT_MINUTES as f64) as u64)
}

/// What a member waits for, from its `wait` or from the older `afterYou`.
pub fn wait_of(entry: &Value) -> Option<TeamWait> {
    let given = entry.get("wait").filter(|wait| wait.is_object());
    let after_you = entry.get("afterYou") == Some(&Value::Bool(true));
    let (raw, label) = match given {
        Some(raw) => (Some(raw), raw.get("label")),
        None if after_you => (None, entry.get("pause")),
        None => return None,
    };
    let label = optional(text_of(label, 60));
    let kind = raw.map_or(Some("you"), |raw| raw.get("kind").and_then(Value::as_str))?;
    let field = |key| raw.and_then(|raw| raw.get(key));
    match kind {
        "you" => Some(TeamWait::You { label }),
        "lead" => Some(TeamWait::Lead { label }),
        "delay" => minutes_of(field("minutes")).map(|minutes| TeamWait::Delay { minutes, label }),
        "pullRequest" => {
            let event = field("event").and_then(Value::as_str).filter(|event| matches!(*event, "opened" | "checksPassed" | "approved" | "merged"));
            Some(TeamWait::PullRequest {
                event: event.map_or(PullRequestEvent::Merged, PullRequestEvent::from),
                from: text_of(field("from"), 16),
                all: (field("all") == Some(&Value::Bool(true))).then_some(true),
                repo: optional(text_of(field("repo"), 200)),
                label,
            })
        }
        _ => None,
    }
}

fn limit_of(value: Option<&Value>) -> Option<TeamLimit> {
    let value = value?;
    let minutes = minutes_of(value.get("minutes"))?;
    let action = value.get("action").and_then(Value::as_str).filter(|action| matches!(*action, "notify" | "halt"));
    Some(TeamLimit { minutes, action: action.map_or(LateAction::Notify, LateAction::from) })
}

pub fn new_member_id(taken: &[String]) -> String {
    let mut ids = (1..).map(|count| format!("m{count}"));
    // one more id than is taken, so one is free
    ids.find(|id| !taken.contains(id)).unwrap_or_default()
}

/// The agent a pipeline names for its lead or a step: '' for the user's default agent (`None`), "claude" or an agent of
/// shared/providers.ts, or the error when it names none.
fn crew_provider_of(raw: Option<&Value>) -> Result<Option<WorkerCli>, TeamError> {
    match raw {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(cli)) if cli.is_empty() => Ok(None),
        Some(Value::String(cli)) if cli == "claude" || is_worker_cli(cli) => Ok(Some(cli.clone())),
        _ => Err(TeamError::Invalid),
    }
}

/// Whether these choices are Claude's: it is named, or nothing else is and a model, an account or options of its own are.
pub fn is_of_claude(provider: Option<&str>, model: &str, account: Option<&str>, restrict: Option<&TriggerRestrict>, ultracode: Option<bool>) -> bool {
    match provider {
        Some(provider) => provider == "claude",
        None => !model.is_empty() || account.is_some_and(|account| !account.is_empty()) || restrict.is_some() || ultracode == Some(true),
    }
}

/// The names a model may have there: an agent's own ids, else Claude's.
fn model_rule(provider: Option<&str>) -> fn(&str) -> bool {
    if provider.is_some_and(|provider| provider != "claude") { is_agent_model_name } else { is_model_name }
}

/// A pipeline from outside (the page, the MCP server, the file); the reason when something does not fit.
pub fn parse_team_input(raw: &Value) -> Result<TeamInput, TeamError> {
    use TeamError as E;
    let raw = raw.as_object().ok_or(E::Invalid)?;
    let empty = Map::new();
    let lead_raw = raw.get("lead").and_then(Value::as_object).unwrap_or(&empty);
    let effort = effort_of(lead_raw.get("effort")).ok_or(E::Effort)?;
    let account = |value: Option<&Value>| optional(text_of(value, 24)).filter(|id| id == "main" || is_account_id(id));
    let lead = TeamLead {
        name: text_of(lead_raw.get("name"), 40),
        prompt: prompt_of(lead_raw.get("prompt")),
        model: text_of(lead_raw.get("model"), 80),
        effort: effort.unwrap_or_default(),
        account: account(lead_raw.get("account")),
        spot: spot_of(lead_raw.get("spot")),
        upright_spot: spot_of(lead_raw.get("uprightSpot")),
        restrict: restriction_of(lead_raw.get("restrict"))?,
        provider: crew_provider_of(lead_raw.get("provider"))?,
    };
    let mode = raw.get("permissionMode").map_or(Some(PermissionMode::Auto), |mode| mode.as_str().and_then(permission_mode)).ok_or(E::Mode)?;
    let list = raw.get("members").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if list.len() > MAX_MEMBERS {
        return Err(E::TooMany);
    }
    let mut members: Vec<TeamMember> = Vec::with_capacity(list.len());
    for entry in list {
        let fields = entry.as_object().ok_or(E::Member)?;
        let taken: Vec<String> = members.iter().map(|member| member.id.clone()).collect();
        let given = text_of(fields.get("id"), 16);
        let id = if is_member_id(&given) && !taken.contains(&given) { given } else { new_member_id(&taken) };
        let mut member = match fields.get("script") {
            None | Some(Value::Null) => agent_of(entry, id)?,
            Some(script) => script_step_of(entry, script, id)?,
        };
        member.spot = spot_of(fields.get("spot"));
        member.upright_spot = spot_of(fields.get("uprightSpot"));
        if member.name.is_empty() {
            return Err(E::Member);
        }
        let fits = model_rule(member.provider.as_deref());
        let models = member.recruit.iter().flat_map(|recruit| &recruit.models);
        if models.chain([&member.model]).any(|model| !model.is_empty() && !fits(model)) {
            return Err(E::Model);
        }
        members.push(member);
    }
    if places_taken(&members) > MAX_MEMBERS {
        return Err(E::TooMany);
    }
    let mut names = HashSet::new();
    let all_names = std::iter::once(&lead.name).chain(members.iter().map(|member| &member.name));
    if !all_names.filter(|name| !name.is_empty()).all(|name| names.insert(name.to_lowercase())) {
        return Err(E::Member);
    }
    let known = |id: &String, other: &String| other != id && members.iter().any(|member| &member.id == other);
    if members.iter().any(|member| member.after.iter().chain(member.after_ko.iter().flatten()).any(|other| !known(&member.id, other))) {
        return Err(E::After);
    }
    let scripts: HashSet<String> = members.iter().filter(|member| member.script.is_some()).map(|member| member.id.clone()).collect();
    for at in 0..members.len() {
        let member = &members[at];
        let Some(TeamWait::PullRequest { from, .. }) = &member.wait else { continue };
        if !is_downstream(&members, from, &member.id) {
            let other = member.after.iter().find(|other| !scripts.contains(*other)).cloned().unwrap_or_default();
            if let Some(TeamWait::PullRequest { from, .. }) = &mut members[at].wait {
                *from = other;
            }
        }
    }
    // a script links no pull request: waiting for one of its would never end
    if members.iter().any(|member| matches!(&member.wait, Some(TeamWait::PullRequest { from, .. }) if from.is_empty() || scripts.contains(from))) {
        return Err(E::After);
    }
    if has_cycle(&members) {
        return Err(E::Cycle);
    }
    let input = TeamInput {
        name: text_of(raw.get("name"), MAX_TEAM_NAME),
        note: text_of(raw.get("note"), 120),
        cwd: text_of(raw.get("cwd"), 1000),
        permission_mode: mode,
        lead,
        members,
        start: spot_of(raw.get("start")),
        upright_start: spot_of(raw.get("uprightStart")),
        account: account(raw.get("account")),
        spawned: raw.get("spawned").and_then(spawned_policy_of),
    };
    let checks = [
        (input.name.is_empty(), E::Name),
        (input.cwd.is_empty(), E::Folder),
        (input.lead.name.is_empty(), E::Lead),
        (!input.lead.model.is_empty() && !model_rule(input.lead.provider.as_deref())(&input.lead.model), E::Model),
    ];
    match checks.into_iter().find(|(failed, _)| *failed) {
        Some((_, error)) => Err(error),
        None => Ok(input),
    }
}

fn prompt_of(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).map_or_else(String::new, |prompt| js::head(prompt, MAX_TEAM_PROMPT))
}

/// A member with nothing but its name, its job and its place in the flow: what a member of either kind says.
fn placed(entry: &Value, id: String) -> TeamMember {
    let after_ko = ids(entry.get("afterKo"));
    let on_ko = ko_policy_of(entry.get("onKo"));
    TeamMember {
        id,
        name: text_of(entry.get("name"), 40),
        agent: None,
        job: text_of(entry.get("job"), 60),
        command: String::new(),
        prompt: String::new(),
        model: String::new(),
        effort: Effort::default(),
        after: ids(entry.get("after")),
        after_any: (entry.get("afterAny") == Some(&Value::Bool(true))).then_some(true),
        wait: wait_of(entry),
        after_ko: Some(after_ko).filter(|after| !after.is_empty()),
        on_ko: Some(on_ko).filter(|policy| policy.as_str() != DEFAULT_KO),
        finish: None,
        limit: None,
        spot: None,
        upright_spot: None,
        role: None,
        cwd: None,
        script: None,
        allowed_tools: None,
        restrict: None,
        account: None,
        permission_mode: None,
        fast_mode: None,
        ultracode: None,
        provider: None,
        recruit: None,
        recruited_by: None,
    }
}

fn recruit_of(value: Option<&Value>) -> Option<TeamRecruit> {
    let value = value.filter(|value| value.is_object())?;
    let max = value.get("max").and_then(Value::as_f64).map_or(DEFAULT_RECRUITS, |max| js::round(max).clamp(1.0, MAX_RECRUITS as f64) as u64);
    let models = ids(value.get("models")).iter().map(|model| js::head(js::trim(model), 80)).filter(|model| !model.is_empty()).collect();
    Some(TeamRecruit { max, models, agent: optional(text_of(value.get("agent"), 40)) })
}

/// How many agents a pipeline may come to hold: its members, and those they may add.
pub fn places_taken(members: &[TeamMember]) -> usize {
    members.len() + members.iter().filter_map(|member| member.recruit.as_ref()).map(|recruit| recruit.max as usize).sum::<usize>()
}

/// Whether the user may go on without this member: one added during the run, that stopped before its part was done.
pub fn can_skip(members: &[TeamMember], live: &TeamRunMember) -> bool {
    let stuck = matches!(live.step, MemberStep::Blocked | MemberStep::Interrupted | MemberStep::Failed);
    stuck && members.iter().any(|member| member.id == live.member_id && member.recruited_by.is_some())
}

fn agent_of(entry: &Value, id: String) -> Result<TeamMember, TeamError> {
    let effort = effort_of(entry.get("effort")).ok_or(TeamError::Effort)?;
    let command = text_of(entry.get("command"), 100);
    let command = command.strip_prefix('/').unwrap_or(&command).to_owned();
    if !command.is_empty() && !is_command(&command) {
        return Err(TeamError::Command);
    }
    let mut member = TeamMember {
        command,
        prompt: prompt_of(entry.get("prompt")),
        model: text_of(entry.get("model"), 80),
        effort: effort.unwrap_or_default(),
        finish: (entry.get("finish").and_then(Value::as_str) == Some("verdict")).then_some(Finish::Verdict),
        limit: limit_of(entry.get("limit")),
        agent: optional(text_of(entry.get("agent"), 40)),
        recruit: recruit_of(entry.get("recruit")),
        ..placed(entry, id)
    };
    run_settings_of(entry, &mut member)?;
    Ok(member)
}

/// A script step has no session: nothing of what a session takes is kept, its script and its folder are.
fn script_step_of(entry: &Value, script: &Value, id: String) -> Result<TeamMember, TeamError> {
    let script = parse_script(script).ok_or(TeamError::Script)?;
    Ok(TeamMember { cwd: optional(text_of(entry.get("cwd"), 1000)), script: Some(script), ..placed(entry, id) })
}

/// Whether every script of `next` is the one the saved pipeline holds for that member: what a save from anywhere but the
/// page or a device with full access must be, since only the user writes a command.
pub fn keeps_scripts(saved: Option<&[TeamMember]>, next: &[TeamMember]) -> bool {
    let scripts: HashMap<&str, _> = saved.into_iter().flatten().map(|member| (member.id.as_str(), member.script.as_ref())).collect();
    next.iter().all(|member| same_script(member.script.as_ref(), scripts.get(member.id.as_str()).copied().flatten()))
}

/// What a session of the pipeline starts without, None when nothing.
fn restriction_of(raw: Option<&Value>) -> Result<Option<TriggerRestrict>, TeamError> {
    let restrict = raw.map(|raw| parse_restrict(raw, &no_restrict())).transpose().map_err(|_| TeamError::Restrict)?;
    Ok(restrict.filter(is_restricted))
}

/// A member's own run settings, as a trigger's; each left out when empty.
fn run_settings_of(entry: &Value, member: &mut TeamMember) -> Result<(), TeamError> {
    use TeamError as E;
    let role = text_of(entry.get("role"), 64);
    if !role.is_empty() && !is_role_name(&role) {
        return Err(E::Role);
    }
    let allowed_tools = entry.get("allowedTools").map_or_else(|| Some(Vec::new()), parse_allow_rules).ok_or(E::Rules)?;
    let restrict = restriction_of(entry.get("restrict"))?;
    member.permission_mode = match entry.get("permissionMode") {
        None => None,
        Some(Value::String(mode)) if mode.is_empty() => None,
        Some(mode) => Some(mode.as_str().and_then(permission_mode).ok_or(E::Mode)?),
    };
    member.provider = crew_provider_of(entry.get("provider"))?;
    member.role = optional(role);
    member.cwd = optional(text_of(entry.get("cwd"), 1000));
    member.allowed_tools = Some(allowed_tools).filter(|rules| !rules.is_empty());
    member.restrict = restrict;
    member.account = optional(text_of(entry.get("account"), 24)).filter(|id| id == "main" || is_account_id(id));
    member.fast_mode = (entry.get("fastMode") == Some(&Value::Bool(true))).then_some(true);
    member.ultracode = (entry.get("ultracode") == Some(&Value::Bool(true))).then_some(true);
    Ok(())
}

fn has_cycle(members: &[TeamMember]) -> bool {
    fn visit<'a>(members: &'a [TeamMember], id: &'a str, state: &mut HashMap<&'a str, bool>) -> bool {
        // false while it is being visited, true once done
        if let Some(&done) = state.get(id) {
            return !done;
        }
        state.insert(id, false);
        let after = members.iter().rev().find(|member| member.id == id).map(|member| member.after.as_slice()).unwrap_or_default();
        let looped = after.iter().any(|other| visit(members, other, state));
        state.insert(id, true);
        looped
    }
    let mut state = HashMap::new();
    members.iter().any(|member| visit(members, &member.id, &mut state))
}

/// Whether `other` comes after `id`, straight or through others.
pub fn is_downstream(members: &[TeamMember], id: &str, other: &str) -> bool {
    fn after<'a>(members: &'a [TeamMember], id: &str, other: &'a str, seen: &mut HashSet<&'a str>) -> bool {
        if !seen.insert(other) {
            return false;
        }
        let own = members.iter().find(|member| member.id == other);
        own.is_some_and(|own| own.after.iter().any(|each| each == id || after(members, id, each, seen)))
    }
    after(members, id, other, &mut HashSet::new())
}

pub fn members_without(members: &[TeamMember], gone: &HashSet<String>) -> Vec<TeamMember> {
    let scripts: HashSet<&str> = members.iter().filter(|member| member.script.is_some()).map(|member| member.id.as_str()).collect();
    let kept = members.iter().filter(|member| !gone.contains(&member.id));
    kept.map(|member| {
        let left = |list: &[String]| list.iter().filter(|other| !gone.contains(*other)).cloned().collect::<Vec<_>>();
        let after = left(&member.after);
        let wait = member.wait.clone().map(|wait| match wait {
            TeamWait::PullRequest { ref from, .. } if gone.contains(from) => wait_from(wait, after.iter().find(|other| !scripts.contains(other.as_str()))),
            wait => wait,
        });
        let after_ko = member.after_ko.as_deref().map(left).filter(|ko| !ko.is_empty());
        TeamMember { after, after_ko, wait, ..member.clone() }
    })
    .collect()
}

/// A pull request wait moved to another agent's, or the user's go when there is none to look at.
fn wait_from(mut wait: TeamWait, other: Option<&String>) -> TeamWait {
    if let TeamWait::PullRequest { from, label, .. } = &mut wait {
        match other {
            Some(other) => from.clone_from(other),
            None => return TeamWait::You { label: label.take() },
        }
    }
    wait
}

pub fn can_relaunch(member: &TeamRunMember) -> bool {
    matches!(member.step, MemberStep::Interrupted | MemberStep::Failed)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::protocol::ScriptOutcome;

    const SCRIPT: &str = r#"{ "command": "npm test", "minutes": 10, "keys": [] }"#;

    fn script_json() -> Value {
        serde_json::from_str(SCRIPT).expect("JSON")
    }

    /// A member as JSON, with these fields over an empty one.
    fn agent(id: &str, name: &str, more: Value) -> Value {
        let mut member = json!({ "id": id, "name": name, "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [] });
        for (key, value) in more.as_object().expect("fields") {
            member[key] = value.clone();
        }
        member
    }

    fn step(id: &str, name: &str, more: Value) -> Value {
        let mut member = agent(id, name, more);
        if member.get("script").is_none() {
            member["script"] = script_json();
        }
        member
    }

    fn team(members: Value) -> Value {
        json!({ "name": "Ship", "note": "", "cwd": "/work/app", "permissionMode": "auto", "lead": { "name": "Nora", "prompt": "", "model": "", "effort": "" }, "members": members })
    }

    fn members_of(members: Value) -> Vec<TeamMember> {
        parse_team_input(&team(members.clone())).unwrap_or_else(|error| panic!("{members}: {error:?}")).members
    }

    fn error_of(members: Value) -> Option<TeamError> {
        parse_team_input(&team(members)).err()
    }

    fn json_of<T: serde::Serialize>(value: &T) -> Value {
        serde_json::to_value(value).expect("JSON")
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|&word| word.to_owned()).collect()
    }

    /// keeps what a step without a session needs and drops the rest
    #[test]
    fn a_script_step_keeps_what_it_needs() {
        let members = members_of(json!([agent("m1", "Dev", json!({})), {
            "id": "m2", "name": "Tests", "job": "check", "command": "review", "prompt": "x", "model": "opus", "effort": "max", "after": ["m1"], "afterAny": true, "onKo": "lead", "wait": { "kind": "you" },
            "cwd": "/work/app/web", "script": { "command": "npm test" }, "role": "qa", "allowedTools": ["Bash(*)"], "restrict": { "autoMemoryOff": true }, "provider": "codex", "finish": "verdict",
            "limit": { "minutes": 3 }, "account": "main", "permissionMode": "plan", "fastMode": true, "ultracode": true, "agent": "abc", "spot": { "x": 1, "y": 2 }, "uprightSpot": { "x": 3, "y": 4 },
        }]));
        assert_eq!(
            json_of(&members[1]),
            json!({ "id": "m2", "name": "Tests", "job": "check", "command": "", "prompt": "", "model": "", "effort": "", "after": ["m1"], "wait": { "kind": "you" }, "afterAny": true, "onKo": "lead",
                "cwd": "/work/app/web", "script": script_json(), "spot": { "x": 1.0, "y": 2.0 }, "uprightSpot": { "x": 3.0, "y": 4.0 } })
        );
    }

    /// is refused with a script that does not fit, and an agent given none stays an agent
    #[test]
    fn a_script_that_does_not_fit_is_refused() {
        for script in [json!("npm test"), json!({ "command": "" }), json!({ "command": "x", "minutes": 0 }), json!({ "command": "x", "keys": ["not a name"] }), json!(false)] {
            assert_eq!(error_of(json!([{ "id": "m1", "name": "Tests", "script": script }])), Some(TeamError::Script), "{script}");
        }
        let members = members_of(json!([{ "id": "m1", "name": "Dev", "prompt": "Code.", "script": null }]));
        assert_eq!((members[0].prompt.as_str(), &members[0].script), ("Code.", &None));
    }

    /// links no pull request, so no wait looks at it for one
    #[test]
    fn no_wait_looks_at_a_script_for_a_pull_request() {
        let wait = |from: &str| json!({ "after": ["m1"], "wait": { "kind": "pullRequest", "event": "merged", "from": from } });
        assert_eq!(error_of(json!([step("m1", "Push", json!({})), agent("m2", "Deploy", wait("m1"))])), Some(TeamError::After));
        // nor the first agent waited for, when the one named is not upstream
        assert_eq!(error_of(json!([step("m1", "Push", json!({})), agent("m2", "Deploy", wait("m9"))])), Some(TeamError::After));
    }

    /// is passed over by a wait that names no agent upstream, whatever the order of after
    #[test]
    fn a_wait_passes_over_a_script() {
        let wait = json!({ "kind": "pullRequest", "event": "merged", "from": "" });
        for after in [["m1", "m2"], ["m2", "m1"]] {
            let members = members_of(json!([agent("m1", "Dev", json!({})), step("m2", "Tests", json!({})), agent("m3", "Deploy", json!({ "after": after, "wait": wait }))]));
            assert_eq!(json_of(&members[2].wait), json!({ "kind": "pullRequest", "event": "merged", "from": "m1" }), "{after:?}");
        }
    }

    fn read(members: Value) -> Vec<TeamMember> {
        serde_json::from_value(members).expect("members")
    }

    /// is not what a wait falls back on when the agent it named is taken out
    #[test]
    fn a_wait_does_not_fall_back_on_a_script() {
        let wait = |after: &[&str]| json!({ "after": after, "wait": { "kind": "pullRequest", "event": "merged", "from": "m1" } });
        let waits = |members: Value| {
            let left = members_without(&read(members), &["m1".to_owned()].into());
            json_of(&left.iter().find(|member| member.id == "m3").expect("Deploy").wait)
        };
        assert_eq!(waits(json!([agent("m1", "Dev", json!({})), step("m2", "Tests", json!({})), agent("m3", "Deploy", wait(&["m1", "m2"]))])), json!({ "kind": "you" }));
        assert_eq!(
            waits(json!([agent("m1", "Dev", json!({})), step("m2", "Tests", json!({})), agent("m4", "Api", json!({})), agent("m3", "Deploy", wait(&["m1", "m2", "m4"]))])),
            json!({ "kind": "pullRequest", "event": "merged", "from": "m4" })
        );
    }

    fn outcome() -> ScriptOutcome {
        ScriptOutcome { code: None, ms: 0.0, output: String::new(), timed_out: false, stopped: false }
    }

    fn live(id: &str, step: MemberStep) -> TeamRunMember {
        serde_json::from_value(json!({ "memberId": id, "step": step.as_str() })).expect("a run member")
    }

    /// can be run again without a session, once interrupted or failed
    #[test]
    fn a_step_can_be_run_again() {
        assert!(can_relaunch(&live("m1", MemberStep::Interrupted)) && can_relaunch(&live("m1", MemberStep::Failed)));
        let scripted = |step| TeamRunMember { script: Some(outcome()), ..live("m1", step) };
        assert!(can_relaunch(&scripted(MemberStep::Interrupted)) && can_relaunch(&scripted(MemberStep::Failed)));
        assert!(!can_relaunch(&scripted(MemberStep::Waiting)));
    }

    /// tells a save that keeps every script from one that writes, moves or drops one in place
    #[test]
    fn tells_a_save_that_keeps_every_script() {
        let before = read(json!([agent("m1", "Dev", json!({})), step("m2", "Tests", json!({}))]));
        let keeps = |members: Value| keeps_scripts(Some(&before), &read(members));
        assert!(keeps(json!([agent("m1", "Dev", json!({ "prompt": "x" })), step("m2", "Tests", json!({}))])));
        assert!(keeps(json!([agent("m1", "Dev", json!({}))])), "a step taken out writes no command");
        assert!(!keeps(json!([step("m2", "Tests", json!({ "script": { "command": "rm -rf .", "minutes": 10, "keys": [] } }))])));
        assert!(!keeps(json!([agent("m2", "Tests", json!({}))])), "an agent in the place of the step");
        assert!(!keeps(json!([step("m3", "Tests", json!({}))])), "a new step");
        assert!(!keeps_scripts(None, &read(json!([step("m1", "Tests", json!({}))]))));
        assert!(keeps_scripts(None, &read(json!([agent("m1", "Dev", json!({}))]))));
    }

    #[test]
    fn reads_a_pipeline_as_the_page_sends_it() {
        let read = parse_team_input(&json!({
            "name": " Ship ", "cwd": " /work ", "account": "main", "spawned": "hide", "start": { "x": -30000, "y": -0.5 }, "uprightStart": { "x": "1", "y": 2 },
            "lead": { "name": " Nora ", "prompt": " p ", "model": " opus ", "effort": "high", "account": "work", "spot": { "x": 1.5, "y": 2 } },
            "members": [
                { "name": "Dev", "command": "/plugin:review", "afterYou": true, "pause": " Go? ", "agent": "abc", "limit": { "minutes": 1e9, "action": "stop" }, "permissionMode": "", "restrict": {} },
                { "id": "m1", "name": "QA", "after": ["m1", "m1", 3], "wait": { "kind": "delay", "minutes": 0.2 }, "onKo": "continue", "finish": "verdict", "role": "qa", "allowedTools": "Edit,Write", "model": "openai/x", "provider": "codex" },
                { "id": "x", "name": "Fix", "afterKo": ["m2"], "wait": { "kind": "pullRequest", "event": "closed", "from": "m1", "all": "yes", "repo": " o/r " }, "after": ["m1"], "fastMode": "yes" },
            ],
        }))
        .expect("a pipeline");
        assert_eq!(
            json_of(&read),
            json!({ "name": "Ship", "note": "", "cwd": "/work", "permissionMode": "auto", "account": "main", "spawned": "hide", "start": { "x": -20000.0, "y": 0.0 },
                "lead": { "name": "Nora", "prompt": " p ", "model": "opus", "effort": "high", "account": "work", "spot": { "x": 2.0, "y": 2.0 } },
                "members": [
                    { "id": "m1", "name": "Dev", "job": "", "command": "plugin:review", "prompt": "", "model": "", "effort": "", "after": [], "wait": { "kind": "you", "label": "Go?" }, "limit": { "minutes": 10080, "action": "notify" }, "agent": "abc" },
                    { "id": "m2", "name": "QA", "job": "", "command": "", "prompt": "", "model": "openai/x", "effort": "", "after": ["m1"], "wait": { "kind": "delay", "minutes": 1 }, "onKo": "continue", "finish": "verdict", "role": "qa", "allowedTools": ["Edit", "Write"], "provider": "codex" },
                    { "id": "x", "name": "Fix", "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": ["m1"], "afterKo": ["m2"], "wait": { "kind": "pullRequest", "event": "merged", "from": "m1", "repo": "o/r" } },
                ] })
        );
    }

    /// starts its lead without what it turns off, as an agent
    #[test]
    fn reads_the_leads_restrictions() {
        let lead = |restrict: Value| {
            let mut raw = team(json!([]));
            raw["lead"] = json!({ "name": "Nora", "restrict": restrict });
            serde_json::to_value(parse_team_input(&raw).expect("a pipeline").lead).expect("JSON")["restrict"].clone()
        };
        assert_eq!(lead(json!({ "tools": ["Workflow"] }))["tools"], json!(["Workflow"]));
        assert_eq!(lead(json!({})), Value::Null, "nothing turned off, nothing kept");
    }

    #[test]
    fn says_why_a_pipeline_does_not_fit() {
        use TeamError as E;
        let one = |fields: Value| {
            let mut raw = team(json!([]));
            for (key, value) in fields.as_object().expect("fields") {
                raw[key] = value.clone();
            }
            parse_team_input(&raw).err()
        };
        let member = |fields: Value| one(json!({ "members": [agent("m1", "Dev", fields)] }));
        assert_eq!(parse_team_input(&json!([])).err(), Some(E::Invalid));
        assert_eq!(one(json!({ "lead": { "effort": null } })), Some(E::Effort));
        assert_eq!(one(json!({ "permissionMode": "dontAsk" })), Some(E::Mode));
        assert_eq!(one(json!({ "members": vec![json!({}); MAX_MEMBERS + 1] })), Some(E::TooMany));
        assert_eq!(one(json!({ "members": [null] })), Some(E::Member));
        assert_eq!(member(json!({ "name": " " })), Some(E::Member));
        assert_eq!(member(json!({ "name": "nora" })), Some(E::Member), "the lead's name");
        assert_eq!(member(json!({ "model": "a:b" })), Some(E::Model));
        assert_eq!(member(json!({ "effort": 1 })), Some(E::Effort));
        assert_eq!(member(json!({ "command": "a b" })), Some(E::Command));
        assert_eq!(member(json!({ "role": "../x" })), Some(E::Role));
        assert_eq!(member(json!({ "allowedTools": null })), Some(E::Rules));
        assert_eq!(member(json!({ "restrict": { "mcpServers": ["playwright"] } })), Some(E::Restrict));
        for bad in [json!({ "mcpServers": ["playwright"] }), json!({ "tools": ["mcp__x__y"] }), json!("all")] {
            assert_eq!(one(json!({ "lead": { "name": "Nora", "restrict": bad } })), Some(E::Restrict), "the lead's {bad}");
        }
        assert_eq!(member(json!({ "permissionMode": "bypassPermissions" })), Some(E::Mode));
        assert_eq!(member(json!({ "provider": "x" })), Some(E::Invalid));
        assert_eq!(member(json!({ "after": ["m1"] })), Some(E::After));
        assert_eq!(member(json!({ "afterKo": ["m2"] })), Some(E::After));
        assert_eq!(member(json!({ "wait": { "kind": "pullRequest" } })), Some(E::After));
        assert_eq!(one(json!({ "members": [agent("m1", "A", json!({ "after": ["m2"] })), agent("m2", "B", json!({ "after": ["m1"] }))] })), Some(E::Cycle));
        assert_eq!(one(json!({ "name": "" })), Some(E::Name));
        assert_eq!(one(json!({ "cwd": "" })), Some(E::Folder));
        assert_eq!(one(json!({ "lead": {} })), Some(E::Lead));
        assert_eq!(one(json!({ "lead": { "name": "Nora", "model": "a b" } })), Some(E::Model));
    }

    #[test]
    fn follows_who_comes_after_whom() {
        let team = read(json!([agent("dev", "Dev", json!({})), agent("qa", "QA", json!({ "after": ["dev"] })), agent("ship", "Ship", json!({ "after": ["qa"] }))]));
        assert!(is_downstream(&team, "dev", "ship") && !is_downstream(&team, "ship", "dev"));
        assert_eq!(new_member_id(&words(&["m1", "m3"])), "m2");
    }
}
