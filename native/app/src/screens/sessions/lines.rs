//! What the list is made of, one line each: a section's title, its sessions, "empty". Only made here, drawn by `rows`.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use snowkite_core::protocol::{ListSections, SavedTag, Session, TeamRun};
use snowkite_core::rules::list_sections::{Listed, filed_runs, is_pinned};
use snowkite_core::state::list::list_groups::{GroupKind, Kept, ListOptions, ListSort, Need, RunFace, list_groups, need_of};
use snowkite_core::state::list::status::{RunReason, RunStatuses, outside_ended_runs, resting_sessions, run_statuses};
use snowkite_core::state::teams::runs::{self, run_progress};
use snowkite_core::words::t;

use crate::Snowkite;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Title {
        label: String,
        count: usize,
        waiting: usize,
        need: Option<Need>,
        closed: bool,
    },
    /// `run`: the pipeline run it stands for; `session` is then the agent in front
    Row {
        session: String,
        run: Option<String>,
        need: Option<Need>,
        pinned: bool,
    },
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub key: String,
    /// the key of its group
    pub group: String,
    /// the user's section it is in
    pub section: Option<String>,
    /// not in the runs of the triggers: a session can be dropped there
    pub takes: bool,
    pub kind: Kind,
}

/// The run of a session that is in one, as the list keys it: its agent in front changes, its line stays.
pub fn key_of(session: &Session) -> String {
    session.team.as_ref().map_or_else(|| session.id.clone(), |team| format!("run:{}", team.run_id))
}

pub fn sections(app: &Snowkite) -> ListSections {
    app.state.store.preferences().and_then(|preferences| preferences.list_sections.clone()).unwrap_or_default()
}

/// What the user took off the lines of the list: `tags`, `pulls`, `time`.
pub fn hidden(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept("listHides").and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

pub fn hides(app: &Snowkite, what: &str) -> bool {
    hidden(app).iter().any(|each| each == what)
}

pub fn sort_named(name: &str) -> Option<ListSort> {
    match name {
        "state" => Some(ListSort::State),
        "tag" => Some(ListSort::Tag),
        "name" => Some(ListSort::Name),
        "created" => Some(ListSort::Created),
        _ => None,
    }
}

/// By section id, those the user sorts their own way: the others follow the list.
pub fn section_sorts(app: &Snowkite) -> HashMap<String, ListSort> {
    let sorts = app.state.desk.kept("listSectionSorts").and_then(Value::as_object);
    sorts.into_iter().flatten().filter_map(|(id, name)| Some((id.clone(), sort_named(name.as_str()?)?))).collect()
}

/// The list and the pipelines each name why a run waits.
fn reason(of: runs::RunReason) -> RunReason {
    match of {
        runs::RunReason::Permission => RunReason::Permission,
        runs::RunReason::Question => RunReason::Question,
        runs::RunReason::Go => RunReason::Go,
        runs::RunReason::Blocked => RunReason::Blocked,
        runs::RunReason::Interrupted => RunReason::Interrupted,
        runs::RunReason::Answer => RunReason::Answer,
        runs::RunReason::Ko => RunReason::Ko,
        runs::RunReason::Halted => RunReason::Halted,
        runs::RunReason::Working => RunReason::Working,
        runs::RunReason::Failed => RunReason::Failed,
        runs::RunReason::Waiting => RunReason::Waiting,
        runs::RunReason::Finished => RunReason::Finished,
        runs::RunReason::Resting => RunReason::Resting,
    }
}

pub fn statuses(app: &Snowkite) -> RunStatuses {
    let store = &app.state.store;
    run_statuses(&app.state.teams.pipelines().runs, |run| reason(run_progress(run, store.sessions(), store.seen()).reason))
}

fn faces(runs: &[TeamRun]) -> HashMap<String, RunFace> {
    runs.iter().map(|run| (run.id.clone(), RunFace { name: run.team_name.clone(), tags: run.tags.clone().unwrap_or_default() })).collect()
}

/// The lines of the list, then the sessions that rest, the latest first.
pub fn lines(app: &Snowkite, statuses: &RunStatuses, folded: &[String], sort: ListSort, kept: &[Kept]) -> (Vec<Line>, Vec<String>) {
    let store = &app.state.store;
    let (all, seen) = (store.sessions(), store.seen());
    let runs = &app.state.teams.pipelines().runs;
    let sections = sections(app);
    let filed: HashSet<&str> = filed_runs(&sections).into_iter().collect();
    let faces = faces(runs);
    let preferences = store.preferences();
    let saved_tags: &[SavedTag] = preferences.and_then(|preferences| preferences.saved_tags.as_deref()).unwrap_or_default();
    let by_tag = preferences.and_then(|preferences| preferences.sections_by_tag).unwrap_or(true);
    let section_sorts = section_sorts(app);
    let options = ListOptions { sections: Some(&sections), kept, runs: Some(statuses), by_tag, sort, section_sorts: Some(&section_sorts), faces: Some(&faces), saved_tags };
    let mut lines = vec![];
    for group in list_groups(outside_ended_runs(all, runs, &filed), seen, &options) {
        let closed = group.kind != GroupKind::Unsorted && folded.contains(&group.key);
        let line = |key: String, kind: Kind| Line { key, group: group.key.clone(), section: group.section.map(str::to_owned), takes: group.kind != GroupKind::Automata, kind };
        if group.kind != GroupKind::Unsorted {
            let label = group.label.unwrap_or(t().session.list.automata).to_owned();
            lines.push(line(group.key.clone(), Kind::Title { label, count: group.sessions.len(), waiting: group.waiting, need: group.need, closed }));
        }
        if closed {
            continue;
        }
        if group.sessions.is_empty() {
            lines.push(line(format!("empty:{}", group.key), Kind::Empty));
        }
        for session in &group.sessions {
            let run = session.team.as_ref().map(|team| team.run_id.clone());
            let pinned = is_pinned(&sections, Listed { id: &session.id, run_id: run.as_deref(), tags: &[] });
            lines.push(line(key_of(session), Kind::Row { session: session.id.clone(), run, need: need_of(session, seen, Some(statuses)), pinned }));
        }
    }
    let live = |session: &&&Session| !session.team.as_ref().is_some_and(|team| statuses.get(&team.run_id).copied().flatten().is_some());
    let resting = resting_sessions(all, runs, seen, &filed).iter().filter(live).rev().map(|session| session.id.clone()).collect();
    (lines, resting)
}
