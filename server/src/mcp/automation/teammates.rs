//! The tools of a pipeline's own agents: pipeline_status, pipeline_say, pipeline_verdict, pipeline_rename, pipeline_tag,
//! pipeline_send_back, pipeline_recruit and start_pipeline_agent.

use serde_json::{Value, json};
use shared::automation::teams::LEAD;
use shared::lists::js::squeeze;
use shared::lists::tags::{MAX_TAGS, with_tags, without_tag};
use shared::types::{MemberStep, TeamMember, TeamRun, TeamWait};

use super::string;
use crate::automation::teams::Lot;
use crate::base::json::as_array;
use crate::base::text::{slice, trim};
use crate::i18n::st;
use crate::mcp::server::{Caller, SendBackRefusal, TeamGone, ToolCall, ToolResult, VerdictRefusal, json_text, text};

/// The calling session, the run it belongs to and who it is in it (the lead, or an agent's id).
fn own<'a>(call: &ToolCall<'a>) -> Result<(&'a str, TeamRun, String), String> {
    let found = match call.caller {
        Caller::Session(id) => call.api.team_of(id).map(|(run, member)| (id.as_str(), run, member)),
        _ => None,
    };
    found.ok_or_else(|| st().teams.mcp.not_in_team.to_owned())
}

/// The agents of a run: its own copy, else its pipeline's.
fn roster(call: &ToolCall<'_>, run: &TeamRun) -> Vec<TeamMember> {
    let pipeline = || call.api.teams().into_iter().find(|team| team.id == run.team_id).map(|team| team.input.members);
    run.crew.as_ref().map(|crew| crew.members.clone()).or_else(pipeline).unwrap_or_default()
}

/// The agent a tool names by first name, "@" or not.
fn named<'a>(call: &ToolCall<'_>, roster: &'a [TeamMember]) -> Result<&'a TeamMember, String> {
    let typed = trim(string(call.args, "name"));
    let wanted = typed.strip_prefix('@').unwrap_or(typed).to_lowercase();
    roster.iter().find(|member| member.name.to_lowercase() == wanted).ok_or_else(|| {
        let names: Vec<String> = roster.iter().map(|member| member.name.clone()).collect();
        (st().teams.mcp.no_teammate)(&names)
    })
}

pub(super) fn status(call: &ToolCall<'_>) -> ToolResult {
    let (_, run, _) = own(call)?;
    Ok(json_text(&call.api.team_status(&run.id)))
}

pub(super) async fn say(call: ToolCall<'_>) -> ToolResult {
    let (session, run, _) = own(&call)?;
    let words = trim(string(call.args, "text"));
    if words.is_empty() {
        return Err(st().triggers.mcp.no_text.to_owned());
    }
    let news = call.args.get("news") == Some(&Value::Bool(true));
    let said = &st().teams.mcp;
    let sent = match call.api.team_say(session, words, news).await? {
        Ok(sent) => sent,
        Err(TeamGone::Ended) => return Err(said.ended.to_owned()),
        Err(TeamGone::NotInTeam) => return Err(said.not_in_team.to_owned()),
    };
    if sent.halted || sent.paused {
        return Ok(text(if sent.halted { said.halted } else { said.paused }));
    }
    let mut answer = if sent.to.is_empty() { "posted".to_owned() } else { format!("sent to {}", sent.to.join(", ")) };
    if let Some(lost) = call.api.team_lost_tags(&run.id, words).filter(|lost| !lost.tags.is_empty()) {
        answer = format!("{answer}. {}", (said.no_such_tag)(&lost.tags, &lost.names));
    }
    Ok(text(answer))
}

pub(super) async fn start(call: ToolCall<'_>) -> ToolResult {
    let (_, run, member) = own(&call)?;
    let said = &st().teams.mcp;
    if member != LEAD {
        return Err(said.lead_only.to_owned());
    }
    let roster = roster(&call, &run);
    let wanted = named(&call, &roster)?;
    if run.halted == Some(true) {
        return Err(said.halted_start.to_owned());
    }
    let waits_for_lead = matches!(wanted.wait, Some(TeamWait::Lead { .. })) && run.members.iter().any(|each| each.member_id == wanted.id && each.step == MemberStep::Ready);
    if wanted.script.is_some() && !waits_for_lead {
        return Err((said.script_start)(&wanted.name));
    }
    if !call.api.start_teammate(&run.id, &wanted.id).await? {
        return Err((said.cannot_start)(&wanted.name));
    }
    Ok(text("started"))
}

pub(super) async fn send_back(call: ToolCall<'_>) -> ToolResult {
    let (_, run, from) = own(&call)?;
    let said = &st().teams.mcp;
    let roster = roster(&call, &run);
    let member = named(&call, &roster)?;
    // a script runs again by itself after a KO: an agent sending it back would run it at will, past the user's go
    if member.script.is_some() {
        return Err((said.script_send_back)(&member.name));
    }
    match call.api.team_send_back(&run.id, &member.id, string(call.args, "note"), &from).await? {
        Ok(()) => Ok(text(format!("sent back to {}", member.name))),
        Err(refusal) => Err(match refusal {
            SendBackRefusal::Unknown => said.send_back.unknown,
            SendBackRefusal::Ended => said.send_back.ended,
            SendBackRefusal::Own => said.send_back.self_,
            SendBackRefusal::NotDone => said.send_back.not_done,
            SendBackRefusal::TooMany => said.send_back.too_many,
            SendBackRefusal::ByVerdict => said.send_back.by_verdict,
        }
        .to_owned()),
    }
}

pub(super) async fn rename(call: ToolCall<'_>) -> ToolResult {
    let (_, run, member) = own(&call)?;
    let said = &st().teams.mcp;
    if member != LEAD {
        return Err(said.rename_lead_only.to_owned());
    }
    let wanted = squeeze(string(call.args, "name"));
    if wanted.is_empty() {
        return Err(said.no_run_name.to_owned());
    }
    call.api.rename_team_run(&run.id, &wanted).await?;
    Ok(json_text(&json!({ "name": slice(&wanted, 0, Some(60)) })))
}

pub(super) async fn tag(call: ToolCall<'_>) -> ToolResult {
    let (_, run, _) = own(&call)?;
    let said = &st().triggers.mcp;
    let current = run.tags.clone().unwrap_or_default();
    // one tag, never a list
    let tag = string(call.args, "tag").split(',').map(trim).collect::<Vec<_>>().join(" ");
    let tag = trim(&tag);
    let remove = call.args.get("remove") == Some(&Value::Bool(true));
    let tags = if remove { without_tag(&current, tag) } else { with_tags(&current, tag) };
    if tags.len() == current.len() {
        return Err(if remove {
            (said.no_such_tag)(&current)
        } else if tags.len() >= MAX_TAGS {
            (said.too_many_tags)(MAX_TAGS as f64)
        } else {
            said.no_tag.to_owned()
        });
    }
    call.api.tag_team_run(&run.id, tags.clone()).await?;
    Ok(json_text(&json!({ "tags": tags })))
}

pub(super) async fn verdict(call: ToolCall<'_>) -> ToolResult {
    let said = &st().teams.mcp;
    let Caller::Session(session) = call.caller else { return Err(said.not_in_team.to_owned()) };
    let ok = call.args.get("ok") == Some(&Value::Bool(true));
    match call.api.team_verdict(session, ok, string(call.args, "reason"), texts(call.args.get("agents"))).await? {
        Ok(()) => Ok(text(if ok { "ok" } else { "ko" })),
        Err(VerdictRefusal::Unnamed(names)) => Err((said.verdict_unnamed)(&names)),
        Err(refusal) => Err(match refusal {
            VerdictRefusal::NotInTeam => said.not_in_team,
            VerdictRefusal::Ended => said.ended,
            VerdictRefusal::Lead => said.verdict_lead,
            VerdictRefusal::Done => said.verdict_after_done,
            VerdictRefusal::Unnamed(_) => unreachable!("answered above"),
        }
        .to_owned()),
    }
}

fn texts(list: Option<&Value>) -> Vec<String> {
    list.map_or(&[][..], as_array).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// Adds an agent for each lot to the calling agent's run; a lot is read for its four fields, and nothing else.
pub(super) async fn recruit(call: ToolCall<'_>) -> ToolResult {
    let (session, ..) = own(&call)?;
    let lots = call.args.get("lots").map_or(&[][..], as_array).iter().filter_map(Value::as_object);
    let lots = lots.map(|lot| Lot {
        name: string(lot, "name").to_owned(),
        task: string(lot, "task").to_owned(),
        folders: texts(lot.get("folders")),
        model: string(lot, "model").to_owned(),
    });
    let names = call.api.team_recruit(session, lots.collect()).await?;
    Ok(text((st().teams.mcp.recruit.done)(&names)))
}
