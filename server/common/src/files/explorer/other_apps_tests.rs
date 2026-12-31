use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::json;
use shared::types::OtherApp;

use super::other_apps::other_apps;
use crate::base::environment::Environment;

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn data(&self, name: &str) -> PathBuf {
        self.at(if cfg!(target_os = "macos") { "Library/Application Support" } else { "data" }).join(name)
    }

    fn project(&self, name: &str) -> String {
        fs::create_dir_all(self.at(name)).unwrap();
        crate::files::guard::paths::real_path(&self.at(name)).unwrap().to_string_lossy().into_owned()
    }

    fn found(&self) -> Vec<OtherApp> {
        let data = self.at("data").to_string_lossy().into_owned();
        let env: Environment = ["APPDATA", "XDG_CONFIG_HOME"].into_iter().map(|key| (key.to_owned(), data.clone())).collect();
        other_apps(self.0.path(), &env, &self.at("programs"))
    }
}

#[test]
fn nothing_is_offered_where_no_other_app_was_used() {
    assert!(Home::new().found().is_empty());
}

#[test]
fn an_editor_gives_its_theme_and_the_folders_still_there() {
    let home = Home::new();
    let shop = home.project("code/shop");
    write(&home.data("Code/User/settings.json"), "{\n  // \"workbench.colorTheme\": \"Old\",\n  \"workbench.colorTheme\": \"Bogem's Night Owl\",\n}");
    let address = url::Url::from_file_path(&shop).unwrap();
    for (name, folder) in [("a", address.to_string()), ("b", format!("{address}-gone")), ("c", "vscode-remote://box/home/me/app".to_owned())] {
        write(&home.data(&format!("Code/User/workspaceStorage/{name}/workspace.json")), &json!({ "folder": folder }).to_string());
    }
    let themes = json!([{ "label": "Bogem's Night Owl", "path": "./themes/owl.json" }]);
    write(&home.at(".vscode/extensions/owl/package.json"), &json!({ "contributes": { "themes": themes } }).to_string());
    write(&home.at(".vscode/extensions/owl/themes/owl.json"), "{ \"colors\": {} }");

    let found = home.found();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id.as_str(), &found[0].projects), ("vscode", &vec![shop]));
    let theme = found[0].theme.as_ref().unwrap();
    assert_eq!((theme.name.as_str(), theme.text.as_str()), ("Bogem's Night Owl", "{ \"colors\": {} }"));
}

#[test]
fn a_theme_never_leads_out_of_its_extension() {
    let home = Home::new();
    write(&home.at("elsewhere.json"), "{ \"colors\": {} }");
    write(&home.data("Code/User/settings.json"), "{ \"workbench.colorTheme\": \"Trap\" }");
    let themes = json!([{ "label": "Trap", "path": "../../../elsewhere.json" }]);
    write(&home.at(".vscode/extensions/trap/package.json"), &json!({ "contributes": { "themes": themes } }).to_string());
    assert!(home.found().is_empty());
}

#[test]
fn orca_gives_the_projects_of_this_computer_and_not_those_of_others() {
    let home = Home::new();
    let (shop, far) = (home.project("code/shop"), home.project("code/far"));
    let profile = home.data("orca/profiles/local-default");
    fs::create_dir_all(&profile).unwrap();
    let database = Connection::open(profile.join("profile-state.db")).unwrap();
    database.execute_batch("CREATE TABLE profile_state_documents (domain TEXT PRIMARY KEY, payload TEXT NOT NULL)").unwrap();
    let saved = json!([{ "path": shop }, { "path": far, "connectionId": "box" }]).to_string();
    database.execute("INSERT INTO profile_state_documents VALUES ('repos', ?1)", [saved]).unwrap();
    let found = home.found();
    assert_eq!((found.len(), found[0].id.as_str(), &found[0].projects), (1, "orca", &vec![shop]));
}

#[test]
fn t3_code_gives_the_projects_it_still_has() {
    let home = Home::new();
    let (shop, old) = (home.project("code/shop"), home.project("code/old"));
    fs::create_dir_all(home.at(".t3/userdata")).unwrap();
    let database = Connection::open(home.at(".t3/userdata/statev2.sqlite")).unwrap();
    database.execute_batch("CREATE TABLE projection_projects (workspace_root TEXT, updated_at TEXT, deleted_at TEXT)").unwrap();
    database.execute("INSERT INTO projection_projects VALUES (?1, '2', NULL), (?2, '1', '3')", [&shop, &old]).unwrap();
    let found = home.found();
    assert_eq!((found.len(), found[0].id.as_str(), &found[0].projects), (1, "t3code", &vec![shop]));
}
