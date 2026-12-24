//! server/worker-models.ts: the models each external agent last offered (ACP's `model` option), kept in
//! OFFICE_DIR/worker-models.json (0600, written atomically) so the launcher lists them before a first session of this run;
//! its other options likewise, in worker-options.json.

use std::path::PathBuf;

use serde::Serialize;
use serde_json::Value;
use shared::accounts::agents::stored_options;
use shared::accounts::providers::is_worker_cli;
use shared::types::{Record, WorkerCli, WorkerModel, WorkerOption};

use crate::base::json::{self, as_array, as_json};
use crate::base::stored_file::{read_stored_json, write_whole};

fn models_of(raw: &Value) -> Vec<WorkerModel> {
    let model = |each: &Value| {
        let id = each["id"].as_str().filter(|id| !id.is_empty())?;
        let name = each["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(id);
        Some(WorkerModel { id: id.to_owned(), name: name.to_owned() })
    };
    as_array(raw).iter().filter_map(model).collect()
}

/// What each agent last offered. The file is small and written at once, so that nothing is left to flush.
pub struct AgentMemory<T> {
    models: Record<Vec<T>>,
    file: PathBuf,
    read: fn(&Value) -> Vec<T>,
}

pub type ModelMemory = AgentMemory<WorkerModel>;
pub type OptionMemory = AgentMemory<WorkerOption>;

impl ModelMemory {
    pub fn new(file: PathBuf) -> Self {
        Self { models: Record::default(), file, read: models_of }
    }
}

impl OptionMemory {
    pub fn new(file: PathBuf) -> Self {
        Self { models: Record::default(), file, read: stored_options }
    }
}

impl<T: Clone + Serialize> AgentMemory<T> {
    /// What the file holds, for the agents found now only.
    pub fn load(&mut self, found: &[WorkerCli]) -> Record<Vec<T>> {
        // no file yet, or a broken one, moved aside: nothing remembered
        let raw = read_stored_json(&self.file, Value::is_object, |message| eprintln!("Atrium: {message}")).unwrap_or_default();
        self.models = as_json(&raw)
            .iter()
            .filter(|(cli, _)| is_worker_cli(cli) && found.contains(cli))
            .map(|(cli, list)| (cli.clone(), (self.read)(list)))
            .filter(|(_, models)| !models.is_empty())
            .collect();
        self.models.clone()
    }

    pub fn set(&mut self, cli: &str, models: &[T]) {
        if models.is_empty() {
            return;
        }
        self.models.insert(cli.to_owned(), models.to_vec());
        self.save();
    }

    pub fn forget(&mut self, cli: &str) {
        if self.models.remove(cli).is_some() {
            self.save();
        }
    }

    fn save(&self) {
        // one that fails is not said: the list is asked of the agent again at its next session
        let _ = write_whole(&self.file, &json::stringify_pretty(&self.models));
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;
    use std::fs;

    use super::*;

    fn big() -> WorkerModel {
        WorkerModel { id: "acme/big".into(), name: "Big".into() }
    }

    fn found(clis: &[&str]) -> Vec<WorkerCli> {
        clis.iter().map(|&cli| cli.to_owned()).collect()
    }

    fn saved(file: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
    }

    fn loaded(file: &Path, clis: &[&str]) -> Value {
        serde_json::to_value(ModelMemory::new(file.to_path_buf()).load(&found(clis))).unwrap()
    }

    /// keeps a list across a restart, in a private file, and a new list replaces it
    #[test]
    fn keeps_a_list_across_a_restart_in_a_private_file() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("worker-models.json");
        let mut first = ModelMemory::new(file.to_path_buf());
        first.load(&found(&["opencode", "codex"]));
        first.set("opencode", &[big()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut second = ModelMemory::new(file.to_path_buf());
        assert_eq!(serde_json::to_value(second.load(&found(&["opencode"]))).unwrap(), json!({ "opencode": [{ "id": "acme/big", "name": "Big" }] }));
        second.set("opencode", &[WorkerModel { id: "acme/small".into(), name: "Small".into() }]);
        assert_eq!(saved(&file), json!({ "opencode": [{ "id": "acme/small", "name": "Small" }] }));
    }

    /// drops an agent no longer found, and survives a missing or broken file
    #[test]
    fn drops_an_agent_no_longer_found() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("worker-models.json");
        let big = json!({ "id": "acme/big", "name": "Big" });
        fs::write(&file, json!({ "opencode": [big], "codex": [big], "nobody": [big], "custom": "x", "gemini": [{ "id": 3 }] }).to_string()).unwrap();
        assert_eq!(loaded(&file, &["opencode", "gemini"]), json!({ "opencode": [big] }));
        fs::write(&file, "{ not json").unwrap();
        assert_eq!(loaded(&file, &["opencode"]), json!({}));
        assert_eq!(loaded(&folder.path().join("none.json"), &["opencode"]), json!({}));
    }

    /// forgets an agent on request and ignores an empty list
    #[test]
    fn forgets_an_agent_on_request() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("worker-models.json");
        let mut memory = ModelMemory::new(file.to_path_buf());
        memory.set("opencode", &[big()]);
        memory.set("opencode", &[]);
        memory.set("custom", &[big()]);
        memory.forget("custom");
        memory.forget("kimi");
        assert_eq!(saved(&file), json!({ "opencode": [{ "id": "acme/big", "name": "Big" }] }));
    }

    #[test]
    fn keeps_the_options_as_it_reads_them() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("worker-options.json");
        let option = json!({ "id": "effort", "name": "Effort", "current": "low", "values": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High" }] });
        fs::write(&file, json!({ "codex": [option, { "id": "one-value", "values": [{ "id": "a" }] }] }).to_string()).unwrap();
        let mut memory = OptionMemory::new(file.to_path_buf());
        let kept = memory.load(&found(&["codex"]));
        assert_eq!(serde_json::to_value(&kept).unwrap(), json!({ "codex": [option] }));
        memory.set("gemini", kept.get("codex").unwrap());
        assert_eq!(fs::read_to_string(&file).unwrap(), crate::base::json::stringify_pretty(&json!({ "codex": [option], "gemini": [option] })));
    }
}
