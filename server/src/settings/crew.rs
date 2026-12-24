//! The crew file, now only the user's first name (server/crew.ts).

use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::base::json::{self, Json};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::text;
use shared::types::CrewMember;

// ponytail: messages.ts's `MAX_NAME`: take that one once it is carried over
const MAX_NAME: i64 = 40;

/// An agent of a crew of before, on its way to the library.
#[derive(Debug, Clone, PartialEq)]
pub struct LegacyAgent {
    pub name: String,
    pub agent: Value,
}

pub struct Crew {
    entries: Vec<Json>,
    legacy: Vec<LegacyAgent>,
    file: PathBuf,
}

fn name_of(entry: &Json) -> String {
    let name = entry.get("name").and_then(Value::as_str).unwrap_or_default();
    text::slice(text::trim(name), 0, Some(MAX_NAME))
}

fn is_self(entry: &Json) -> bool {
    entry.get("self") == Some(&Value::Bool(true))
}

/// A file of OFFICE_DIR, None when there is none. One that cannot be read, or holds no object, is moved aside and told: the
/// next save replaces nothing.
pub(super) fn read_stored_object(file: &std::path::Path) -> Option<Value> {
    read_stored_json(file, Value::is_object, |message| eprintln!("Atrium: {message}"))
}

/// The JSON of a file that is not ours to move, None when there is none or it cannot be read.
pub(super) fn read_json(file: &std::path::Path) -> Option<Value> {
    json::parse(&String::from_utf8_lossy(&fs::read(file).ok()?))
}

impl Crew {
    pub fn new(file: PathBuf) -> Self {
        Self { entries: Vec::new(), legacy: Vec::new(), file }
    }

    pub fn load(&mut self) {
        let raw = read_stored_object(&self.file).unwrap_or_default();
        self.entries = json::as_array(&raw["members"]).iter().filter_map(|entry| entry.as_object().cloned()).collect();
        self.legacy = self
            .entries
            .iter()
            .filter(|entry| !is_self(entry))
            .filter_map(|entry| Some(LegacyAgent { name: name_of(entry), agent: entry.get("agent").filter(|agent| agent.is_object())?.clone() }))
            .filter(|legacy| !legacy.name.is_empty())
            .collect();
    }

    pub fn self_name(&self) -> Option<String> {
        self.entries.iter().find(|entry| is_self(entry)).map(name_of).filter(|name| !name.is_empty())
    }

    pub fn list(&self) -> Vec<CrewMember> {
        self.self_name().map(|name| CrewMember { name, is_self: Some(true) }).into_iter().collect()
    }

    pub fn legacy_agents(&self) -> &[LegacyAgent] {
        &self.legacy
    }

    pub fn drop_legacy_agents(&mut self) -> io::Result<()> {
        if self.legacy.is_empty() {
            return Ok(());
        }
        self.legacy.clear();
        for entry in &mut self.entries {
            entry.shift_remove("agent");
        }
        write_whole(&self.file, &json::stringify_pretty(&json!({ "members": self.entries })))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use shared::types::CrewMember;

    fn loaded(content: Option<Value>) -> (tempfile::TempDir, Crew) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("crew.json");
        if let Some(content) = content {
            std::fs::write(&file, content.to_string()).unwrap();
        }
        let mut crew = Crew::new(file);
        crew.load();
        (folder, crew)
    }

    /// reads the user alone, whoever else is in the file
    #[test]
    fn reads_the_user_alone() {
        let (_folder, crew) = loaded(Some(json!({ "members": [{ "name": "Lina", "look": null }, { "name": "Max", "look": null, "self": true, "birthday": "01-02" }] })));
        assert_eq!(crew.self_name().as_deref(), Some("Max"));
        assert_eq!(crew.list(), [CrewMember { name: "Max".into(), is_self: Some(true) }]);
    }

    /// has no one without a file
    #[test]
    fn has_no_one_without_a_file() {
        let (_folder, crew) = loaded(None);
        assert_eq!(crew.self_name(), None);
        assert_eq!(crew.list(), []);
    }

    /// hands over the agents of old crews and keeps everyone else in the file
    #[test]
    fn hands_over_the_agents_of_old_crews() {
        let (folder, mut crew) = loaded(Some(json!({ "members": [{ "name": "Ana", "look": null, "agent": { "prompt": "Design." } }, { "name": "Max", "self": true }] })));
        assert_eq!(crew.legacy_agents().iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["Ana"]);
        crew.drop_legacy_agents().unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(folder.path().join("crew.json")).unwrap()).unwrap();
        assert_eq!(saved["members"], json!([{ "name": "Ana", "look": null }, { "name": "Max", "self": true }]));
    }

    #[test]
    fn keeps_the_order_of_what_it_leaves_and_writes_nothing_without_an_old_agent() {
        let (folder, mut crew) = loaded(Some(json!({ "members": [{ "agent": {}, "name": "Ana", "look": null, "jobs": [] }] })));
        crew.drop_legacy_agents().unwrap();
        let file = folder.path().join("crew.json");
        assert!(std::fs::read_to_string(&file).unwrap().find("\"name\"").unwrap() < std::fs::read_to_string(&file).unwrap().find("\"look\"").unwrap());
        std::fs::remove_file(&file).unwrap();
        crew.drop_legacy_agents().unwrap();
        assert!(!file.exists());
        assert!(crew.legacy_agents().is_empty());
    }
}
