//! The user's own sections of the session list: pinning, filing and listing.

use crate::base::random_hex;
use std::collections::HashSet;

use serde_json::{Value, json};
use shared::automation::teams::asks_user;
use shared::lists::list_sections::{
    Listed, MAX_SECTIONS, add_section, pin_session, place_run, place_session, placement_of, remove_section, rename_section, section_holding, section_name, shift_section,
};
use shared::types::{ListSection, ListSections, MemberStep, SessionInfo, SessionState, TeamRun};

use super::{find_section, known, no_such_section};
use crate::base::json::as_boolean;
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, name_on_screen, text};

/// What a section is told of a session.
fn listed(session: &SessionInfo) -> Listed<'_> {
    Listed { id: &session.id, run_id: session.team.as_ref().map(|team| team.run_id.as_str()), tags: session.tags.as_deref().unwrap_or_default() }
}

fn listed_run(run: &TeamRun) -> Listed<'_> {
    Listed { id: &run.id, run_id: Some(&run.id), tags: run.tags.as_deref().unwrap_or_default() }
}

fn run_of(call: &ToolCall<'_>, id: &str) -> Result<TeamRun, String> {
    call.api.team_runs().into_iter().find(|run| run.id == id).ok_or_else(|| (st().teams.mcp.no_run)(id))
}

pub(super) async fn pin(call: ToolCall<'_>) -> ToolResult {
    let Some(pinned) = as_boolean(call.arg("pinned")) else { return Ok(failure(st().triggers.mcp.no_enabled)) };
    let current = call.sections();
    let run_id = call.string("runId");
    let changed = if run_id.is_empty() {
        let target = call.target_id();
        if target.is_empty() {
            return Ok(failure(st().triggers.mcp.no_target));
        }
        pin_session(&current, listed(&call.session(target)?), pinned)
    } else {
        run_of(&call, run_id)?;
        pin_session(&current, Listed { id: run_id, run_id: Some(run_id), tags: &[] }, pinned)
    };
    call.api.save_list_sections(changed).await?;
    Ok(text(if pinned { "pinned" } else { "unpinned" }))
}

pub(super) async fn manage(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let Some(asked) = call.arg("section").as_str() else { return Ok(failure(mcp.no_section)) };
    let automations = of_automations(&call)?;
    let current = if automations { automation_sections(&call) } else { call.sections() };
    let wanted = section_name(asked);
    if call.arg("create").as_bool() == Some(true) {
        return make(&call, current, automations).await;
    }
    let Some(section) = find_section(&current, &wanted) else { return no_such_section(&current, &wanted) };
    let renamed = if trim(call.string("rename")).is_empty() { String::new() } else { section_name(call.string("rename")) };
    let shift = match call.args.get("move").map(Value::as_str) {
        None => None,
        Some(Some("up")) => Some(-1),
        Some(Some("down")) => Some(1),
        Some(_) => return Ok(failure(mcp.bad_move)),
    };
    let deleted = call.arg("delete").as_bool() == Some(true);
    if !deleted && renamed.is_empty() && shift.is_none() {
        return Ok(failure(mcp.no_section_change));
    }
    let mut next = current.clone();
    if deleted {
        next = remove_section(&next, &section.id);
    } else {
        if !renamed.is_empty() {
            next = rename_section(&next, &section.id, &renamed);
        }
        if let Some(by) = shift {
            next = shift_section(&next, &section.id, by);
        }
    }
    let names: Vec<&str> = next.sections.iter().map(|each| each.name.as_str()).collect();
    let mut shown = json!({ "sections": names });
    if deleted {
        shown["deleted"] = json!(section.name);
    }
    keep(&call, next, automations).await?;
    Ok(json_text(&shown))
}

async fn keep(call: &ToolCall<'_>, sections: ListSections, automations: bool) -> Result<(), String> {
    if automations { call.api.save_automation_sections(sections).await } else { call.api.save_list_sections(sections).await }
}

/// Makes an empty section, unless there is one of that name.
async fn make(call: &ToolCall<'_>, mut sections: ListSections, automations: bool) -> ToolResult {
    match section_asked(call, &mut sections) {
        Ok(Some(_)) => {}
        Ok(None) => return Ok(failure(st().triggers.mcp.no_section)),
        Err(refused) => return refused,
    }
    keep(call, sections.clone(), automations).await?;
    let names: Vec<&str> = sections.sections.iter().map(|each| each.name.as_str()).collect();
    Ok(json_text(&json!({ "sections": names })))
}

fn automation_sections(call: &ToolCall<'_>) -> ListSections {
    call.api.settings().automation_sections.unwrap_or_else(|| ListSections { sections: Vec::new(), placed: Default::default(), pinned: None })
}

/// Whether the sections asked for are those of the Pipelines and Automations pages, not of the sessions.
fn of_automations(call: &ToolCall<'_>) -> Result<bool, String> {
    match call.args.get("of").map(Value::as_str) {
        None | Some(Some("sessions")) => Ok(false),
        Some(Some("pipelines")) => Ok(true),
        Some(_) => Err(st().triggers.mcp.bad_sections.to_owned()),
    }
}

/// The section asked for, made when it is to be; none for "".
fn section_asked(call: &ToolCall<'_>, sections: &mut ListSections) -> Result<Option<ListSection>, ToolResult> {
    let mcp = &st().triggers.mcp;
    let Some(asked) = call.arg("section").as_str() else { return Err(Ok(failure(mcp.no_section))) };
    let wanted = section_name(asked);
    let found = find_section(sections, &wanted).cloned();
    if wanted.is_empty() || found.is_some() {
        return Ok(found);
    }
    if call.arg("create").as_bool() != Some(true) {
        return Err(no_such_section(sections, &wanted));
    }
    if sections.sections.len() >= MAX_SECTIONS {
        return Err(Ok(failure((mcp.too_many_sections)(MAX_SECTIONS as f64))));
    }
    *sections = add_section(sections, &random_hex(4), &wanted);
    Ok(sections.sections.last().cloned())
}

/// Files a pipeline or an automation in the sections of their pages.
async fn move_automation(call: &ToolCall<'_>, id: &str) -> ToolResult {
    let mut sections = automation_sections(call);
    let section = match section_asked(call, &mut sections) {
        Ok(section) => section,
        Err(refused) => return refused,
    };
    let placed = place_session(&sections, id, section.as_ref().map(|section| section.id.as_str()));
    call.api.save_automation_sections(placed).await?;
    let names: Vec<&str> = sections.sections.iter().map(|each| each.name.as_str()).collect();
    Ok(json_text(&json!({ "movedTo": section.as_ref().map_or("To sort", |section| &section.name), "sections": names })))
}

pub(super) async fn move_to(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let (pipeline, trigger) = (call.string("pipelineId"), call.string("triggerId"));
    if !pipeline.is_empty() {
        if !call.api.teams().iter().any(|team| team.id == pipeline) {
            return Ok(failure(st().teams.unknown));
        }
        return move_automation(&call, pipeline).await;
    }
    if !trigger.is_empty() {
        if !call.api.triggers().iter().any(|each| each.id == trigger) {
            return Ok(failure(st().triggers.errors.unknown));
        }
        return move_automation(&call, trigger).await;
    }
    let run_id = call.string("runId");
    let target = match call.string("sessionId") {
        "" if run_id.is_empty() => call.own_id().unwrap_or_default(),
        asked => asked,
    };
    let run = if run_id.is_empty() { None } else { Some(run_of(&call, run_id)?) };
    let moved = call.session_of(target).filter(|_| !target.is_empty());
    if run.is_none() && moved.is_none() {
        return Ok(failure((mcp.no_session)(target)));
    }
    let mut sections = call.sections();
    let section = match section_asked(&call, &mut sections) {
        Ok(section) => section,
        Err(refused) => return refused,
    };
    let id = section.as_ref().map(|section| section.id.as_str());
    let run_of_moved = run.map(|run| run.id).or_else(|| moved.as_ref().and_then(|moved| Some(moved.team.as_ref()?.run_id.clone())));
    let placed = match &run_of_moved {
        Some(run_id) => {
            let members: Vec<String> =
                call.api.sessions().into_iter().filter(|session| session.team.as_ref().is_some_and(|team| team.run_id == *run_id)).map(|session| session.id).collect();
            place_run(&sections, run_id, &members, id)
        }
        None => place_session(&sections, target, id),
    };
    call.api.save_list_sections(placed.clone()).await?;
    let by_tag = call.api.settings().sections_by_tag;
    let shown_in = moved.as_ref().and_then(|moved| {
        let held = placement_of(&placed, listed(moved), by_tag)?;
        placed.sections.iter().find(|each| each.id == held)
    });
    let held_by_tag = shown_in
        .filter(|shown| Some(shown.id.as_str()) != id)
        .map(|shown| format!("{}: a tag of the session files it there, the tag wins; take the tag off (tag_session remove) to move it", shown.name));
    let names: Vec<&str> = sections.sections.iter().map(|each| each.name.as_str()).collect();
    let moved_to = section.as_ref().map_or("To sort", |section| &section.name);
    Ok(json_text(&known(json!({ "movedTo": moved_to, "run": run_of_moved, "heldByTag": held_by_tag, "sections": names }))))
}

fn run_state(run: &TeamRun, open: &[&SessionInfo]) -> &'static str {
    let is = |states: &[SessionState]| open.iter().any(|session| states.contains(&session.state));
    if run.ended == Some(true) {
        "ended"
    } else if run.halted == Some(true) {
        "halted"
    } else if is(&[SessionState::Perm]) || run.members.iter().any(|member| asks_user(run, member, None) || member.step == MemberStep::Blocked) {
        "perm"
    } else if is(&[SessionState::Work, SessionState::Starting]) {
        "work"
    } else {
        "wait"
    }
}

/// What a section of the Pipelines and Automations pages holds, with the names of them all.
fn list_automations(call: &ToolCall<'_>, asked: &str) -> ToolResult {
    let current = automation_sections(call);
    let wanted = section_name(asked);
    let section = find_section(&current, &wanted);
    if !wanted.is_empty() && section.is_none() {
        return no_such_section(&current, &wanted);
    }
    let (teams, triggers) = (call.api.teams(), call.api.triggers());
    let pipelines = teams.iter().map(|team| ("pipeline", &team.id, &team.input.name));
    let entries: Vec<Value> = pipelines
        .chain(triggers.iter().map(|trigger| ("trigger", &trigger.id, &trigger.input.name)))
        .filter(|(_, id, _)| section_holding(&current, id).map(|held| &held.id) == section.map(|section| &section.id))
        .map(|(kind, id, name)| json!({ "id": id, "kind": kind, "name": name }))
        .collect();
    let names: Vec<&str> = current.sections.iter().map(|each| each.name.as_str()).collect();
    Ok(json_text(&json!({ "section": section.map_or("To sort", |section| &section.name), "entries": entries, "sections": names })))
}

pub(super) async fn list(call: ToolCall<'_>) -> ToolResult {
    let Some(asked) = call.arg("section").as_str() else { return Ok(failure(st().triggers.mcp.no_section)) };
    if of_automations(&call)? {
        return list_automations(&call, asked);
    }
    let current = call.sections();
    let wanted = section_name(asked);
    let section = find_section(&current, &wanted);
    if !wanted.is_empty() && section.is_none() {
        return no_such_section(&current, &wanted);
    }
    let ids: HashSet<&str> = current.sections.iter().map(|each| each.id.as_str()).collect();
    let in_section = |placed: Option<&str>| match section {
        Some(section) => placed == Some(section.id.as_str()),
        None => placed.is_none_or(|placed| !ids.contains(placed)),
    };
    let all = call.api.sessions();
    let runs = call.api.team_runs();
    let by_tag = call.api.settings().sections_by_tag;
    let mut entries: Vec<Value> = Vec::new();
    for run in &runs {
        let members: Vec<&SessionInfo> = all.iter().filter(|session| session.team.as_ref().is_some_and(|team| team.run_id == run.id)).collect();
        let open: Vec<&SessionInfo> = members.iter().copied().filter(|session| session.state != SessionState::Closed).collect();
        let placed = placement_of(&current, listed_run(run), by_tag).or_else(|| members.iter().find_map(|session| current.placed.get(&session.id).map(String::as_str)));
        let gone = if run.ended == Some(true) { section.is_none() } else { open.is_empty() };
        if !in_section(placed) || gone {
            continue;
        }
        let sessions: Vec<Value> = members.iter().map(|session| json!({ "id": session.id, "name": session.name, "state": session.state })).collect();
        entries.push(json!({ "id": run.id, "kind": "run", "name": run.team_name, "state": run_state(run, &open), "task": slice(&run.task, 0, Some(300)), "sessions": sessions }));
    }
    for session in &all {
        let in_a_run = session.team.as_ref().is_some_and(|team| runs.iter().any(|run| run.id == team.run_id));
        if session.state == SessionState::Closed || in_a_run || !in_section(placement_of(&current, listed(session), by_tag)) {
            continue;
        }
        entries.push(known(json!({
            "id": session.id, "kind": "session", "name": name_on_screen(session), "state": session.state,
            "tags": session.tags.as_ref().filter(|tags| !tags.is_empty()),
            "branch": session.worktree.as_ref().map(|worktree| &worktree.branch),
        })));
    }
    Ok(json_text(&json!({ "section": section.map_or("To sort", |section| &section.name), "entries": entries })))
}
