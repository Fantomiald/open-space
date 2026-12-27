//! shared/automata.ts: the external runs, headless `claude -p` that another program of the user's launches on its own
//! (launchd, cron, a script), outside Snowkite, which only watches them, read-only, from the folder named in the settings
//! (`Preferences.automataFolder`). The sessions Snowkite starts itself from a trigger are ordinary sessions, not these.

use crate::lists::{js, paths::is_full_path};
use crate::types::{AutomataFolder, AutomataState, RunStatus};

/// The setting as typed: a full path (or from the home, "~/…") to a folder, or nothing (the feature is off).
pub fn is_automata_folder(folder: &str) -> bool {
    let folder = js::trim(folder);
    folder.is_empty() || is_full_path(folder)
}

/// Where a run is: as its file says, or `interrupted` when it says running but its process is gone.
pub const RUN_STATUSES: [RunStatus; 4] = [RunStatus::Running, RunStatus::Done, RunStatus::Failed, RunStatus::Interrupted];

pub fn no_automata() -> AutomataState {
    AutomataState { folder: AutomataFolder::Off, running: Vec::new(), recent: Vec::new(), roles: Vec::new(), agents: Default::default() }
}

shape! {
    /// A run's id as its program names its file: nothing that leaves the folder.
    pub fn is_run_id = r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$"
}

const PERSON: &str = "automaton:";

/// The id the room and the page give an automaton, apart from the sessions'.
pub fn automaton_person_id(run_id: &str) -> String {
    format!("{PERSON}{run_id}")
}

/// A run's sub-agent in the room: a person of its own, apart from the run's.
pub fn automaton_agent_person_id(run_id: &str, agent_id: &str) -> String {
    format!("{PERSON}{run_id}/{agent_id}")
}

pub fn run_of_person(person_id: &str) -> Option<&str> {
    person_id.strip_prefix(PERSON)
}

/// A role's name as people read it: "code-reviewer" -> "Code reviewer".
pub fn role_label(role: &str) -> String {
    let mut words = String::new();
    let mut mark = false;
    for c in js::trim(role).chars() {
        let is_mark = c == '-' || c == '_';
        if !is_mark {
            words.push(c);
        } else if !mark {
            words.push(' ');
        }
        mark = is_mark;
    }
    let mut rest = words.chars();
    match rest.next() {
        // the TypeScript raises one UTF-16 unit: half of a character of two is left as it is
        Some(first) if first.len_utf16() == 1 => first.to_uppercase().chain(rest).collect(),
        Some(_) => words,
        None => "?".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_full_path_or_nothing_as_the_folder() {
        for folder in ["", "  ", " /work ", "~/runs", "C:\\runs"] {
            assert!(is_automata_folder(folder), "{folder}");
        }
        for folder in ["runs", "./runs", "~runs"] {
            assert!(!is_automata_folder(folder), "{folder}");
        }
    }

    #[test]
    fn takes_a_run_id_that_stays_in_its_folder() {
        for id in ["a", "run_1.2-b", &"a".repeat(128)] {
            assert!(is_run_id(id), "{id}");
        }
        for id in ["", ".", "..", "-a", "a/b", "é", "a\n", &"a".repeat(129)] {
            assert!(!is_run_id(id), "{id}");
        }
    }

    #[test]
    fn names_an_automaton_and_its_sub_agents_apart_from_the_sessions() {
        assert_eq!(automaton_person_id("r1"), "automaton:r1");
        assert_eq!(automaton_agent_person_id("r1", "a2"), "automaton:r1/a2");
        assert_eq!(run_of_person("automaton:r1"), Some("r1"));
        assert_eq!(run_of_person("session-1"), None);
    }

    #[test]
    fn writes_a_role_as_people_read_it() {
        assert_eq!(role_label(" code-_reviewer "), "Code reviewer");
        assert_eq!(role_label("éclair"), "Éclair");
        assert_eq!(role_label("--"), " ");
        assert_eq!(role_label("  "), "?");
    }

    #[test]
    fn says_nothing_of_other_programs_until_a_folder_is_set() {
        assert_eq!(serde_json::to_value(no_automata()).expect("JSON"), serde_json::json!({ "folder": "off", "running": [], "recent": [], "roles": [], "agents": {} }));
    }
}
