//! server/key-file.ts: the keys of each trigger (handed to its runs' `os-secret` when they start) or each mod (given to its
//! page), when there is no vault (Atrium without its desktop app): written in OFFICE_DIR/trigger-keys.json and
//! mods-env.json, readable by the user's account only, never sent to the page but their names. The sessions' file tools
//! cannot read them either (files/guard/hidden.rs). With a vault, they move there at start (`migrate_shelf`).

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use shared::accounts::secrets::MAX_SECRETS;
use shared::types::{Record, Secret, SecretEntry};

use crate::base::json::{self, Value};
use crate::base::stored_file::{read_stored_json, write_whole};

use super::is_key;
use super::vault::KeyShelf;

pub struct KeyFile {
    file: PathBuf,
    /// by owner, then by name
    kept: RefCell<Record<Record<Secret>>>,
}

impl KeyFile {
    /// No keys from a missing file; an unreadable one is moved aside, and `log` told where.
    pub fn new(file: &Path, log: impl FnOnce(&str)) -> Self {
        let mut kept = Record::default();
        if let Some(Value::Object(raw)) = read_stored_json(file, Value::is_object, log) {
            for (owner, keys) in raw {
                let Value::Object(keys) = keys else { continue };
                let valid: Record<Secret> = keys
                    .into_iter()
                    .filter_map(|(name, value)| match value {
                        Value::String(value) if is_key(&name, &value) => Some((name, Secret::from(value))),
                        _ => None,
                    })
                    .take(MAX_SECRETS)
                    .collect();
                if !valid.is_empty() {
                    kept.insert(owner, valid);
                }
            }
        }
        Self { file: file.to_owned(), kept: RefCell::new(kept) }
    }

    fn save(&self) -> io::Result<()> {
        write_whole(&self.file, &format!("{}\n", json::stringify_pretty(&*self.kept.borrow())))
    }
}

impl KeyShelf for KeyFile {
    fn names(&self, owner: &str) -> Vec<String> {
        let mut names: Vec<String> = self.kept.borrow().get(owner).map(|keys| keys.iter().map(|(name, _)| name.to_owned()).collect()).unwrap_or_default();
        names.sort();
        names
    }

    fn all(&self) -> Record<Vec<String>> {
        let owners: Vec<String> = self.kept.borrow().iter().map(|(owner, _)| owner.to_owned()).collect();
        owners.into_iter().map(|owner| (owner.clone(), self.names(&owner))).collect()
    }

    fn entries(&self, owner: &str) -> Vec<SecretEntry> {
        let entry = |(name, value): (&str, &Secret)| SecretEntry { name: name.to_owned(), value: value.clone(), scope: None };
        self.kept.borrow().get(owner).map(|keys| keys.iter().map(entry).collect()).unwrap_or_default()
    }

    fn set(&self, owner: &str, entries: &[SecretEntry]) -> io::Result<Vec<String>> {
        let mut kept: Vec<String> = Vec::new();
        {
            let mut all = self.kept.borrow_mut();
            let mut keys = all.get(owner).cloned().unwrap_or_default();
            for SecretEntry { name, value, .. } in entries {
                if !is_key(name, value.expose()) || (keys.get(name).is_none() && keys.len() >= MAX_SECRETS) {
                    continue;
                }
                keys.insert(name.clone(), value.clone());
                if !kept.contains(name) {
                    kept.push(name.clone());
                }
            }
            if !kept.is_empty() {
                all.insert(owner.to_owned(), keys);
            }
        }
        if !kept.is_empty() {
            self.save()?;
        }
        Ok(kept)
    }

    fn drop_keys(&self, owner: &str, name: Option<&str>) -> io::Result<()> {
        {
            let mut all = self.kept.borrow_mut();
            let Some(keys) = all.get_mut(owner) else { return Ok(()) };
            if let Some(name) = name
                && keys.remove(name).is_none()
            {
                return Ok(());
            }
            if name.is_none() || keys.is_empty() {
                all.remove(owner);
            }
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::guard::hidden::hidden_rules;
    use crate::keys::vault::KeyShelf;
    use crate::keys::vault::tests::{entry, pairs};
    use serde_json::json;
    use std::fs;

    /// keeps them in a file only the user reads, and gives back their names for the page
    #[test]
    fn keeps_them_in_a_file_only_the_user_reads() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("keys.json");
        let keys = KeyFile::new(&file, |_| {});
        let given = [entry("TOKEN", "one"), entry("bad name", "x"), entry("EMPTY", ""), entry("TOKEN", "two")];
        assert_eq!(keys.set("t1", &given).unwrap(), ["TOKEN"]);
        keys.set("t1", &[entry("API_KEY", "abc")]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(keys.all(), [("t1".to_owned(), vec!["API_KEY".to_owned(), "TOKEN".to_owned()])].into_iter().collect());
        let again = KeyFile::new(&file, |_| {});
        assert_eq!(pairs(&again.entries("t1")), [("TOKEN", "two"), ("API_KEY", "abc")]);
        again.drop_keys("t1", Some("TOKEN")).unwrap();
        assert_eq!(again.names("t1"), ["API_KEY"]);
        again.drop_keys("t1", None).unwrap();
        assert_eq!(json::parse(&fs::read_to_string(&file).unwrap()), Some(json!({})));
    }

    /// starts empty from a missing or broken file
    #[test]
    fn starts_empty_from_a_missing_or_broken_file() {
        let base = tempfile::tempdir().unwrap();
        assert!(KeyFile::new(&base.path().join("none.json"), |_| {}).all().is_empty());
        // a broken one is moved aside, not replaced by the next save, and nothing of it is said
        let file = base.path().join("broken.json");
        fs::write(&file, "{\"t1\":{\"TOKEN\":\"tok-123456\"").unwrap();
        let mut told = String::new();
        let keys = KeyFile::new(&file, |message| told.push_str(message));
        assert!(keys.all().is_empty());
        assert!(told.starts_with("broken.json is unreadable, moved to ") && !told.contains("tok-123456"), "{told}");
        keys.set("t2", &[entry("A", "a")]).unwrap();
        let kept = fs::read_dir(base.path()).unwrap().filter(|found| found.as_ref().unwrap().file_name().to_string_lossy().starts_with("broken.json.corrupt-"));
        assert_eq!(kept.count(), 1);
    }

    /// keeps the sessions’ file tools off Atrium’s key files
    #[test]
    fn keeps_the_file_tools_off_the_key_files() {
        let file = "/Users/me/.open-space/trigger-keys.json".to_owned();
        assert_eq!(hidden_rules(&[file]), ["Read(//Users/me/.open-space/trigger-keys.json)", "Edit(//Users/me/.open-space/trigger-keys.json)"]);
    }

    #[test]
    fn says_when_it_cannot_save_without_naming_a_value() {
        let base = tempfile::tempdir().unwrap();
        let file = base.path().join("keys.json");
        let keys = KeyFile::new(&file, |_| {});
        fs::create_dir_all(file.join("in the way")).unwrap();
        let refused = keys.set("t1", &[entry("TOKEN", "tok-123456")]).unwrap_err();
        assert!(!format!("{refused} {refused:?}").contains("tok-123456"));
        // kept in memory all the same, as the server did
        assert_eq!(keys.names("t1"), ["TOKEN"]);
    }
}

// not carried: takes valid keys from the page only
// because: checking what a page sends is web/messages/, to be carried there
