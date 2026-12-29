//! `src/state/path-mentions.ts`: the files and folders "@" offers in a message field, asked of the server as the user
//! types. Only the answer to the latest question is kept, with the folder it was asked for.

use serde_json::json;

use crate::protocol::PathEntry;
use crate::rules::machines::machine_of;
use crate::state::Effects;
use crate::state::store::machines::place_of;

/// Where "@" looks: a session's folder (the server knows it), or the launcher's folder before its session exists.
#[derive(Debug, Clone, PartialEq)]
pub enum PathScope {
    Session(String),
    Folder { cwd: String, machine: Option<String> },
}

/// The machine that folder or that session is on; none: this computer.
pub fn machine_of_scope(scope: &PathScope) -> Option<&str> {
    match scope {
        PathScope::Session(id) => machine_of(id),
        PathScope::Folder { machine, .. } => machine.as_deref(),
    }
}

pub fn scope_key(scope: &PathScope) -> String {
    match scope {
        PathScope::Session(id) => format!("session:{id}"),
        PathScope::Folder { cwd, machine } => format!("folder:{}", place_of(machine.as_deref(), cwd)),
    }
}

#[derive(Debug)]
pub struct Latest {
    /// by [`scope_key`]
    pub scope: String,
    pub query: String,
    pub paths: Vec<PathEntry>,
}

/// The latest question asked and its answer: an answer to an older one, overtaken by what was typed since, is dropped.
#[derive(Debug, Default)]
pub struct Paths {
    id: u64,
    scope: String,
    machine: Option<String>,
    latest: Option<Latest>,
}

impl Paths {
    pub fn latest(&self) -> Option<&Latest> {
        self.latest.as_ref()
    }

    pub(crate) fn ask(&mut self, scope: &PathScope, query: &str, files_only: bool, effects: &mut Effects) {
        self.id += 1;
        self.scope = scope_key(scope);
        self.machine = machine_of_scope(scope).map(str::to_owned);
        let mut message = json!({ "t": "findPaths", "id": self.id, "query": query });
        if files_only {
            message["filesOnly"] = json!(true);
        }
        match scope {
            PathScope::Session(id) => message["sessionId"] = json!(id),
            PathScope::Folder { cwd, machine } => {
                message["cwd"] = json!(cwd);
                if let Some(machine) = machine {
                    message["machine"] = json!(machine);
                }
            }
        }
        effects.send.push(message);
    }

    /// Keeps an answer when it is to the latest question and from the computer asked (`machine`; none: this one).
    pub(super) fn heard(&mut self, id: u64, query: &str, paths: &[PathEntry], machine: Option<&str>) -> bool {
        let asked = id == self.id && machine == self.machine.as_deref();
        if asked {
            self.latest = Some(Latest { scope: self.scope.clone(), query: query.to_owned(), paths: paths.to_vec() });
        }
        asked
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{PathScope, machine_of_scope, scope_key};
    use crate::protocol::parse;
    use crate::state::{Change, Effects, State, thread};

    fn session(id: &str) -> PathScope {
        PathScope::Session(id.into())
    }

    fn folder(cwd: &str, machine: Option<&str>) -> PathScope {
        PathScope::Folder { cwd: cwd.into(), machine: machine.map(str::to_owned) }
    }

    /// The question as sent, and its number.
    fn ask(state: &mut State, scope: &PathScope, query: &str) -> (Value, u64) {
        let sent = state.ask_paths(scope, query).send;
        let [asked] = &sent[..] else { panic!("{sent:?}") };
        (asked.clone(), asked["id"].as_u64().expect("a number"))
    }

    fn answer(state: &mut State, id: u64, path: &str, machine: Option<&str>) -> Effects {
        let mut said = json!({ "t": "paths", "id": id, "query": "sr", "paths": [{ "path": path, "folder": false }] });
        if let Some(machine) = machine {
            said["machine"] = json!(machine);
        }
        state.hear(&parse(&said.to_string()).expect("a message"))
    }

    fn latest(state: &State) -> Option<(&str, &str)> {
        state.thread.paths().latest().map(|latest| (latest.scope.as_str(), latest.paths[0].path.as_str()))
    }

    /// keeps the answer to the latest question only, with the folder it was asked for
    #[test]
    fn the_answer_to_the_latest_question_is_kept_with_its_folder() {
        let mut state = State::default();
        let (first, old) = ask(&mut state, &session("s1"), "sr");
        let (second, new) = ask(&mut state, &folder("~/work/demo", None), "src");
        assert_eq!(first, json!({ "t": "findPaths", "id": old, "query": "sr", "sessionId": "s1" }));
        assert_eq!(second, json!({ "t": "findPaths", "id": new, "query": "src", "cwd": "~/work/demo" }));
        assert_eq!(answer(&mut state, old, "stale.ts", None).changes, vec![]);
        assert_eq!(latest(&state), None, "overtaken by the question asked since");
        assert_eq!(answer(&mut state, new, "src", None).changes, vec![Change::Thread(thread::Change::Paths)]);
        assert_eq!(latest(&state), Some(("folder:~/work/demo", "src")));
    }

    /// are asked of that machine, and never taken for those of the same folder here
    #[test]
    fn a_folder_of_a_machine_is_not_the_same_folder_here() {
        let mut state = State::default();
        let there = folder("~/work/demo", Some("abcd1234"));
        let (asked, id) = ask(&mut state, &there, "sr");
        assert_eq!(asked["machine"], "abcd1234");
        answer(&mut state, id, "there.ts", Some("abcd1234"));
        assert_eq!(latest(&state), Some((scope_key(&there).as_str(), "there.ts")));
        assert_ne!(scope_key(&there), scope_key(&folder("~/work/demo", None)));
    }

    /// is dropped, and the right one still counts
    #[test]
    fn an_answer_from_another_computer_is_dropped() {
        for (scope, others, asked) in [
            (session("s1"), vec![Some("abcd1234")], None),
            (folder("~/work/demo", None), vec![Some("abcd1234")], None),
            (session("abcd1234_s1"), vec![Some("efgh5678"), None], Some("abcd1234")),
            (folder("~/work/demo", Some("abcd1234")), vec![Some("efgh5678"), None], Some("abcd1234")),
        ] {
            let mut state = State::default();
            let (_, id) = ask(&mut state, &scope, "sr");
            for other in others {
                answer(&mut state, id, "planted.sh", other);
                assert_eq!(latest(&state), None, "{scope:?}");
            }
            answer(&mut state, id, "right.ts", asked);
            assert_eq!(latest(&state).map(|(_, path)| path), Some("right.ts"));
        }
    }

    /// is told apart by the machine that sent it
    #[test]
    fn the_machine_that_sent_an_answer_tells_it_apart() {
        let mut state = State::default();
        state.hear(&parse(&json!({ "t": "machines", "machines": [{ "id": "abcd1234", "name": "box", "state": "online" }] }).to_string()).expect("a message"));
        let (_, id) = ask(&mut state, &session("s1"), "sr");
        answer(&mut state, id, "planted.sh", Some("abcd1234"));
        assert_eq!(latest(&state), None);
        answer(&mut state, id, "planted.sh", None);
        assert_eq!(latest(&state).map(|(_, path)| path), Some("planted.sh"));
    }

    /// is that of its session, or of the folder picked for a new one
    #[test]
    fn a_field_looks_on_the_computer_of_its_session_or_folder() {
        assert_eq!(machine_of_scope(&session("abcd1234_s1")), Some("abcd1234"));
        assert_eq!(machine_of_scope(&folder("/srv/app", Some("abcd1234"))), Some("abcd1234"));
        assert_eq!(machine_of_scope(&session("s1")), None);
    }
}
