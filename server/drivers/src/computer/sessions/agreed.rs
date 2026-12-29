//! The apps of the Mac the user agreed to for good, in a file of their own: no setting a session may change holds them.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;

use serde_json::Value;
use shared::types::ComputerApp;

use crate::base::stored_file::{read_stored_json, write_whole};

pub struct AgreedApps {
    file: PathBuf,
    apps: RefCell<Vec<ComputerApp>>,
}

fn app_of(raw: &Value) -> Option<ComputerApp> {
    let bundle_id = raw["bundleId"].as_str().filter(|bundle_id| !bundle_id.is_empty())?;
    Some(ComputerApp { bundle_id: bundle_id.to_owned(), name: raw["name"].as_str()?.to_owned() })
}

impl AgreedApps {
    pub fn new(file: PathBuf, log: impl FnOnce(&str)) -> Self {
        let raw = read_stored_json(&file, Value::is_array, log);
        let apps = raw.as_ref().and_then(Value::as_array).map(|raw| raw.iter().filter_map(app_of).collect()).unwrap_or_default();
        Self { file, apps: RefCell::new(apps) }
    }

    pub fn list(&self) -> Vec<ComputerApp> {
        self.apps.borrow().clone()
    }

    /// Under the name its card gave: another app that takes the same identifier later changes that name, and is asked about.
    pub fn has(&self, app: &ComputerApp) -> bool {
        self.apps.borrow().contains(app)
    }

    pub fn add(&self, app: ComputerApp) -> io::Result<()> {
        let mut apps = self.list();
        apps.retain(|each| each.bundle_id != app.bundle_id);
        apps.push(app);
        self.save(apps)
    }

    pub fn remove(&self, bundle_id: &str) -> io::Result<()> {
        let mut apps = self.list();
        apps.retain(|each| each.bundle_id != bundle_id);
        self.save(apps)
    }

    fn save(&self, apps: Vec<ComputerApp>) -> io::Result<()> {
        write_whole(&self.file, &serde_json::to_string(&apps)?)?;
        self.apps.replace(apps);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> ComputerApp {
        ComputerApp { bundle_id: "com.apple.Notes".into(), name: "Notes".into() }
    }

    fn read(file: &std::path::Path) -> AgreedApps {
        AgreedApps::new(file.to_owned(), |said| panic!("{said}"))
    }

    /// are still there after a restart, until taken back
    #[test]
    fn are_still_there_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("apps.json");
        read(&file).add(notes()).unwrap();
        let again = read(&file);
        assert_eq!(again.list(), [notes()]);
        again.remove("com.apple.Notes").unwrap();
        assert!(read(&file).list().is_empty());
    }

    /// are known by their identifier and their name: another app that takes the identifier is not agreed
    #[test]
    fn are_known_by_their_identifier_and_their_name() {
        let folder = tempfile::tempdir().unwrap();
        let apps = read(&folder.path().join("names.json"));
        apps.add(notes()).unwrap();
        assert!(apps.has(&notes()));
        assert!(!apps.has(&ComputerApp { name: "Notes / Calculator".into(), ..notes() }));
    }

    /// are none when the file says nothing that can be read
    #[test]
    fn are_none_when_the_file_says_nothing_that_can_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("broken.json");
        std::fs::write(&file, r#"[{"bundleId":""},3,{"name":"x"}]"#).unwrap();
        assert!(read(&file).list().is_empty());
    }

    /// an app it could not write is not agreed to
    #[test]
    fn an_app_it_cannot_write_is_not_kept() {
        let folder = tempfile::tempdir().unwrap();
        let apps = read(&folder.path().join("apps.json"));
        std::fs::create_dir(folder.path().join("apps.json")).unwrap();
        assert!(apps.add(notes()).is_err());
        assert!(!apps.has(&notes()));
    }
}
