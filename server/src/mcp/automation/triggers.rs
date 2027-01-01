//! list_triggers, create_trigger, update_trigger, delete_trigger and run_trigger.

use crate::base::json::truthy;
use serde_json::{Value, json};
use shared::automation::scripts::parse_trigger_script;
use shared::automation::triggers::{DEFAULT_HOOK_RUNS, MAX_HOOK_RUNS, default_trigger, parse_run_tune};
use shared::types::{PermissionMode, SessionInfo, Trigger, TriggerAuthor, TriggerKind, TriggerRun, TriggerRunOutcome};

use super::rights::{drops_user_rules, has_widened_rights, has_widened_team, run_may_start, team_needs_approval, trigger_needs_approval};
use super::team_save::keeps_script;
use super::{agent_for, calling, cap_mode, filed, folder, in_team, is_run, needs_approval, string, tool_account};
use crate::base::json::{Json, stringify};
use crate::i18n::st;
use crate::mcp::server::{
    Caller, Filter, Listing, OpenSpaceApi, ToolCall, ToolResult, bot_ids, changed_trigger, json_text, list_answer, mode_rank, places_refusal, short_trigger, text,
};

/// The fields that point the rights of a trigger at another task.
const REWRITTEN: [&str; 4] = ["prompt", "cwd", "team", "permissionMode"];

/// A trigger as an agent sees it: never its webhook token.
fn shown(api: &dyn OpenSpaceApi, trigger: &Trigger, runs: &[TriggerRun]) -> Value {
    let bots = api.bots();
    let named = |id: &String| bots.iter().find(|bot| bot.id == *id).map_or_else(|| id.clone(), |bot| bot.name.clone());
    let mut shown = json!(trigger);
    let fields = shown.as_object_mut().expect("a trigger is an object");
    fields.shift_remove("token");
    if trigger.input.kind == TriggerKind::Webhook {
        fields.insert("atOnce".to_owned(), trigger.input.at_once.map_or_else(|| json!(DEFAULT_HOOK_RUNS), |at_once| json!(at_once)));
    }
    fields.insert("messengers".to_owned(), trigger.input.messengers.iter().map(named).collect::<Vec<_>>().into());
    fields.insert("lastRuns".to_owned(), json!(runs.iter().filter(|run| run.trigger_id == trigger.id).take(3).collect::<Vec<_>>()));
    shown
}

pub(super) fn list(call: &ToolCall<'_>) -> ToolResult {
    let (api, calling) = (call.api, calling(call));
    let approval = |trigger: &Trigger| trigger_needs_approval(api, calling.as_ref(), trigger);
    let sections = api.settings().automation_sections;
    let whole = |trigger: &Trigger| {
        let mut row = filed(shown(api, trigger, &api.last_runs()), sections.as_ref(), &trigger.id);
        if approval(trigger) {
            row["needsApproval"] = json!(true);
        }
        row
    };
    let listing = Listing {
        tool: "list_triggers",
        filter: Some(Filter::Enabled),
        left_out: "prompt, cwd, rules, restrict, last runs and the other settings",
        short: &|trigger| filed(short_trigger(trigger, approval(trigger)), sections.as_ref(), &trigger.id),
        whole: &whole,
    };
    Ok(list_answer(&api.triggers(), call.args, *call.caller == Caller::External, &listing))
}

/// Why a tool may not write these fields over a trigger's script: a command or its folder that is not the saved one.
fn script_refusal(before: Option<&Trigger>, fields: &Json) -> Option<&'static str> {
    let script = before.and_then(|before| before.input.script.as_ref());
    if !keeps_script(fields.get("script"), script, parse_trigger_script) {
        return Some(st().triggers.mcp.script_from_page);
    }
    // without a folder of its own the script runs in the trigger's
    let moved = fields.get("cwd").is_some_and(|cwd| before.is_none_or(|before| *cwd != before.input.cwd));
    (script.is_some_and(|script| script.cwd.is_empty()) && moved).then_some(st().triggers.mcp.script_folder)
}

fn at_once_refusal(before: Option<&Trigger>, fields: &Json) -> Option<String> {
    let at_once = fields.get("atOnce")?;
    let said = &st().triggers.mcp;
    let webhook = match fields.get("kind").filter(|kind| !kind.is_null()) {
        Some(kind) => kind == "webhook",
        None => before.is_some_and(|before| before.input.kind == TriggerKind::Webhook),
    };
    if !webhook {
        return Some(said.at_once_webhook_only.to_owned());
    }
    let max = f64::from(MAX_HOOK_RUNS);
    let fits = at_once.as_f64().is_some_and(|number| number.fract() == 0.0 && (1.0..=max).contains(&number));
    (!fits).then(|| (said.at_once_bounds)(max))
}

/// Why a session may not make this change to a trigger: it would point rights the user gave for the trigger's own task at
/// another message, folder or pipeline, or let its runs do more without asking.
fn rewrite_refusal(api: &dyn OpenSpaceApi, before: &Trigger, fields: &Json) -> Option<&'static str> {
    let said = &st().triggers.mcp;
    let saved = json!(before.input);
    let rewrites = REWRITTEN.iter().any(|key| fields.get(*key).is_some_and(|value| saved.get(key) != Some(value)));
    if rewrites && has_widened_rights(api, before) {
        return Some(said.widened_from_app);
    }
    let asked = fields.get("permissionMode").and_then(Value::as_str).map(PermissionMode::from).filter(|mode| mode_rank(mode).is_some());
    let own = &before.input.permission_mode;
    if asked.as_ref().is_some_and(|mode| mode_rank(mode) > mode_rank(own)) {
        return Some(said.mode_up_from_app);
    }
    let team_of = |id: &str| (!id.is_empty()).then(|| api.teams().into_iter().find(|team| team.id == id)).flatten();
    let next_id = fields.get("team").and_then(Value::as_str).unwrap_or(&before.input.team);
    let next = team_of(next_id);
    if next_id != before.input.team && next.as_ref().is_some_and(has_widened_team) {
        return Some(said.widened_from_app);
    }
    let mode_now = team_of(&before.input.team).map_or_else(|| own.clone(), |team| team.input.permission_mode);
    let mode_next = next.map_or_else(|| asked.unwrap_or_else(|| own.clone()), |team| team.input.permission_mode);
    (mode_rank(&mode_next) > mode_rank(&mode_now)).then_some(said.mode_up_from_app)
}

/// What a session, a bot or the external program may not set: only the page does, or the external program.
fn session_refusal(fields: &Json) -> Option<&'static str> {
    let said = &st().triggers.mcp;
    let kept = [
        // an agent would widen its own rights through a trigger it starts
        ("allowedTools", said.rules_from_page),
        // nor reach the user's Chrome without the yes switch_browser asks for; its restrictions only take away, so a session may set them
        ("browser", said.browser_from_page),
        // nor let a webhook call move a run onto another account or model
        ("launchChoices", said.launch_choices_from_page),
        // nor move it to another agent, which reaches the folder's key files without asking
        ("provider", said.provider_from_page),
        // nor let runs start triggers the user did not chain
        ("mayStart", said.may_start_from_page),
        // nor hide from the user, or keep alive, the sessions its runs start
        ("spawned", said.spawned_from_page),
    ];
    let given = kept.into_iter().find(|(key, _)| fields.contains_key(*key)).map(|(_, words)| words);
    // and the user's own CLAUDE.md files stay loaded: a run would otherwise drop the rules they set for every session
    given.or_else(|| drops_user_rules(fields.get("restrict")).then_some(said.claude_md_from_page))
}

/// Who changes a trigger, as the user's notification and the trigger's history name them.
fn author_of(api: &dyn OpenSpaceApi, caller: &Caller, calling: Option<&SessionInfo>) -> TriggerAuthor {
    match caller {
        Caller::Session(id) => TriggerAuthor::Session { name: calling.map_or_else(|| id.clone(), |session| session.name.clone()) },
        Caller::Messenger(id) => TriggerAuthor::Messenger { name: api.bots().into_iter().find(|bot| bot.id == *id).map_or_else(|| id.clone(), |bot| bot.name) },
        Caller::External => TriggerAuthor::External,
    }
}

/// A saved trigger: whole for the external program, whose scripts read it, else what changed.
fn saved(api: &dyn OpenSpaceApi, caller: &Caller, before: Option<&Trigger>, trigger: &Trigger) -> Value {
    let whole = shown(api, trigger, &[]);
    if *caller == Caller::External {
        return json_text(&whole);
    }
    // a new one against the default, with where it runs and how freely: the mode may have been lowered
    let changed = match before {
        Some(before) => changed_trigger(&before.input, &trigger.input, &whole, &[]),
        None => changed_trigger(&default_trigger(), &trigger.input, &whole, &["cwd", "permissionMode"]),
    };
    text(stringify(&json!({ "id": trigger.id, "name": trigger.input.name, "changed": changed })))
}

pub(super) async fn save(call: ToolCall<'_>) -> ToolResult {
    let (api, caller, args) = (call.api, call.caller, call.args);
    let said = &st().triggers.mcp;
    let calling = calling(&call);
    if let Some(words) = places_refusal(calling.as_ref()).filter(|_| args.contains_key("atOnce")) {
        return Err(words.to_owned());
    }
    if is_run(api, calling.as_ref()) {
        return Err(said.not_from_run.to_owned());
    }
    if in_team(api, calling.as_ref()) && args.get("team").is_some_and(truthy) {
        return Err(st().teams.mcp.not_from_team.to_owned());
    }
    let id = (call.name == "update_trigger").then(|| string(args, "id"));
    let mut fields = args.clone();
    fields.shift_remove("id");
    let before = id.and_then(|id| api.triggers().into_iter().find(|trigger| trigger.id == id));
    // every caller, the other program too: a command is written by the user at the computer
    if let Some(words) = script_refusal(before.as_ref(), &fields) {
        return Err(words.to_owned());
    }
    // as it is, then: left out, it is kept
    fields.shift_remove("script");
    if let Some(words) = at_once_refusal(before.as_ref(), &fields) {
        return Err(words);
    }
    let external = *caller == Caller::External;
    if let Some(words) = before.as_ref().filter(|_| !external).and_then(|before| rewrite_refusal(api, before, &fields)) {
        return Err(words.to_owned());
    }
    if id.is_none() && matches!(caller, Caller::Session(_)) {
        let team = fields.get("team").and_then(Value::as_str).filter(|team| !team.is_empty()).and_then(|id| api.teams().into_iter().find(|team| team.id == id));
        if let Some(team) = team.filter(|team| !call.approved && team_needs_approval(calling.as_ref(), team)) {
            return Err(needs_approval(&call, &team.input.name));
        }
        let agent = agent_for(api, &fields);
        cap_mode(&mut fields, calling.as_ref(), &default_trigger().permission_mode, &agent);
    }
    if let Some(account) = tool_account(&api.accounts().list, fields.get("account"))? {
        fields.insert("account".to_owned(), account.into());
    }
    if let Some(words) = session_refusal(&fields).filter(|_| !external) {
        return Err(words.to_owned());
    }
    if let Some(names) = fields.get("messengers") {
        let known = || api.bots().into_iter().map(|bot| bot.name).collect::<Vec<_>>();
        let ids = bot_ids(api, names).map_err(|unknown| (said.unknown_bot)(&unknown, &known()))?;
        fields.insert("messengers".to_owned(), ids);
    }
    if id.is_none() {
        fields.insert("cwd".to_owned(), folder(&call).into());
    }
    match api.save_trigger(id, fields, author_of(api, caller, calling.as_ref())).await? {
        Ok(trigger) => Ok(saved(api, caller, before.as_ref(), &trigger)),
        Err(error) => Err(st().triggers.errors.get(error.as_str()).unwrap_or(error.as_str()).to_owned()),
    }
}

pub(super) async fn delete(call: ToolCall<'_>) -> ToolResult {
    let id = string(call.args, "id");
    let calling = calling(&call);
    // a run may only delete its own trigger, its one-off task done; a test (plan mode) changes nothing
    let own = calling.as_ref().is_some_and(|run| run.permission_mode != PermissionMode::Plan && run.trigger.as_ref().is_some_and(|trigger| trigger.id == id));
    if is_run(call.api, calling.as_ref()) && !own {
        return Err(st().triggers.mcp.not_from_run.to_owned());
    }
    if !call.api.delete_trigger(id, author_of(call.api, call.caller, calling.as_ref())).await? {
        return Err(st().triggers.errors.unknown.to_owned());
    }
    Ok(text("deleted: the user is told and can restore it from the Automations panel"))
}

pub(super) async fn run(call: ToolCall<'_>) -> ToolResult {
    let (api, caller) = (call.api, call.caller);
    let said = &st().triggers.mcp;
    let id = string(call.args, "id");
    let calling = calling(&call);
    // a run starts only what its own trigger lists (a coordinator and its workers)
    let listed = matches!(caller, Caller::Session(session) if run_may_start(api, session, id));
    if is_run(api, calling.as_ref()) && !listed {
        return Err(said.not_from_run.to_owned());
    }
    let tune = parse_run_tune(&Value::Object(call.args.clone())).map_err(|error| st().triggers.errors.get(error.as_str()).unwrap_or(error.as_str()).to_owned())?;
    if *caller != Caller::External && tune.provider.is_some() {
        return Err(said.provider_from_page.to_owned());
    }
    let target = api.triggers().into_iter().find(|trigger| trigger.id == id);
    if let Some(target) = target.filter(|target| !call.approved && trigger_needs_approval(api, calling.as_ref(), target)) {
        return Err(needs_approval(&call, &target.input.name));
    }
    let run = api.run_trigger(id, tune).await?;
    match run.outcome {
        TriggerRunOutcome::Started | TriggerRunOutcome::Queued | TriggerRunOutcome::Script => Ok(json_text(&run)),
        outcome => Err(run.error.unwrap_or_else(|| outcome.as_str().to_owned())),
    }
}
