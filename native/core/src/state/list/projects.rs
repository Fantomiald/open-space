//! The folders sessions work in, as the header's filter shows them (src/state/projects.ts).

use std::collections::{HashMap, HashSet};

use super::queue::{Seen, attention_kind};
use super::status::{SessionPlace, outside_ended_runs, state_groups};
use super::text_key;
use super::worktrees::shown_folder;
use crate::help::format::folder_name;
use crate::protocol::{Session, TeamRun};
use crate::state::store::machines::place_of;

/// A folder sessions work in: its name, how many sessions, whether one waits for the user. `folder` tells it apart (the
/// same path on a machine is another project), `path` is where it is on its computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub folder: String,
    pub path: String,
    pub machine: Option<String>,
    pub name: String,
    pub count: usize,
    pub waiting: bool,
}

/// The folder a session works for: the one asked for in the main checkout when it runs on a branch of its own.
pub fn project_of(session: &Session) -> String {
    place_of(session.machine.as_deref(), shown_folder(session))
}

/// Whether a session belongs to the project picked in the header ("" = all of them).
pub fn in_project(session: &Session, project: &str) -> bool {
    project.is_empty() || project_of(session) == project
}

/// The projects of the sessions in a room, by name; two folders with the same name show their parent too. One on a
/// machine says which, by the name `machine_name` gives.
pub fn projects_of<'a>(all: &[Session], seen: &Seen, runs: &[TeamRun], machine_name: impl Fn(&str) -> Option<&'a str>) -> Vec<Project> {
    let on = |machine: Option<&str>| machine.map_or_else(String::new, |id| format!(" · {}", machine_name(id).unwrap_or(id)));
    let sessions = outside_ended_runs(all, runs, &HashSet::new());
    let mut projects: Vec<Project> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    // a trigger's finished run is in no room: counted, it would make the pills disagree with the rooms
    for place in [SessionPlace::Active, SessionPlace::Resting, SessionPlace::Automata] {
        for session in state_groups(sessions.iter().copied(), seen, place).into_iter().flatten() {
            let folder = project_of(session);
            let index = *at.entry(folder.clone()).or_insert_with(|| {
                let (path, machine) = (shown_folder(session), session.machine.as_deref());
                projects.push(Project {
                    folder,
                    path: path.to_owned(),
                    machine: machine.map(str::to_owned),
                    name: format!("{}{}", folder_name(path), on(machine)),
                    count: 0,
                    waiting: false,
                });
                projects.len() - 1
            });
            projects[index].count += 1;
            projects[index].waiting |= attention_kind(session, seen).is_some();
        }
    }
    let mut named: HashMap<&str, usize> = HashMap::new();
    for project in &projects {
        *named.entry(&project.name).or_default() += 1;
    }
    let shared: HashSet<String> = named.into_iter().filter(|&(_, count)| count > 1).map(|(name, _)| name.to_owned()).collect();
    for project in projects.iter_mut().filter(|project| shared.contains(&project.name)) {
        let parts: Vec<&str> = project.path.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
        project.name = format!("{}{}", parts[parts.len().saturating_sub(2)..].join("/"), on(project.machine.as_deref()));
    }
    projects.sort_by_cached_key(|project| (text_key(&project.name, false), project.name.clone()));
    projects
}

/// The project picked, while sessions of two projects or more are there; otherwise none: the filter is not shown.
pub fn active_project<'a>(projects: &[Project], picked: &'a str) -> &'a str {
    if projects.len() > 1 && projects.iter().any(|project| project.folder == picked) { picked } else { "" }
}
