//! What Snowkite knows, as a mod sees it (`src/state/mods.ts`): the quota, the costs, the pipeline it names, and
//! what stands between it and its service (`src/state/mod-services.ts`). The sessions are in [`super::modview`].

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::protocol::{CostReport, MemberStep, Mod, Quota, TeamsState};
use crate::rules::js;
use crate::rules::usage::{cost_of, day_of, model_name};

const DAY_MS: f64 = 86_400_000.0;

/// The quota as a mod sees it: each window's share used (0 to 1) and when it starts again.
pub fn quota_for_mods(quota: Option<&Quota>) -> Value {
    quota.map_or(Value::Null, |quota| json!({ "fiveHour": quota.five_hour, "resetsAt": quota.resets_at, "windows": quota.windows }))
}

/// The pipeline a mod's mod.json names, as the mod sees it: its agents in order, and each of its runs with where they
/// are (latest first).
pub fn pipeline_for_mods(state: &TeamsState, id: Option<&str>) -> Value {
    let Some(team) = state.teams.iter().find(|team| Some(team.id.as_str()) == id) else { return Value::Null };
    let mut runs: Vec<_> = state.runs.iter().filter(|run| run.team_id == team.id).collect();
    runs.sort_by(|a, b| b.at.total_cmp(&a.at));
    let members = &team.input.members;
    let runs: Vec<Value> = runs
        .iter()
        .map(|run| {
            let steps: Vec<Value> = run
                .members
                .iter()
                .map(|member| {
                    let named = member.name.as_deref().or_else(|| members.iter().find(|each| each.id == member.member_id).map(|each| each.name.as_str()));
                    let state = match member.step {
                        MemberStep::Started | MemberStep::Blocked => "now",
                        MemberStep::Done => "done",
                        MemberStep::Failed | MemberStep::Interrupted => "failed",
                        _ => "next",
                    };
                    json!({ "name": named.unwrap_or_default(), "state": state, "blocked": member.step == MemberStep::Blocked, "startedAt": member.started_at })
                })
                .collect();
            json!({ "id": run.id, "task": run.task, "at": run.at, "ended": run.ended == Some(true), "halted": run.halted == Some(true), "steps": steps })
        })
        .collect();
    let steps: Vec<Value> = members.iter().map(|member| json!({ "name": member.name, "job": member.job })).collect();
    json!({ "id": team.id, "name": team.input.name, "steps": steps, "runs": runs })
}

/// What stands between a mod and its service, no more than that: neither the account nor a key. `here`: false on a linked
/// phone, where nothing connects. `connections`: how many times the user connected a mod: a key given again or another
/// account is a new connection, though nothing else tells it apart.
pub fn connection_for_mods(of: &Mod, here: bool, connections: u64) -> Value {
    let problem = match (here, of.connected) {
        (false, _) => Some("computer"),
        (true, false) => Some("connect"),
        (true, true) => None,
    };
    let through = if of.uses.is_some() { "account" } else { "keys" };
    let at = format!("{connections} {}", of.uses.as_deref().unwrap_or_default());
    json!({ "service": of.connection, "connected": problem.is_none(), "problem": problem, "through": through, "at": at })
}

fn folder_name(folder: &str) -> &str {
    folder.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(folder)
}

fn cents(dollars: f64) -> f64 {
    js::round(dollars * 100.0) / 100.0
}

fn add(totals: &mut Vec<(String, f64)>, name: &str, usd: f64) {
    match totals.iter_mut().find(|(each, _)| each == name) {
        Some((_, total)) => *total += usd,
        None => totals.push((name.to_owned(), usd)),
    }
}

fn ranked(totals: Vec<(String, f64)>) -> Vec<Value> {
    let mut rows: Vec<(String, f64)> = totals.into_iter().map(|(name, usd)| (name, cents(usd))).filter(|(_, usd)| *usd > 0.0).collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows.into_iter().map(|(name, usd)| json!({ "name": name, "usd": usd })).collect()
}

/// What Claude Code spent, as a mod sees it: dollars at the API's list prices per day (oldest first, every day of the
/// last `days` there, even an empty one), per project and per model over those days.
pub fn costs_for_mods(report: Option<&CostReport>, now: f64, days: u32, zone: &TimeZone) -> Value {
    let Some(report) = report else { return Value::Null };
    let mut per_day: Vec<(String, f64, u64)> = (0..days).rev().map(|back| (day_of(now - f64::from(back) * DAY_MS, zone), 0.0, 0)).collect();
    per_day.dedup_by(|a, b| a.0 == b.0);
    let (mut models, mut projects) = (Vec::new(), Vec::new());
    for row in &report.models {
        let Some((_, total, turns)) = per_day.iter_mut().find(|(day, ..)| *day == row.day) else { continue };
        let usd = cost_of(&row.model, &row.tokens, row.fast, None);
        *total += usd;
        *turns += row.turns;
        add(&mut models, &model_name(&row.model), usd);
    }
    for row in report.projects.iter().filter(|row| per_day.iter().any(|(day, ..)| *day == row.day)) {
        add(&mut projects, folder_name(&row.project), cost_of(&row.model, &row.tokens, row.fast, None));
    }
    let daily: Vec<(String, f64, u64)> = per_day.into_iter().map(|(day, usd, turns)| (day, cents(usd), turns)).collect();
    let today = daily.last().map_or(0.0, |day| day.1);
    let total = cents(daily.iter().map(|day| day.1).sum());
    let daily: Vec<Value> = daily.into_iter().map(|(day, usd, turns)| json!({ "day": day, "usd": usd, "turns": turns })).collect();
    json!({ "scanning": report.scanning, "days": daily, "today": today, "total": total, "models": ranked(models), "projects": ranked(projects) })
}

#[cfg(test)]
mod tests;
