//! The keys a trigger hands its runs and its script: those pasted in it (its shelf, keys/vault.rs or key_file.rs) and the
//! saved ones the user linked to it, read in the vault at each run. One name, one key: linking a saved one takes the place
//! of the one pasted under that name, and the other way round. Only the page links a key (linkTriggerKeys).

use std::io;
use std::path::Path;
use std::rc::Rc;

use shared::types::{KeyLink, Record, SecretEntry, Trigger, VaultScope};

use crate::git::worktrees::project_of;
use crate::i18n::st;
use crate::keys::vault::{KeyShelf, Vault};

pub struct TriggerKeys {
    shelf: Rc<dyn KeyShelf>,
    vault: Option<Rc<Vault>>,
}

/// What the page shows of the keys of some triggers: names and scopes only.
#[derive(Default)]
pub struct Shown {
    pub keys: Record<Vec<String>>,
    pub links: Record<Vec<KeyLink>>,
    pub projects: Record<String>,
}

impl TriggerKeys {
    pub fn new(shelf: Rc<dyn KeyShelf>, vault: Option<Rc<Vault>>) -> Self {
        Self { shelf, vault }
    }

    /// The names of a trigger's keys, linked ones included.
    pub fn names(&self, id: &str) -> Vec<String> {
        let mut names = self.shelf.names(id);
        for name in self.vault.as_ref().and_then(|vault| vault.linked_names().get(id).cloned()).unwrap_or_default() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The keys a run gets (`only`: those its script names). An error, naming them, when one linked cannot be given: a run
    /// never starts without a key the user chose for it.
    pub fn for_run(&self, trigger: &Trigger, only: Option<&[String]>) -> Result<Vec<SecretEntry>, String> {
        let wanted = |name: &str| only.is_none_or(|only| only.iter().any(|each| each == name));
        let mut keys = self.shelf.entries(&trigger.id);
        keys.retain(|entry| wanted(&entry.name));
        let Some(vault) = &self.vault else { return Ok(keys) };
        if !keys.is_empty() {
            vault.touch_owner(&VaultScope::Trigger { id: trigger.id.clone() }, &trigger.input.name);
        }
        let project = project(trigger);
        let broken: Vec<String> = vault.links_of(&trigger.id, &project).into_iter().filter(|link| link.problem.is_some() && wanted(&link.name)).map(|link| link.name).collect();
        if !broken.is_empty() {
            return Err((st().triggers.linked_keys)(&broken));
        }
        for (id, entry) in vault.linked_entries(&trigger.id, &project) {
            if wanted(&entry.name) {
                vault.touch(&id, &trigger.input.name, None);
                keys.push(entry);
            }
        }
        Ok(keys)
    }

    /// Keeps keys typed in a trigger: each takes the place of the saved one linked under its name.
    pub fn paste(&self, id: &str, entries: &[SecretEntry]) -> io::Result<()> {
        for name in self.shelf.set(id, entries)? {
            if let Some(vault) = &self.vault {
                vault.unlink(id, Some(&name));
            }
        }
        Ok(())
    }

    /// Links saved keys to a trigger: each takes the place of the one typed under its name.
    pub fn link(&self, trigger: &Trigger, keys: &[String]) -> io::Result<()> {
        let Some(vault) = &self.vault else { return Ok(()) };
        let project = project(trigger);
        for key in keys {
            if let Some(name) = vault.link(&trigger.id, key, &project) {
                self.shelf.drop_keys(&trigger.id, Some(&name))?;
            }
        }
        Ok(())
    }

    /// Forgets one of a trigger's keys, or all of them; a linked one stays saved.
    pub fn drop_keys(&self, id: &str, name: Option<&str>) -> io::Result<()> {
        self.shelf.drop_keys(id, name)?;
        if let Some(vault) = &self.vault {
            vault.unlink(id, name);
        }
        Ok(())
    }

    /// Forgets what the triggers gone had.
    pub fn prune(&self, kept: impl Fn(&str) -> bool) -> io::Result<()> {
        let mut ids: Vec<String> = self.shelf.all().iter().map(|(id, _)| id.to_owned()).collect();
        if let Some(vault) = &self.vault {
            ids.extend(vault.linked_names().iter().map(|(id, _)| id.to_owned()));
        }
        ids.sort();
        ids.dedup();
        for id in ids.iter().filter(|id| !kept(id)) {
            self.drop_keys(id, None)?;
        }
        Ok(())
    }

    /// What the page shows of the keys of these triggers.
    pub fn shown(&self, triggers: &[Trigger]) -> Shown {
        let mut shown = Shown { keys: self.shelf.all(), links: Record::default(), projects: Record::default() };
        let Some(vault) = &self.vault else { return shown };
        for trigger in triggers {
            let project = project(trigger);
            let linked = vault.links_of(&trigger.id, &project);
            if !project.is_empty() {
                shown.projects.insert(trigger.id.clone(), project);
            }
            if !linked.is_empty() {
                shown.links.insert(trigger.id.clone(), linked);
            }
        }
        shown
    }
}

/// What the keys of a trigger depend on: the project of its folder, else of its script's when it launches a pipeline; ""
/// with neither.
fn project(trigger: &Trigger) -> String {
    let own = Some(trigger.input.cwd.as_str()).filter(|cwd| !cwd.is_empty());
    let folder = own.or_else(|| trigger.input.script.as_ref().map(|script| script.cwd.as_str()).filter(|cwd| !cwd.is_empty()));
    folder.map_or_else(String::new, |folder| project_of(Path::new(folder)).to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use shared::automation::triggers::default_trigger;
    use shared::types::{KeyLinkProblem, KeyLinkScope, Secret};
    use tokio::task::LocalSet;

    use super::*;
    use crate::keys::key_file::KeyFile;
    use crate::keys::vault::testing::{all, entry, open, pairs, project, secret};
    use crate::keys::vault::{ShelfKind, VaultShelf, read_vault_owners, write_vault_owners};

    struct Folders {
        _base: tempfile::TempDir,
        file: std::path::PathBuf,
        app: String,
        other: String,
    }

    fn folders() -> Folders {
        let base = tempfile::tempdir().unwrap();
        let real = crate::git::worktrees::project_of(base.path());
        let repo = |name: &str| {
            fs::create_dir_all(real.join(name).join(".git")).unwrap();
            real.join(name).to_string_lossy().into_owned()
        };
        Folders { file: real.join("vault.json"), app: repo("app"), other: repo("other"), _base: base }
    }

    async fn setup(file: &Path) -> (Rc<Vault>, TriggerKeys) {
        let vault = open(file).await;
        let keys = TriggerKeys::new(Rc::new(VaultShelf::new(vault.clone(), ShelfKind::Trigger)), Some(vault.clone()));
        (vault, keys)
    }

    fn trigger(cwd: &str) -> Trigger {
        let mut input = default_trigger();
        input.name = "Night".to_owned();
        input.cwd = cwd.to_owned();
        Trigger { input, id: "night0001".to_owned(), token: Secret::default(), created_at: shared::types::Num(0.0) }
    }

    fn id_of(vault: &Vault, name: &str, owner: Option<&str>) -> String {
        vault.list().into_iter().find(|key| key.name == name && key.owner.as_deref() == owner).unwrap().id
    }

    fn links(keys: &TriggerKeys, trigger: &Trigger) -> Vec<KeyLink> {
        keys.shown(std::slice::from_ref(trigger)).links.get(&trigger.id).cloned().unwrap_or_default()
    }

    fn given(keys: &TriggerKeys, trigger: &Trigger) -> Vec<(String, String)> {
        keys.for_run(trigger, None).unwrap().iter().map(|entry| (entry.name.clone(), entry.value.expose().to_owned())).collect()
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_owned(), value.to_owned())
    }

    /// are given to its runs with the value they have then, and stay linked after a restart
    #[tokio::test]
    async fn are_given_with_the_value_they_have_then() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("api-old"));
                vault.set("DB", project(&folders.app), &secret("db-1"));
                keys.link(&night, &[id_of(&vault, "API", None), id_of(&vault, "DB", Some(&folders.app))]).unwrap();
                vault.replace(&id_of(&vault, "API", None), &secret("api-new"));
                assert_eq!(given(&keys, &night), [pair("API", "api-new"), pair("DB", "db-1")]);
                assert_eq!(keys.names(&night.id), ["API", "DB"]);
                let used = vault.list().into_iter().find(|key| key.name == "API").unwrap().last_used.unwrap();
                assert_eq!(used.by, "Night");
                vault.flush().await.unwrap();
                let saved = fs::read_to_string(&folders.file).unwrap();
                assert!(!saved.contains("api-new") && !saved.contains("db-1"));
                let (vault, keys) = setup(&folders.file).await;
                assert_eq!(given(&keys, &night), [pair("API", "api-new"), pair("DB", "db-1")]);
                assert_eq!(vault.list().into_iter().find(|key| key.name == "API").unwrap().triggers, Some(vec![night.id.clone()]));
            })
            .await;
    }

    /// stop the run and say why once deleted, and work again once saved anew
    #[tokio::test]
    async fn stop_the_run_once_deleted() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("api-1"));
                keys.link(&night, &[id_of(&vault, "API", None)]).unwrap();
                vault.remove(&id_of(&vault, "API", None));
                assert_eq!(links(&keys, &night), [KeyLink { name: "API".to_owned(), scope: KeyLinkScope::All, project: None, problem: Some(KeyLinkProblem::Gone) }]);
                let why = (crate::i18n::st().triggers.linked_keys)(&["API".to_owned()]);
                assert_eq!(keys.for_run(&night, None).unwrap_err(), why);
                assert_eq!(keys.for_run(&night, Some(&["API".to_owned()])).unwrap_err(), why);
                assert!(keys.for_run(&night, Some(&["ELSE".to_owned()])).unwrap().is_empty(), "a script that does not name it still runs");
                vault.set("API", all(), &secret("api-2"));
                assert_eq!(given(&keys, &night), [pair("API", "api-2")]);
            })
            .await;
    }

    /// say so when their value cannot be opened, and are not offered
    #[tokio::test]
    async fn say_so_when_their_value_cannot_be_opened() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("api-1"));
                keys.link(&night, &[id_of(&vault, "API", None)]).unwrap();
                vault.flush().await.unwrap();
                let saved = fs::read_to_string(&folders.file).unwrap();
                let sealed = saved.split("\"sealed\": \"").nth(1).unwrap().split('"').next().unwrap();
                fs::write(&folders.file, saved.replace(sealed, "from another keychain")).unwrap();
                let (vault, keys) = setup(&folders.file).await;
                assert_eq!(links(&keys, &night)[0].problem, Some(KeyLinkProblem::Unreadable));
                assert!(vault.list()[0].unreadable);
                assert!(keys.for_run(&night, None).is_err());
                let other = Trigger { id: "day000001".to_owned(), ..trigger(&folders.app) };
                keys.link(&other, &[id_of(&vault, "API", None)]).unwrap();
                assert!(links(&keys, &other).is_empty());
            })
            .await;
    }

    /// are those for every session or for its own project, never another’s nor another owner’s
    #[tokio::test]
    async fn are_those_of_every_session_or_its_own_project() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("THEIRS", project(&folders.other), &secret("other-1"));
                vault.set("MOD", VaultScope::Mod { id: "my-mod".to_owned() }, &secret("mod-1"));
                let mut asked: Vec<String> = vault.list().into_iter().map(|key| key.id).collect();
                asked.push("unknown".to_owned());
                keys.link(&night, &asked).unwrap();
                assert!(keys.names(&night.id).is_empty());
                vault.set("DB", project(&folders.app), &secret("db-1"));
                keys.link(&night, &[id_of(&vault, "DB", Some(&folders.app))]).unwrap();
                let moved = trigger(&folders.other);
                assert_eq!(links(&keys, &moved)[0].problem, Some(KeyLinkProblem::OtherProject));
                assert!(keys.for_run(&moved, None).is_err());
            })
            .await;
    }

    /// take the place of the key pasted under that name, and the other way round
    #[tokio::test]
    async fn take_the_place_of_the_pasted_key() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("saved"));
                vault.set("API", project(&folders.app), &secret("project"));
                keys.paste(&night.id, &[entry("API", "pasted")]).unwrap();
                keys.link(&night, &[id_of(&vault, "API", None)]).unwrap();
                assert_eq!(given(&keys, &night), [pair("API", "saved")]);
                keys.link(&night, &[id_of(&vault, "API", Some(&folders.app))]).unwrap();
                assert_eq!(given(&keys, &night), [pair("API", "project")]);
                keys.paste(&night.id, &[entry("API", "pasted")]).unwrap();
                assert_eq!(given(&keys, &night), [pair("API", "pasted")]);
                assert!(links(&keys, &night).is_empty());
            })
            .await;
    }

    /// go with the trigger, the saved key staying
    #[tokio::test]
    async fn go_with_the_trigger() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("api-1"));
                keys.link(&night, &[id_of(&vault, "API", None)]).unwrap();
                keys.prune(|id| id == night.id).unwrap();
                assert_eq!(keys.names(&night.id), ["API"]);
                keys.prune(|_| false).unwrap();
                assert!(keys.names(&night.id).is_empty());
                assert_eq!(vault.lookup("API", &folders.app).unwrap().value.expose(), "api-1");
            })
            .await;
    }

    /// of a pipeline’s trigger follow the folder of its script
    #[tokio::test]
    async fn follow_the_folder_of_the_script() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                vault.set("DB", project(&folders.app), &secret("db-1"));
                let mut launcher = trigger("");
                launcher.input.script = Some(serde_json::from_value(serde_json::json!({ "command": "true", "minutes": 1, "keys": ["DB"], "cwd": folders.app })).unwrap());
                keys.link(&launcher, &[id_of(&vault, "DB", Some(&folders.app))]).unwrap();
                assert_eq!(pairs(&keys.for_run(&launcher, Some(&["DB".to_owned()])).unwrap()), [("DB", "db-1")]);
            })
            .await;
    }

    /// are named beside the data for a server without the app, never with a value
    #[tokio::test]
    async fn are_named_beside_the_data() {
        LocalSet::new()
            .run_until(async {
                let folders = folders();
                let (vault, keys) = setup(&folders.file).await;
                let night = trigger(&folders.app);
                vault.set("API", all(), &secret("api-1"));
                keys.link(&night, &[id_of(&vault, "API", None)]).unwrap();
                let file = folders.file.with_file_name("owners.json");
                write_vault_owners(&file, &vault).unwrap();
                assert_eq!(read_vault_owners(&file).unwrap().triggers.get(&night.id), Some(&vec!["API".to_owned()]));
                let shown = keys.shown(std::slice::from_ref(&night));
                assert_eq!(shown.projects.get(&night.id), Some(&folders.app));
                assert!(!serde_json::to_string(&(&shown.keys, &shown.links)).unwrap().contains("api-1"));
            })
            .await;
    }

    /// do not exist without a vault
    #[test]
    fn do_not_exist_without_a_vault() {
        let base = tempfile::tempdir().unwrap();
        let keys = TriggerKeys::new(Rc::new(KeyFile::new(&base.path().join("trigger-keys.json"), |_| {})), None);
        let night = trigger("");
        keys.paste(&night.id, &[entry("TOKEN", "tok-1")]).unwrap();
        keys.link(&night, &["any".to_owned()]).unwrap();
        assert_eq!(given(&keys, &night), [pair("TOKEN", "tok-1")]);
        let shown = keys.shown(std::slice::from_ref(&night));
        assert_eq!(shown.keys.get(&night.id), Some(&vec!["TOKEN".to_owned()]));
        assert!(shown.links.is_empty() && shown.projects.is_empty());
    }
}
