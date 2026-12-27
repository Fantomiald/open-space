//! The answers of the MCP server, short. A list's row holds what is needed to choose, the whole of
//! one is asked by id or name; a change answers what changed. The external program keeps the whole, indented answers its
//! scripts read (a list is short if it asks so with full: false). Nobody else gets a whole list: a small model asked for
//! one to read a single item, so `full` is not in the tools' schema and counts for the external program alone.

use std::path::PathBuf;

use serde_json::json;
use shared::automation::triggers::{DEFAULT_HOOK_RUNS, changed_fields};
use shared::lists::session_names::display_name;
use shared::types::{Num, SessionInfo, Team, Trigger, TriggerInput, TriggerKind};

use super::{failure, text as answer_text};
use crate::base::json::{Json, Value, as_array, as_boolean, as_json, as_string, stringify, stringify_pretty};
use crate::base::text;
use crate::files::guard::paths::{is_within, resolve_directory};

/// The field a list is filtered by besides the name and the folder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Filter {
    State,
    Enabled,
}

/// What a list tool shows.
pub trait Listed {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    /// another name it is found by
    fn other_name(&self) -> Option<&str> {
        None
    }
    fn cwd(&self) -> &str;
    /// its value of the field filtered by, as the answer writes it
    fn field(&self, filter: Filter) -> Value;
}

pub struct Listing<'a, T> {
    pub tool: &'a str,
    /// what a short row does not say, as the note tells it
    pub left_out: &'a str,
    pub filter: Option<Filter>,
    pub short: &'a dyn Fn(&T) -> Value,
    pub whole: &'a dyn Fn(&T) -> Value,
}

fn names<T: Listed>(item: &T) -> impl Iterator<Item = &str> {
    std::iter::once(item.name()).chain(item.other_name())
}

/// The answer of a list tool: `items` are those the caller may see, `args` what it asked of them.
pub fn list_answer<T: Listed>(items: &[T], args: &Json, external: bool, list: &Listing<T>) -> Value {
    let arg = |key: &str| args.get(key).unwrap_or(&Value::Null);
    let ids: Vec<&str> = as_array(arg("ids")).iter().filter_map(Value::as_str).filter(|id| !id.is_empty()).collect();
    let is_named = |item: &T, asked: &str| item.id() == asked || names(item).any(|name| name.to_lowercase() == asked.to_lowercase());
    let unknown: Vec<&str> = ids.iter().copied().filter(|asked| !items.iter().any(|item| is_named(item, asked))).collect();
    if !ids.is_empty() && unknown.len() == ids.len() {
        return failure(format!("Not found: {}. Call {} without ids to see them all.", unknown.join(", "), list.tool));
    }
    let whole = !ids.is_empty() || (external && as_boolean(arg("full")) != Some(false));
    let passes = passing(args, list.filter);
    let shown: Vec<&T> = items.iter().filter(|item| (ids.is_empty() || ids.iter().any(|asked| is_named(item, asked))) && passes(*item)).collect();
    let rows: Vec<Value> = shown.iter().map(|item| if whole { (list.whole)(item) } else { (list.short)(item) }).collect();
    let rows = if external && whole { stringify_pretty(&rows) } else { stringify(&rows) };
    let mut notes = Vec::new();
    if !whole {
        let filters = match list.filter {
            Some(Filter::State) => "name, cwd or state",
            Some(Filter::Enabled) => "name, cwd or enabled",
            None => "name or cwd",
        };
        notes.push(format!("{} of {} shown. Left out: {}. ids: [\"<id or name>\"] gives those whole; {filters} filter.", shown.len(), items.len(), list.left_out));
    }
    if !unknown.is_empty() {
        notes.push(format!("Not found: {}.", unknown.join(", ")));
    }
    let mut answer = answer_text(rows);
    if !notes.is_empty() {
        let note = answer_text(notes.join(" "))["content"][0].take();
        answer["content"].as_array_mut().expect("a text answer has blocks").push(note);
    }
    answer
}

/// Whether an item passes what `args` asks by name, folder and the list's own field.
fn passing<T: Listed>(args: &Json, filter: Option<Filter>) -> impl Fn(&T) -> bool {
    let arg = |key: &str| args.get(key).unwrap_or(&Value::Null);
    let name = as_string(arg("name"), "").to_lowercase();
    let home = std::env::home_dir().unwrap_or_default().to_string_lossy().into_owned();
    // both sides of the folder filter: a symlink may be in the folder asked or in the one saved; a folder gone keeps its path
    let real = move |folder: &str| resolve_directory(folder, &home).unwrap_or_else(|| PathBuf::from(folder));
    let folder = Some(as_string(arg("cwd"), "")).filter(|folder| !folder.is_empty()).map(&real);
    let wanted = filter.and_then(|filter| {
        let wanted = match filter {
            Filter::Enabled => as_boolean(arg("enabled")).map(Value::from),
            Filter::State => Some(as_string(arg("state"), "")).filter(|state| !state.is_empty()).map(Value::from),
        };
        wanted.map(|wanted| (filter, wanted))
    });
    move |item| {
        (name.is_empty() || names(item).any(|each| each.to_lowercase().contains(&name)))
            && folder.as_ref().is_none_or(|folder| !item.cwd().is_empty() && is_within(folder, &real(item.cwd())))
            && wanted.as_ref().is_none_or(|(filter, wanted)| item.field(*filter) == *wanted)
    }
}

impl Listed for Trigger {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.input.name
    }
    fn cwd(&self) -> &str {
        &self.input.cwd
    }
    fn field(&self, filter: Filter) -> Value {
        match filter {
            Filter::Enabled => self.input.enabled.into(),
            Filter::State => Value::Null,
        }
    }
}

impl Listed for Team {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        &self.input.name
    }
    fn cwd(&self) -> &str {
        &self.input.cwd
    }
    fn field(&self, _filter: Filter) -> Value {
        Value::Null
    }
}

impl Listed for SessionInfo {
    fn id(&self) -> &str {
        &self.id
    }
    fn name(&self) -> &str {
        name_on_screen(self)
    }
    fn other_name(&self) -> Option<&str> {
        Some(&self.name)
    }
    fn cwd(&self) -> &str {
        &self.cwd
    }
    fn field(&self, filter: Filter) -> Value {
        match filter {
            Filter::State => self.state.as_str().into(),
            Filter::Enabled => Value::Null,
        }
    }
}

pub fn short_trigger(trigger: &Trigger, needs_approval: bool) -> Value {
    let input = &trigger.input;
    let mut row = json!({ "id": trigger.id, "name": input.name, "enabled": input.enabled, "kind": input.kind });
    if input.kind == TriggerKind::Cron {
        row["cron"] = json!(input.cron);
    } else {
        row["atOnce"] = json!(input.at_once.unwrap_or(Num(DEFAULT_HOOK_RUNS as f64)));
    }
    if !input.may_start.is_empty() {
        row["mayStart"] = json!(input.may_start);
    }
    if needs_approval {
        row["needsApproval"] = json!(true);
    }
    row
}

pub fn short_pipeline(team: &Team, needs_approval: bool) -> Value {
    let mut row = json!({ "id": team.id, "name": team.input.name });
    if !team.input.note.is_empty() {
        row["note"] = json!(team.input.note);
    }
    if needs_approval {
        row["needsApproval"] = json!(true);
    }
    row
}

/// The name the user sees in the list: its title, but the role of a pipeline's agent.
pub fn name_on_screen(session: &SessionInfo) -> &str {
    if session.team.is_some() { &session.name } else { display_name(&session.name, session.title.as_deref()) }
}

/// What SendMessage reaches a session by, when it is not the name shown.
pub fn address_beside<'a>(session: &'a SessionInfo, address: Option<&'a str>) -> Option<&'a str> {
    let reached = address.filter(|address| !address.is_empty()).unwrap_or(&session.name);
    (reached != name_on_screen(session)).then_some(reached)
}

pub fn short_session(session: &SessionInfo, address: Option<&str>, waits: &[&str]) -> Value {
    let mut row = json!({ "id": session.id, "name": name_on_screen(session), "state": session.state, "cwd": session.cwd });
    if let Some(address) = address_beside(session, address) {
        row["address"] = json!(address);
    }
    let mut kinds: Vec<&str> = Vec::new();
    for wait in waits {
        if !kinds.contains(wait) {
            kinds.push(wait);
        }
    }
    if !kinds.is_empty() {
        row["waitsFor"] = json!(kinds);
    }
    row
}

/// Past this many characters of JSON, a changed value is said by its length.
const LONG_VALUE: usize = 200;

fn brief(value: &Value) -> Value {
    let size = text::len(&stringify(value));
    if size <= LONG_VALUE {
        return value.clone();
    }
    let length = value.as_str().map_or(size, text::len);
    format!("({} characters)", text::grouped(length as u64)).into()
}

/// The values of `keys`, each said briefly; a key `values` has not is left out.
fn briefly<'a>(values: &Value, keys: impl IntoIterator<Item = &'a str>) -> Json {
    keys.into_iter().filter_map(|key| Some((key.to_owned(), brief(values.get(key)?)))).collect()
}

fn differing<'a>(was: &'a Value, now: &'a Value) -> Vec<&'a str> {
    let mut keys: Vec<&str> = as_json(was).keys().map(String::as_str).collect();
    keys.extend(as_json(now).keys().map(String::as_str).filter(|key| !as_json(was).contains_key(*key)));
    keys.retain(|key| was.get(key) != now.get(key));
    keys
}

/// What a save changed of a trigger, as `values` shows it; `always`: said even when it did not change.
pub fn changed_trigger(before: &TriggerInput, after: &TriggerInput, values: &Value, always: &[&str]) -> Value {
    let mut keys = always.to_vec();
    // changed_fields leaves `enabled` out: turning a trigger on or off makes no new version
    let turned = (before.enabled != after.enabled).then_some("enabled");
    for key in changed_fields(before, after).into_iter().chain(turned) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    briefly(values, keys).into()
}

/// Who came, who left, which fields of whom changed and, when those who stay changed places, the new order of all; agents
/// told apart by first name; None when nothing did.
fn changed_members(before: &[Value], after: &[Value]) -> Option<Value> {
    let name = |member: &Value| member.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
    let key = |member: &Value| name(member).to_lowercase();
    let was = |member: &Value| before.iter().find(|old| key(old) == key(member));
    let stays = |member: &Value| after.iter().any(|new| key(new) == key(member));
    let added: Vec<String> = after.iter().filter(|member| was(member).is_none()).map(name).collect();
    let removed: Vec<String> = before.iter().filter(|member| !stays(member)).map(name).collect();
    let changed: Json = after
        .iter()
        .filter_map(|member| {
            let fields = was(member).map(|old| differing(old, member))?;
            (!fields.is_empty()).then(|| (name(member), json!(fields)))
        })
        .collect();
    let kept: Vec<String> = before.iter().filter(|member| stays(member)).map(key).collect();
    let now: Vec<String> = after.iter().filter(|member| was(member).is_some()).map(key).collect();
    let moved = kept != now;
    if added.is_empty() && removed.is_empty() && changed.is_empty() && !moved {
        return None;
    }
    let mut said = json!({ "added": added, "removed": removed, "changed": changed });
    if moved {
        said["order"] = json!(after.iter().map(name).collect::<Vec<_>>());
    }
    Some(said)
}

/// What a save changed of a pipeline, both as an agent sees them.
pub fn changed_pipeline(before: &Value, after: &Value) -> Value {
    let keys = differing(before, after).into_iter().filter(|key| !["members", "lastRun"].contains(key));
    let mut changed = briefly(after, keys);
    if let Some(members) = changed_members(as_array(before.get("members").unwrap_or(&Value::Null)), as_array(after.get("members").unwrap_or(&Value::Null))) {
        changed.insert("members".to_owned(), members);
    }
    changed.into()
}

#[cfg(test)]
#[path = "short_tests.rs"]
mod tests;
