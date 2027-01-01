//! The board of the triggers (`src/state/trigger-board.ts`): how the last runs ended, and what to look at.

use std::collections::HashMap;

use super::triggers::{RunStatus, run_status};
use crate::help::format::folder_name;
use crate::protocol::{RunSource, Session, Team, Trigger, TriggerKind, TriggerRun};
use crate::state::thread::search::fold_query;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunTone {
    Ok,
    Capped,
    Bad,
    Ask,
    Live,
    Idle,
}

pub fn tone_of(status: RunStatus) -> RunTone {
    use RunStatus as S;
    match status {
        S::Succeeded | S::Done => RunTone::Ok,
        S::Capped | S::Limited => RunTone::Capped,
        S::Errored | S::Failed | S::Missed | S::Unfinished => RunTone::Bad,
        S::Working | S::Script => RunTone::Live,
        S::Asking => RunTone::Ask,
        S::Queued | S::Seat | S::Cancelled | S::Skipped | S::Nothing => RunTone::Idle,
    }
}

/// The sessions by id, to find the one of each run.
struct Sessions<'a>(HashMap<&'a str, &'a Session>);

impl<'a> Sessions<'a> {
    fn of(sessions: &'a [Session]) -> Self {
        Self(sessions.iter().map(|session| (session.id.as_str(), session)).collect())
    }

    fn status(&self, run: &TriggerRun) -> RunStatus {
        run_status(run, run.session_id.as_deref().and_then(|id| self.0.get(id).copied()))
    }

    fn tone(&self, run: &TriggerRun) -> RunTone {
        tone_of(self.status(run))
    }
}

fn counted(run: &TriggerRun) -> bool {
    run.source != RunSource::Test
}

/// The tone of each trigger's last run, tests left out.
pub fn last_tones<'a>(runs: &'a [TriggerRun], sessions: &[Session]) -> HashMap<&'a str, RunTone> {
    let sessions = Sessions::of(sessions);
    let mut tones = HashMap::new();
    for run in runs.iter().filter(|run| counted(run)) {
        tones.entry(run.trigger_id.as_str()).or_insert_with(|| sessions.tone(run));
    }
    tones
}

/// The run whose script is at work: it has no session to say so.
pub fn script_run_of<'a>(runs: &'a [TriggerRun], trigger: &str) -> Option<&'a TriggerRun> {
    runs.iter().find(|run| run.trigger_id == trigger && run_status(run, None) == RunStatus::Script)
}

pub fn needs_check(tone: Option<RunTone>) -> bool {
    matches!(tone, Some(RunTone::Capped | RunTone::Bad))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardFilter {
    All,
    Cron,
    Webhook,
    Paused,
    Check,
}

pub const FILTERS: [BoardFilter; 5] = [BoardFilter::All, BoardFilter::Cron, BoardFilter::Webhook, BoardFilter::Paused, BoardFilter::Check];

pub fn matches_filter(filter: BoardFilter, trigger: &Trigger, tone: Option<RunTone>) -> bool {
    match filter {
        BoardFilter::All => true,
        BoardFilter::Cron => trigger.input.kind == TriggerKind::Cron,
        BoardFilter::Webhook => trigger.input.kind == TriggerKind::Webhook,
        BoardFilter::Paused => !trigger.input.enabled,
        BoardFilter::Check => needs_check(tone),
    }
}

/// What the sessions of a trigger are doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Perm,
    Work,
}

/// Why a trigger is watched, the most pressing first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WatchKind {
    Ask,
    Check,
    Work,
}

pub fn watch_of(busy: Option<Busy>, tone: Option<RunTone>) -> Option<WatchKind> {
    match busy {
        Some(Busy::Perm) => Some(WatchKind::Ask),
        _ if needs_check(tone) => Some(WatchKind::Check),
        busy => busy.map(|_| WatchKind::Work),
    }
}

/// Up to this many, the automations are a plain list: past it they are in groups that fold.
pub const FEW: usize = 12;

/// The folder an automation works in: that of its pipeline when it starts one.
pub fn folder_of<'a>(trigger: &'a Trigger, teams: &'a [Team]) -> &'a str {
    let team = teams.iter().find(|team| team.id == trigger.input.team);
    team.map_or(&trigger.input.cwd, |team| &team.input.cwd)
}

/// The automations of each folder, in the order of the names of the folders.
pub fn by_folder<'a>(triggers: &[&'a Trigger], teams: &'a [Team]) -> Vec<(&'a str, Vec<&'a Trigger>)> {
    let mut groups: Vec<(&str, Vec<&Trigger>)> = vec![];
    for &trigger in triggers {
        let folder = folder_of(trigger, teams);
        match groups.iter_mut().find(|(each, _)| *each == folder) {
            Some((_, held)) => held.push(trigger),
            None => groups.push((folder, vec![trigger])),
        }
    }
    groups.sort_by_cached_key(|(folder, _)| (fold_query(folder_name(folder)), *folder));
    groups
}

/// When an automation starts next, as the list groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StartGroup {
    Today,
    Tomorrow,
    Later,
    OnCall,
    Never,
    Paused,
}

/// The automations by when they start next. `days`: how many days from today that is, none when it never comes.
pub fn by_start<'a>(triggers: &[&'a Trigger], days: impl Fn(&Trigger) -> Option<i64>) -> Vec<(StartGroup, Vec<&'a Trigger>)> {
    let group = |trigger: &Trigger| match (trigger.input.enabled, &trigger.input.kind) {
        (false, _) => StartGroup::Paused,
        (_, TriggerKind::Webhook) => StartGroup::OnCall,
        _ => match days(trigger) {
            None => StartGroup::Never,
            Some(..=0) => StartGroup::Today,
            Some(1) => StartGroup::Tomorrow,
            Some(_) => StartGroup::Later,
        },
    };
    let mut groups: std::collections::BTreeMap<StartGroup, Vec<&Trigger>> = std::collections::BTreeMap::new();
    for &trigger in triggers {
        groups.entry(group(trigger)).or_default().push(trigger);
    }
    groups.into_iter().collect()
}

/// Whether an automation says what is searched (`needle`, from [`fold_query`]): its name, its folder, its pipeline, or
/// what it does.
pub fn says(trigger: &Trigger, teams: &[Team], needle: &str) -> bool {
    let team = teams.iter().find(|team| team.id == trigger.input.team).map_or("", |team| &team.input.name);
    let command = trigger.input.script.as_ref().map_or("", |script| &script.script.command);
    [&trigger.input.name, folder_name(folder_of(trigger, teams)), team, &trigger.input.prompt, command].into_iter().any(|each| fold_query(each).contains(needle))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn trigger(id: &str, more: Value) -> Trigger {
        let mut raw = json!({ "id": id, "token": "t", "createdAt": 1, "name": id, "cwd": "/work/shop", "prompt": "Go", "kind": "cron", "cron": "0 8 * * *", "enabled": true });
        raw.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        serde_json::from_value(raw).expect("a trigger")
    }

    fn teams() -> Vec<Team> {
        let team = json!({ "id": "team00000001", "createdAt": 1, "name": "Release", "cwd": "/work/App", "permissionMode": "auto", "lead": { "name": "Lena" }, "members": [] });
        vec![serde_json::from_value(team).expect("a team")]
    }

    #[test]
    fn those_of_a_folder_are_together_with_those_of_its_pipelines() {
        let all = [trigger("a", json!({})), trigger("b", json!({ "cwd": "", "team": "team00000001" })), trigger("c", json!({ "cwd": "/home/shop" })), trigger("d", json!({}))];
        let (teams, all) = (teams(), all.iter().collect::<Vec<_>>());
        let said: Vec<(&str, Vec<&str>)> = by_folder(&all, &teams).into_iter().map(|(folder, held)| (folder, held.iter().map(|each| each.id.as_str()).collect())).collect();
        assert_eq!(said, [("/work/App", vec!["b"]), ("/home/shop", vec!["c"]), ("/work/shop", vec!["a", "d"])]);
    }

    #[test]
    fn they_are_grouped_by_when_they_start_the_paused_last() {
        let all = [
            trigger("off", json!({ "enabled": false })),
            trigger("never", json!({})),
            trigger("hook", json!({ "kind": "webhook" })),
            trigger("monday", json!({})),
            trigger("night", json!({})),
            trigger("soon", json!({})),
        ];
        let days = |trigger: &Trigger| match trigger.id.as_str() {
            "soon" => Some(0),
            "night" => Some(1),
            "monday" => Some(4),
            _ => None,
        };
        let said: Vec<(StartGroup, &str)> = by_start(&all.iter().collect::<Vec<_>>(), days).into_iter().map(|(group, held)| (group, held[0].id.as_str())).collect();
        use StartGroup as S;
        assert_eq!(said, [(S::Today, "soon"), (S::Tomorrow, "night"), (S::Later, "monday"), (S::OnCall, "hook"), (S::Never, "never"), (S::Paused, "off")]);
    }

    #[test]
    fn a_search_reads_the_name_the_folder_the_pipeline_and_the_task() {
        let teams = teams();
        let (own, piped) = (trigger("Récap", json!({ "prompt": "Read the logs" })), trigger("b", json!({ "cwd": "", "team": "team00000001" })));
        for needle in ["recap", "shop", "logs"] {
            assert!(says(&own, &teams, needle) && !says(&piped, &teams, needle), "{needle}");
        }
        assert!(says(&piped, &teams, "release") && says(&piped, &teams, "app"));
    }
}
