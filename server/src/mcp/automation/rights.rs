//! What the user gave a trigger or a pipeline beyond its permission mode, and who may start it without asking.

use std::path::{Component, PathBuf};

use serde_json::Value;
use shared::types::{PermissionMode, SessionInfo, Team, Trigger, TriggerRestrict};

use crate::agents::specs::agents::mode_from_session;
use crate::mcp::server::{OpenSpaceApi, mode_rank};

/// Where a mode stands from the most cautious to the freest; one that is not known counts as the freest the user picks.
fn rank(mode: &PermissionMode) -> u8 {
    mode_rank(mode).unwrap_or(3)
}

/// `path.resolve(path)`: absolute, without "." nor "..", whatever is on the disk.
fn resolved(path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path)).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Whether leaving these CLAUDE.md files out would leave out one of the user's ~/.claude, or any file through a glob (a
/// glob may match those too). The page and the external program may; a session names project files one by one.
fn drops_user_files<'a>(mut claude_md: impl Iterator<Item = &'a str>) -> bool {
    let user = std::env::home_dir().unwrap_or_default().join(".claude");
    claude_md.any(|entry| entry.contains(['*', '?', '[', '{']) || resolved(entry).starts_with(&user))
}

/// [`drops_user_files`] of restrictions as a tool gives them.
pub(super) fn drops_user_rules(restrict: Option<&Value>) -> bool {
    let claude_md = restrict.and_then(|restrict| restrict.get("claudeMd")).and_then(Value::as_array);
    drops_user_files(claude_md.into_iter().flatten().filter_map(Value::as_str))
}

fn saved_drops(restrict: &TriggerRestrict) -> bool {
    drops_user_files(restrict.claude_md.iter().map(String::as_str))
}

/// Whether the user gave a pipeline's lead or agents rights beyond its mode: rules, their CLAUDE.md left out, or a command to run.
pub(super) fn has_widened_team(team: &Team) -> bool {
    team.input.lead.restrict.as_ref().is_some_and(saved_drops)
        || team
            .input
            .members
            .iter()
            .any(|member| member.script.is_some() || member.allowed_tools.as_ref().is_some_and(|rules| !rules.is_empty()) || member.restrict.as_ref().is_some_and(saved_drops))
}

/// Rights a trigger's runs start with: rules, a browser, keys, the user's CLAUDE.md left out, a script, another agent than
/// the user's own or one that does more in its mode than a session would get.
fn starts_with_rights(api: &dyn OpenSpaceApi, trigger: &Trigger) -> bool {
    let input = &trigger.input;
    !input.allowed_tools.is_empty()
        || input.browser.0.is_some()
        || api.trigger_has_keys(&trigger.id)
        || saved_drops(&input.restrict)
        || input.provider.as_ref().is_some_and(|agent| *agent != api.usual_agent() || mode_from_session(agent, input.permission_mode.clone()) != input.permission_mode)
        || input.script.is_some()
}

/// Whether the user gave a trigger rights beyond its mode: those its runs start with, and what they may start or be asked.
pub(super) fn has_widened_rights(api: &dyn OpenSpaceApi, trigger: &Trigger) -> bool {
    starts_with_rights(api, trigger) || !trigger.input.may_start.is_empty() || trigger.input.launch_choices
}

/// The trigger of the run that calls, unless it is in plan mode (a test changes nothing), with every trigger there is.
fn own_trigger(api: &dyn OpenSpaceApi, session_id: &str) -> Option<(String, Vec<Trigger>)> {
    let run = api.sessions().into_iter().find(|each| each.id == session_id)?;
    let own = run.trigger.filter(|_| run.permission_mode != PermissionMode::Plan)?;
    Some((own.id, api.triggers()))
}

/// Whether a run may start this trigger: its own trigger lists it in mayStart (the user's choice).
pub(super) fn run_may_start(api: &dyn OpenSpaceApi, session_id: &str, id: &str) -> bool {
    own_trigger(api, session_id).is_some_and(|(own, triggers)| triggers.iter().any(|trigger| trigger.id == own && trigger.input.may_start.iter().any(|each| each == id)))
}

/// Whether a trigger's run may launch this pipeline: its own trigger is for it, or lists in mayStart a trigger that is.
pub(super) fn run_may_launch(api: &dyn OpenSpaceApi, session_id: &str, team_id: &str) -> bool {
    let Some((own, triggers)) = own_trigger(api, session_id) else { return false };
    let is_for = |id: &str| triggers.iter().any(|trigger| trigger.id == id && trigger.input.team == team_id);
    !team_id.is_empty() && triggers.iter().any(|trigger| trigger.id == own && (trigger.input.team == team_id || trigger.input.may_start.iter().any(|id| is_for(id))))
}

/// Whether a session would get more than its own rights by starting this pipeline: the user is asked then.
pub(super) fn team_needs_approval(calling: Option<&SessionInfo>, team: &Team) -> bool {
    calling.is_some_and(|calling| {
        let own = rank(&calling.permission_mode);
        let agents = team.input.members.iter().filter_map(|member| member.permission_mode.as_ref());
        has_widened_team(team) || std::iter::once(&team.input.permission_mode).chain(agents).any(|mode| rank(mode) > own)
    })
}

/// [`team_needs_approval`] for a trigger, which a run lists in mayStart to start it without asking.
pub(super) fn trigger_needs_approval(api: &dyn OpenSpaceApi, calling: Option<&SessionInfo>, trigger: &Trigger) -> bool {
    let Some(calling) = calling.filter(|calling| !run_may_start(api, &calling.id, &trigger.id)) else { return false };
    let team = Some(&trigger.input.team).filter(|id| !id.is_empty()).and_then(|id| api.teams().into_iter().find(|each| each.id == *id));
    starts_with_rights(api, trigger)
        || match team {
            Some(team) => team_needs_approval(Some(calling), &team),
            None => rank(&trigger.input.permission_mode) > rank(&calling.permission_mode),
        }
}
