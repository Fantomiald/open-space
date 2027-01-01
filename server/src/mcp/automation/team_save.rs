//! A pipeline as a tool gives it, over the one saved: what a session may not change, script steps given back as they are,
//! first names turned into ids, and the same pipeline as a tool shows it.

use crate::base::json::truthy;
use serde_json::{Value, json};
use shared::automation::scripts::parse_script;
use shared::automation::teams::{crew_provider_of, new_member_id, wait_of};
use shared::automation::triggers::UNSET_SPAWNED;
use shared::types::{Team, TeamMember, TeamRun, TeamWait};

use super::rights::drops_user_rules;
use super::{same, string};
use crate::base::json::{Json, as_array, as_json, as_string};
use crate::base::text::{slice, trim};
use crate::i18n::st;

/// Whether what a tool gives as a script is the one saved: left out, or the same. Only the user writes a command, from the
/// computer, so a tool never brings a new one, changes one, nor removes one by saying null.
pub(super) fn keeps_script<T: PartialEq>(given: Option<&Value>, saved: Option<&T>, parse: fn(&Value) -> Option<T>) -> bool {
    match given {
        None => true,
        Some(Value::Null) => saved.is_none(),
        Some(given) => parse(given).is_some_and(|parsed| saved == Some(&parsed)),
    }
}

/// A first name as two are compared.
fn folded(name: Option<&Value>) -> String {
    trim(name.map_or("", |name| as_string(name, ""))).to_lowercase()
}

/// The saved agent of the same first name.
fn own_of<'a>(base: Option<&'a Team>, member: &Json) -> Option<&'a TeamMember> {
    let wanted = folded(member.get("name"));
    base?.input.members.iter().find(|each| each.name.to_lowercase() == wanted)
}

fn objects(members: Option<&Value>) -> Option<Vec<&Json>> {
    members.and_then(Value::as_array).map(|members| members.iter().filter_map(Value::as_object).collect())
}

/// What a session, or a bot, may not do to a pipeline's agents (`session`: the caller is a session): give permission rules
/// other than those kept (only the page or the external program sets them), move an agent to another folder, mode or
/// provider, or leave out the user's own CLAUDE.md, for an agent or the lead.
pub(super) fn member_lock(args: &Json, base: Option<&Team>, session: bool) -> Option<&'static str> {
    let (teams, triggers) = (&st().teams.mcp, &st().triggers.mcp);
    if drops_user_rules(args.get("lead").and_then(|lead| lead.get("restrict"))) {
        return Some(triggers.claude_md_from_page);
    }
    let lead_provider = base.and_then(|base| base.input.lead.provider.clone());
    if args.get("lead").and_then(|lead| lead.get("provider")).is_some_and(|given| crew_provider_of(Some(given)).ok() != Some(lead_provider)) {
        return Some(triggers.provider_from_page);
    }
    for member in objects(args.get("members"))? {
        let own = own_of(base, member);
        // a list, the saved one: rules written as one text are rules too
        let kept = json!(own.and_then(|own| own.allowed_tools.clone()).unwrap_or_default());
        if member.get("allowedTools").is_some_and(|given| !same(given, &kept)) {
            return Some(teams.rules_from_page);
        }
        let own_cwd = own.and_then(|own| own.cwd.as_deref());
        if member.get("cwd").is_some_and(|cwd| Some(as_string(cwd, "")).filter(|cwd| !cwd.is_empty()) != own_cwd) {
            return Some(teams.locked);
        }
        if let Some(base) = base.filter(|_| session) {
            let mode = own.and_then(|own| own.permission_mode.as_ref()).unwrap_or(&base.input.permission_mode);
            if member.get("permissionMode").is_some_and(|given| given != mode.as_str()) {
                return Some(teams.locked);
            }
        }
        if drops_user_rules(member.get("restrict")) {
            return Some(triggers.claude_md_from_page);
        }
        let own_provider = own.and_then(|own| own.provider.clone());
        if member.get("provider").is_some_and(|given| crew_provider_of(Some(given)).ok() != Some(own_provider)) {
            return Some(triggers.provider_from_page);
        }
    }
    None
}

/// The ids a script step is known by or waits by: none goes to a newcomer, or it would wait for another agent than the user
/// chose.
fn script_ids(member: &TeamMember) -> impl Iterator<Item = &String> {
    let from = match &member.wait {
        Some(TeamWait::PullRequest { from, .. }) => Some(from),
        _ => None,
    };
    std::iter::once(&member.id).chain(&member.after).chain(member.after_ko.iter().flatten()).chain(from)
}

/// An agent as a tool gives it, over the one saved: what a session may not change is kept when left out.
fn agent_from_tool(member: &Json, id: String, own: Option<&TeamMember>) -> Json {
    // the rules, the agent it works on, and the folder of an agent that has its own
    let saved = own.map(|own| json!(own));
    let inherited = ["allowedTools", "cwd", "permissionMode", "fastMode", "ultracode", "uprightSpot", "provider", "recruit"];
    let mut given: Json = inherited.into_iter().filter_map(|key| Some((key.to_owned(), saved.as_ref()?.get(key)?.clone()))).collect();
    given.extend(member.clone());
    given.insert("id".to_owned(), id.into());
    given
}

/// "after", "afterKo" and a wait's "from" by first names, turned into ids.
fn with_ids(mut member: Json, id_of: &dyn Fn(&Value) -> Value) -> Json {
    let ids = |names: Option<&Value>| Value::Array(as_array(names.unwrap_or(&Value::Null)).iter().map(id_of).collect());
    let after = ids(member.get("after"));
    member.insert("after".to_owned(), after);
    if member.contains_key("afterKo") {
        let after_ko = ids(member.get("afterKo"));
        member.insert("afterKo".to_owned(), after_ko);
    }
    if member.get("wait").is_some_and(|wait| wait["kind"] == "pullRequest") {
        let wait = &mut member["wait"];
        wait["from"] = if wait.get("from").is_some_and(truthy) { id_of(&wait["from"]) } else { "".into() };
    }
    member
}

/// Whether every field a tool gives for a script step says what is saved, names read as ids.
fn as_saved(given: &Json, own: &TeamMember, id_of: &dyn Fn(&Value) -> Value) -> bool {
    let saved = json!(own);
    given.iter().all(|(key, value)| match key.as_str() {
        "name" | "id" | "script" => true,
        "after" | "afterKo" => {
            let ids = Value::Array(as_array(value).iter().map(id_of).collect());
            saved.get(key).map_or(as_array(&ids).is_empty(), |saved| *saved == ids)
        }
        "wait" => {
            let mut wait = value.clone();
            if wait["kind"] == "pullRequest" {
                wait["from"] = if wait.get("from").is_some_and(truthy) { id_of(&wait["from"]) } else { "".into() };
            }
            wait_of(&json!({ "wait": wait })) == own.wait
        }
        _ => saved.get(key).is_some_and(|saved| same(value, saved)),
    })
}

/// Why a tool's agents may not replace the saved ones, as far as the script steps go.
fn script_step_refusal(given: &[&Json], members: &[Json], base: Option<&Team>, id_of: &dyn Fn(&Value) -> Value) -> Option<String> {
    for member in given {
        let own = own_of(base, member);
        if !keeps_script(member.get("script"), own.and_then(|own| own.script.as_ref()), parse_script) {
            return Some(st().triggers.mcp.script_from_page.to_owned());
        }
        if let Some(own) = own.filter(|own| own.script.is_some() && !as_saved(member, own, id_of)) {
            return Some((st().teams.mcp.script_step)(&own.name));
        }
    }
    let saved = &base?.input.members;
    let remains = |id: &str| members.iter().any(|member| member.get("id").is_some_and(|each| each == id));
    let waited = |id: &String| saved.iter().any(|member| member.after.contains(id) || member.after_ko.iter().flatten().any(|each| each == id));
    let taken = saved.iter().find(|member| member.script.is_some() && !remains(&member.id) && waited(&member.id));
    taken.map(|taken| (st().teams.mcp.script_waited)(&taken.name))
}

/// A pipeline as a tool gives it: agents named, "after" by first names; turned into ids for the server. A script step is
/// given back as saved, whatever the tool says of it: a session, a bot or another program changes nothing of one, and takes
/// it out only when nothing waits for it. `Err`: why not.
pub(super) fn team_from_tool(args: &Json, folder: String, base: Option<&Team>) -> Result<Json, String> {
    let given = objects(args.get("members"));
    let saved = base.map_or(&[][..], |base| &base.input.members);
    let steps: Vec<&TeamMember> = saved.iter().filter(|member| member.script.is_some()).collect();
    let mut taken: Vec<String> = Vec::new();
    let named_again = given.iter().flatten().filter_map(|member| own_of(base, member)).map(|own| &own.id);
    for id in steps.iter().flat_map(|step| script_ids(step)).chain(named_again) {
        if !taken.contains(id) {
            taken.push(id.clone());
        }
    }
    let as_object = |member: &TeamMember| as_json(&json!(member)).clone();
    let named: Vec<Json> = match &given {
        Some(given) => given
            .iter()
            .map(|member| {
                let own = own_of(base, member);
                let id = own.map_or_else(|| new_member_id(&taken), |own| own.id.clone());
                if !taken.contains(&id) {
                    taken.push(id.clone());
                }
                match own.filter(|own| own.script.is_some()) {
                    Some(step) => as_object(step),
                    None => agent_from_tool(member, id, own),
                }
            })
            .collect(),
        None => saved.iter().map(as_object).collect(),
    };
    let id_of = |name: &Value| -> Value {
        let wanted = trim(as_string(name, "")).to_lowercase();
        let found = named.iter().find(|member| folded(member.get("name")) == wanted || member.get("id").is_some_and(|id| *id == *wanted));
        found.and_then(|member| member.get("id")).cloned().unwrap_or_else(|| format!("?{}", as_string(name, "")).into())
    };
    // a script step holds ids already, and no name of the others is read as one of them
    let is_step = |member: &Json| member.get("script").is_some_and(truthy) && steps.iter().any(|step| member.get("id").is_some_and(|id| *id == *step.id));
    let members: Vec<Json> = named.iter().map(|member| if given.is_none() || is_step(member) { member.clone() } else { with_ids(member.clone(), &id_of) }).collect();
    if let Some(words) = given.as_ref().and_then(|given| script_step_refusal(given, &members, base, &id_of)) {
        return Err(words);
    }
    let asked = string(args, "cwd");
    let cwd = match base {
        _ if !asked.is_empty() => asked.to_owned(),
        Some(base) if !base.input.cwd.is_empty() => base.input.cwd.clone(),
        _ => folder,
    };
    // a step without a folder of its own runs in the pipeline's: moving it moves the command
    if base.is_some_and(|base| cwd != base.input.cwd) && members.iter().any(|member| member.get("script").is_some_and(truthy) && !member.get("cwd").is_some_and(truthy)) {
        return Err(st().triggers.mcp.script_folder.to_owned());
    }
    let mut team: Json = base.map(|base| as_json(&json!(base)).clone()).unwrap_or_default();
    team.extend(args.clone());
    team.insert("cwd".to_owned(), cwd.into());
    if let (Some(lead), Some(base)) = (args.get("lead").and_then(Value::as_object), base) {
        // what a tool does not see on the page, or says nothing of, is kept
        let saved = json!(base.input.lead);
        let mut merged: Json = ["uprightSpot", "restrict", "provider"].into_iter().filter_map(|key| Some((key.to_owned(), saved.get(key)?.clone()))).collect();
        merged.extend(lead.clone());
        team.insert("lead".to_owned(), merged.into());
    }
    team.insert("members".to_owned(), members.into_iter().map(Value::Object).collect::<Vec<_>>().into());
    Ok(team)
}

/// A date as JavaScript writes it (`toISOString`).
fn iso(ms: f64) -> Option<String> {
    let date = jiff::Timestamp::from_millisecond(ms as i64).ok()?;
    Some(date.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// A pipeline as an agent sees it: "after" by first names.
pub(super) fn shown_team(team: &Team, runs: &[TeamRun]) -> Value {
    let input = &team.input;
    let name_of = |id: &String| input.members.iter().find(|member| member.id == *id).map_or_else(|| id.clone(), |member| member.name.clone());
    let names = |ids: &[String]| json!(ids.iter().map(name_of).collect::<Vec<_>>());
    let members: Vec<Value> = input
        .members
        .iter()
        .map(|member| {
            let mut shown = as_json(&json!(member)).clone();
            for key in ["id", "after", "afterKo", "wait"] {
                shown.shift_remove(key);
            }
            shown.insert("after".to_owned(), names(&member.after));
            if let Some(after_ko) = &member.after_ko {
                shown.insert("afterKo".to_owned(), names(after_ko));
            }
            if let Some(wait) = &member.wait {
                let mut shown_wait = json!(wait);
                if let TeamWait::PullRequest { from, .. } = wait {
                    shown_wait["from"] = name_of(from).into();
                }
                shown.insert("wait".to_owned(), shown_wait);
            }
            shown.into()
        })
        .collect();
    let last = runs.iter().find(|run| run.team_id == team.id);
    let last = last.map(|run| json!({ "at": iso(run.at.0), "task": slice(&run.task, 0, Some(200)), "ended": run.ended == Some(true) }));
    json!({
        "id": team.id, "name": input.name, "note": input.note, "cwd": input.cwd, "permissionMode": input.permission_mode,
        "account": input.account.as_deref().unwrap_or(""), "spawned": input.spawned.clone().unwrap_or(UNSET_SPAWNED), "lead": input.lead,
        "members": members, "lastRun": last,
    })
}
