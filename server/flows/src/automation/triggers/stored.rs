//! OFFICE_DIR/triggers.json: what is saved, and how it is read back. A run that was still waiting when the server stopped
//! is read as lost: the queue lived in memory, and a script ran under it.

use serde::Serialize;
use serde_json::Value;
use shared::automation::scripts::MAX_SCRIPT_OUTPUT;
use shared::automation::triggers::{
    KEPT_DELETED, KEPT_RUNS, KEPT_VERSIONS, MAX_TRIGGERS, RUN_ENDS, RUN_OUTCOMES, RUN_SOURCES, UNSET_SPAWNED, default_trigger, is_trigger_id, parse_author, parse_trigger_input,
};
use shared::lists::js;
use shared::types::{Num, Record, ScriptOutcome, Secret, Trigger, TriggerAuthor, TriggerInput, TriggerRun, TriggerRunOutcome, TriggerVersion};

use super::{new_id, new_token};
use crate::base::json::{as_array, as_json, as_number, as_string};
use crate::base::text;
use crate::i18n::st;

/// A trigger deleted lately, with its token: restored, its webhook address still works.
#[derive(Debug, Clone, Serialize)]
pub(super) struct KeptDeleted {
    pub at: Num,
    pub by: TriggerAuthor,
    pub trigger: Trigger,
}

/// What a pipeline run spent waiting for the user's go: the waits over, in milliseconds, and when the one going on began.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub(super) struct Waited {
    pub total: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<Num>,
}

#[derive(Default)]
pub(super) struct Stored {
    pub triggers: Vec<Trigger>,
    pub runs: Vec<TriggerRun>,
    pub checked_at: f64,
    /// the versions each trigger had before a change made outside the page, newest first
    pub history: Record<Vec<TriggerVersion>>,
    /// the triggers deleted lately, newest first
    pub deleted: Vec<KeptDeleted>,
    pub waited: Record<Waited>,
}

/// What a trigger of the file starts from: one saved before `spawned` keeps its sessions.
fn stored_base() -> TriggerInput {
    TriggerInput { spawned: UNSET_SPAWNED, ..default_trigger() }
}

fn number(value: &Value) -> f64 {
    as_number(value, 0.0)
}

fn string(value: &Value) -> &str {
    as_string(value, "")
}

fn parse_stored_trigger(entry: &Value) -> Option<Trigger> {
    let id = string(&entry["id"]);
    if !entry.is_object() || !is_trigger_id(id) {
        return None;
    }
    let input = parse_trigger_input(entry, &stored_base()).ok()?;
    let token = string(&entry["token"]);
    let token = if text::len(token) >= 32 { Secret::from(token.to_owned()) } else { new_token() };
    Some(Trigger { input, id: id.to_owned(), token, created_at: Num(number(&entry["createdAt"])) })
}

/// The versions kept of each trigger (a file from before has none); those of a trigger neither kept nor deleted are dropped.
fn parse_history(raw: &Value, known: impl Fn(&str) -> bool) -> Record<Vec<TriggerVersion>> {
    let versions_of = |entries: &Value| -> Vec<TriggerVersion> {
        let version = |entry: &Value| {
            let by = parse_author(&entry["by"])?;
            let input = parse_trigger_input(&entry["input"], &stored_base()).ok()?;
            Some(TriggerVersion { at: Num(number(&entry["at"])), by, input })
        };
        as_array(entries).iter().filter_map(version).take(KEPT_VERSIONS).collect()
    };
    let entries = as_json(raw).iter().filter(|(id, _)| known(id));
    entries.map(|(id, entries)| (id.clone(), versions_of(entries))).filter(|(_, versions)| !versions.is_empty()).collect()
}

fn parse_deleted(raw: &Value, kept: &[Trigger]) -> Vec<KeptDeleted> {
    let entry = |entry: &Value| {
        let by = parse_author(&entry["by"])?;
        let trigger = parse_stored_trigger(&entry["trigger"])?;
        (!kept.iter().any(|each| each.id == trigger.id)).then(|| KeptDeleted { at: Num(number(&entry["at"])), by, trigger })
    };
    as_array(raw).iter().filter_map(entry).take(KEPT_DELETED).collect()
}

fn parse_outcome(raw: &Value) -> Option<ScriptOutcome> {
    let raw = raw.as_object()?;
    let of = |key: &str| raw.get(key).unwrap_or(&Value::Null);
    let output = text::slice(string(of("output")), -(MAX_SCRIPT_OUTPUT as i64), None);
    Some(ScriptOutcome { code: of("code").as_f64().map(Num), ms: Num(number(of("ms"))), output, timed_out: of("timedOut") == &Value::Bool(true), stopped: false })
}

fn parse_run(entry: &Value) -> Option<TriggerRun> {
    let trigger_id = string(&entry["triggerId"]);
    if !is_trigger_id(trigger_id) {
        return None;
    }
    let source = RUN_SOURCES.into_iter().find(|known| entry["source"] == known.as_str())?;
    let outcome = RUN_OUTCOMES.into_iter().find(|known| entry["outcome"] == known.as_str())?;
    let session_id = string(&entry["sessionId"]);
    let id = string(&entry["id"]);
    // a call still waiting or running when the server stopped is lost
    let lost = matches!(outcome, TriggerRunOutcome::Queued | TriggerRunOutcome::Seat | TriggerRunOutcome::Script);
    let error = match outcome {
        TriggerRunOutcome::Script => st().triggers.script_stopped.to_owned(),
        _ if lost => st().triggers.lost_in_queue.to_owned(),
        _ => js::head(string(&entry["error"]), 300),
    };
    let times = number(&entry["times"]);
    Some(TriggerRun {
        id: if is_trigger_id(id) { id.to_owned() } else { new_id() },
        trigger_id: trigger_id.to_owned(),
        at: Num(number(&entry["at"])),
        source,
        outcome: if lost { TriggerRunOutcome::Failed } else { outcome },
        session_id: js::is_id(session_id, 100).then(|| session_id.to_owned()),
        error: Some(error).filter(|error| !error.is_empty()),
        end: RUN_ENDS.into_iter().find(|known| entry["end"] == known.as_str()),
        told: (entry["told"] == true).then_some(true),
        places: None,
        script: parse_outcome(&entry["script"]),
        times: (times > 0.0).then_some(Num(times)),
    })
}

fn parse_waited(raw: &Value, runs: &[TriggerRun]) -> Record<Waited> {
    let waited = |entry: &Value| Waited { total: Num(number(&entry["total"]).max(0.0)), since: entry["since"].as_f64().map(Num) };
    let entries = as_json(raw).iter().filter(|(id, _)| runs.iter().any(|run| run.id == **id));
    entries.map(|(id, entry)| (id.clone(), waited(entry))).collect()
}

pub(super) fn parse_stored(raw: &Value) -> Stored {
    let triggers: Vec<Trigger> = as_array(&raw["triggers"]).iter().filter_map(parse_stored_trigger).take(MAX_TRIGGERS).collect();
    let deleted = parse_deleted(&raw["deleted"], &triggers);
    let history = parse_history(&raw["history"], |id| triggers.iter().chain(deleted.iter().map(|entry| &entry.trigger)).any(|trigger| trigger.id == id));
    let runs: Vec<TriggerRun> = as_array(&raw["runs"]).iter().filter_map(parse_run).take(KEPT_RUNS).collect();
    let waited = parse_waited(&raw["waited"], &runs);
    Stored { checked_at: number(&raw["checkedAt"]), triggers, runs, history, deleted, waited }
}

/// The file's content.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Saved<'a> {
    pub triggers: &'a [Trigger],
    pub runs: Vec<TriggerRun>,
    pub checked_at: Num,
    pub history: &'a Record<Vec<TriggerVersion>>,
    pub deleted: &'a [KeptDeleted],
    #[serde(skip_serializing_if = "Record::is_empty")]
    pub waited: &'a Record<Waited>,
}
