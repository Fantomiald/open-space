//! The rules of Settings > Tags and sections.

use std::collections::HashSet;

use serde_json::{Value, json};
use shared::lists::tag_rules::{MAX_RULES, home_relative_path, parse_rule, seen_repos, status_rows};
use shared::lists::tags::{MAX_SAVED_TAGS, is_saved_tag};
use shared::types::{RuleAction, RuleActionKind, TagRule, TagRules};

use super::merged;
use crate::base::json::{Json, as_json};
use crate::base::order;
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, text};

fn current(call: &ToolCall<'_>) -> TagRules {
    call.api.settings().tag_rules.unwrap_or_else(|| TagRules { rules: Vec::new(), status: None })
}

fn status_of(rules: &TagRules) -> &[TagRule] {
    rules.status.as_ref().map_or(&[], |status| &status.rows)
}

fn all_ids(rules: &TagRules) -> Vec<String> {
    status_of(rules).iter().chain(&rules.rules).map(|rule| rule.id.clone()).collect()
}

fn unknown_rule(rules: &TagRules, id: &str) -> ToolResult {
    Ok(failure((st().tag_rules.unknown)(id, &all_ids(rules))))
}

/// Saves the rules; a tag they add joins the user's tags.
async fn save_rules(call: &ToolCall<'_>, rules: Value, actions: impl Iterator<Item = &RuleAction>) -> Result<(), String> {
    let saved = call.api.settings().saved_tags;
    let mut added: Vec<&str> = Vec::new();
    for action in actions.filter(|action| action.kind == RuleActionKind::Add) {
        if !added.contains(&action.value.as_str()) && !is_saved_tag(&saved, &action.value) {
            added.push(&action.value);
        }
    }
    let mut changes = Json::from_iter([("tagRules".to_owned(), rules)]);
    if !added.is_empty() {
        let new = added.iter().map(|name| json!({ "name": name, "hint": "" }));
        let tags: Vec<Value> = saved.iter().map(|tag| json!(tag)).chain(new).take(MAX_SAVED_TAGS).collect();
        changes.insert("savedTags".to_owned(), Value::Array(tags));
    }
    call.api.change_settings(changes).await
}

/// `Math.max(0, Math.min(length, Math.floor(position)))`.
fn place(position: f64, length: usize) -> usize {
    position.floor().clamp(0.0, length as f64) as usize
}

/// The rules with one list of theirs replaced: the status rows, or the others. No rows: no status group.
fn with_list(rules: &TagRules, in_status: bool, list: Vec<TagRule>) -> TagRules {
    let mut next = rules.clone();
    if !in_status {
        next.rules = list;
    } else if list.is_empty() {
        next.status = None;
    } else if let Some(status) = &mut next.status {
        status.rows = list;
    }
    next
}

pub(super) async fn list(call: ToolCall<'_>) -> ToolResult {
    let settings = call.api.settings();
    let home = std::env::home_dir().unwrap_or_default().to_string_lossy().into_owned();
    let relative = |folder: &str| home_relative_path(&home, folder);
    let sessions = call.api.sessions();
    let repos: Vec<Value> = seen_repos(sessions.iter().map(|session| session.repo.as_ref()), order::compare)
        .iter()
        .map(|folder| {
            let repos: Vec<Value> = folder.repos.iter().map(|repo| json!({ "path": relative(&repo.main), "sessions": repo.count, "workingCopies": repo.copies })).collect();
            json!({ "folder": relative(&folder.folder), "sessions": folder.count, "repos": repos })
        })
        .collect();
    let tags: Vec<&str> = settings.saved_tags.iter().map(|tag| tag.name.as_str()).collect();
    let sections: Vec<String> = call.sections().sections.into_iter().map(|section| section.name).collect();
    let shown = json!({ "repos": repos, "tags": tags, "sections": sections });
    Ok(json_text(&merged(json!(current(&call)), as_json(&shown))))
}

pub(super) async fn save(call: ToolCall<'_>) -> ToolResult {
    let rules = current(&call);
    let id = call.string("id");
    let in_status = !id.is_empty() && status_of(&rules).iter().any(|row| row.id == id);
    let list = if in_status { status_of(&rules) } else { &rules.rules };
    let at = list.iter().position(|rule| rule.id == id);
    if !id.is_empty() && at.is_none() && !in_status {
        return unknown_rule(&rules, id);
    }
    if at.is_none() && rules.rules.len() >= MAX_RULES {
        return Ok(failure((st().tag_rules.full)(MAX_RULES as f64)));
    }
    let mut given = call.args.clone();
    match at {
        Some(_) => given.insert("id".into(), json!(id)),
        None => given.remove("id"),
    };
    let mut taken: HashSet<String> = all_ids(&rules).into_iter().filter(|each| each != id).collect();
    let Some(rule) = parse_rule(&Value::Object(given), &mut taken) else { return Ok(failure(st().tag_rules.invalid)) };
    let mut next: Vec<TagRule> = list.iter().filter(|each| each.id != rule.id).cloned().collect();
    let to = call.arg("position").as_f64().map_or_else(|| at.unwrap_or(next.len()), |position| place(position, next.len()));
    next.insert(to, rule.clone());
    save_rules(&call, json!(with_list(&rules, in_status, next)), rule.actions.iter()).await?;
    Ok(json_text(&rule))
}

/// delete_tag_rule and move_tag_rule: the rule taken out, then put back at `to` when it is moved.
async fn take_out(call: ToolCall<'_>, moves: bool) -> ToolResult {
    let rules = current(&call);
    let id = call.string("id");
    let in_status = status_of(&rules).iter().any(|row| row.id == id);
    let list = if in_status { status_of(&rules) } else { &rules.rules };
    let Some(rule) = list.iter().find(|rule| rule.id == id) else { return unknown_rule(&rules, id) };
    let mut next: Vec<TagRule> = list.iter().filter(|each| each.id != id).cloned().collect();
    if moves {
        let asked = call.arg("position");
        let position = asked.as_f64().or_else(|| asked.as_str()?.trim().parse().ok()).filter(|position: &f64| !position.is_nan()).unwrap_or(0.0);
        next.insert(place(position, next.len()), rule.clone());
    }
    let ids: Vec<String> = next.iter().map(|each| each.id.clone()).collect();
    save_rules(&call, json!(with_list(&rules, in_status, next)), std::iter::empty()).await?;
    Ok(if moves { json_text(&ids) } else { text("deleted") })
}

pub(super) async fn delete(call: ToolCall<'_>) -> ToolResult {
    take_out(call, false).await
}

pub(super) async fn move_rule(call: ToolCall<'_>) -> ToolResult {
    take_out(call, true).await
}

/// A row that also files the session in a section named like its tag, or no longer does.
fn filing(mut row: TagRule, with_sections: bool) -> TagRule {
    row.actions.retain(|action| action.kind != RuleActionKind::Section);
    if with_sections && let Some(tag) = row.actions.iter().find(|action| action.kind == RuleActionKind::Add) {
        let value = tag.value.clone();
        row.actions.push(RuleAction { kind: RuleActionKind::Section, value });
    }
    row
}

pub(super) async fn status(call: ToolCall<'_>) -> ToolResult {
    let rules = current(&call);
    if call.arg("delete").as_bool() == Some(true) {
        if rules.status.is_none() {
            return Ok(failure(st().tag_rules.no_status));
        }
        save_rules(&call, json!({ "rules": rules.rules }), std::iter::empty()).await?;
        return Ok(text("deleted"));
    }
    let with_sections = call.arg("sections").as_bool() != Some(false);
    let before = rules.status.as_ref().filter(|_| call.arg("reset").as_bool() != Some(true));
    let rows: Vec<TagRule> = match before {
        Some(before) if call.args.contains_key("sections") => before.rows.iter().map(|row| filing(row.clone(), with_sections)).collect(),
        Some(before) => before.rows.clone(),
        None => status_rows(with_sections),
    };
    let repos = if call.arg("repos").is_array() { call.arg("repos").clone() } else { json!(before.map(|before| before.repos.clone()).unwrap_or_default()) };
    let on = call.arg("on").as_bool().unwrap_or_else(|| before.is_none_or(|before| before.on));
    let next = json!({ "rules": rules.rules, "status": { "on": on, "repos": repos, "rows": rows } });
    save_rules(&call, next, rows.iter().flat_map(|row| &row.actions)).await?;
    Ok(json_text(&call.api.settings().tag_rules.and_then(|rules| rules.status)))
}
