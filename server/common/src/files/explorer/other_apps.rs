//! What the coding apps of this computer already hold, to offer it at the first start: the projects opened in them and
//! their theme. Their files are read here and never written.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use shared::types::{OtherApp, OtherTheme};
use url::Url;

use crate::base::environment::Environment;
use crate::files::guard::paths::{is_within, real_path};

const PROJECTS_MAX: usize = 60;
const FILE_MAX: u64 = 1_000_000;

struct Editor {
    id: &'static str,
    name: &'static str,
    data: &'static [&'static str],
    extensions: &'static str,
    bundles: &'static [&'static str],
}

const EDITORS: [Editor; 3] = [
    Editor { id: "cursor", name: "Cursor", data: &["Cursor", "Cursor Nightly"], extensions: ".cursor/extensions", bundles: &["Cursor", "Cursor Nightly"] },
    Editor { id: "windsurf", name: "Windsurf", data: &["Windsurf"], extensions: ".windsurf/extensions", bundles: &["Windsurf"] },
    Editor { id: "vscode", name: "VS Code", data: &["Code"], extensions: ".vscode/extensions", bundles: &["Visual Studio Code"] },
];

/// Where the apps of this computer keep what they know.
fn data_folder(home: &Path, env: &Environment) -> PathBuf {
    let given = |variable: &str| env.get(variable).filter(|folder| !folder.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else if cfg!(windows) {
        given("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
    } else {
        given("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
    }
}

fn small_file(file: &Path) -> Option<String> {
    let about = fs::metadata(file).ok()?;
    (about.is_file() && about.len() <= FILE_MAX).then(|| fs::read_to_string(file).ok()).flatten()
}

fn json_file(file: &Path) -> Option<Value> {
    serde_json::from_str(small_file(file)?.trim_start_matches('\u{feff}')).ok()
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).map(|entries| entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect()).unwrap_or_default()
}

/// The folders still there, inside the home, each once, in the order given.
fn projects(home: &Path, folders: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    let mut seen = HashSet::new();
    let there = folders.into_iter().filter_map(|folder| real_path(&folder).ok());
    let kept = there.filter(|folder| folder.is_dir() && folder != home && is_within(home, folder) && seen.insert(folder.clone()));
    kept.take(PROJECTS_MAX).map(|folder| folder.to_string_lossy().into_owned()).collect()
}

/// The folders an editor opened, the latest first.
fn opened_folders(user: &Path) -> Vec<PathBuf> {
    let mut opened: Vec<_> = folders_in(&user.join("workspaceStorage"))
        .into_iter()
        .filter_map(|workspace| {
            let folder = Url::parse(json_file(&workspace.join("workspace.json"))?["folder"].as_str()?).ok().filter(|folder| folder.scheme() == "file")?;
            let used = fs::metadata(workspace.join("state.vscdb")).or_else(|_| fs::metadata(&workspace)).and_then(|about| about.modified()).ok()?;
            Some((used, folder.to_file_path().ok()?))
        })
        .collect();
    opened.sort_by_key(|one| std::cmp::Reverse(one.0));
    opened.into_iter().map(|(_, folder)| folder).collect()
}

fn theme_named(settings: &str) -> Option<String> {
    static CHOSEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)^[\s{,]*"workbench\.colorTheme"\s*:\s*("(?:[^"\\]|\\.)*")"#).expect("a fixed pattern"));
    serde_json::from_str(CHOSEN.captures(settings).ok()??.get(1)?.as_str()).ok()
}

/// The file of a theme, among those the extensions of `folders` bring.
fn theme_file(folders: &[PathBuf], name: &str) -> Option<PathBuf> {
    folders.iter().flat_map(|folder| folders_in(folder)).find_map(|extension| {
        let about = json_file(&extension.join("package.json"))?;
        let themes = about["contributes"]["themes"].as_array()?;
        let theme = themes.iter().find(|theme| theme["id"] == name || theme["label"] == name)?;
        let file = real_path(&extension.join(theme["path"].as_str()?)).ok()?;
        is_within(&real_path(&extension).ok()?, &file).then_some(file)
    })
}

fn editor(editor: &Editor, home: &Path, data: &Path, programs: &Path) -> Option<OtherApp> {
    let user = editor.data.iter().map(|name| data.join(name).join("User")).find(|user| user.is_dir())?;
    let theme = small_file(&user.join("settings.json")).and_then(|settings| theme_named(&settings)).and_then(|name| {
        let bundled = editor.bundles.iter().map(|name| programs.join(format!("{name}.app/Contents/Resources/app/extensions")));
        let folders: Vec<_> = std::iter::once(home.join(editor.extensions)).chain(bundled).collect();
        let text = small_file(&theme_file(&folders, &name)?)?;
        Some(OtherTheme { name, text })
    });
    Some(OtherApp { id: editor.id.to_owned(), name: editor.name.to_owned(), projects: projects(home, opened_folders(&user)), theme })
}

/// A database of another app, which may be running.
fn database(file: &Path) -> Option<Connection> {
    file.is_file().then(|| Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()).flatten()
}

fn orca_folders(repositories: &Value) -> Vec<PathBuf> {
    let here = |repository: &&Value| repository["connectionId"].is_null() && repository["executionHostId"].as_str().is_none_or(|host| host == "local");
    repositories.as_array().into_iter().flatten().filter(here).filter_map(|repository| Some(PathBuf::from(repository["path"].as_str()?))).collect()
}

/// The projects of a profile of Orca, from its database, else from the file older versions kept.
fn orca_projects(profile: &Path) -> Vec<PathBuf> {
    let saved = || -> Option<Value> {
        let connection = database(&profile.join("profile-state.db"))?;
        let saved: String = connection.query_row("SELECT payload FROM profile_state_documents WHERE domain = 'repos'", [], |row| row.get(0)).ok()?;
        serde_json::from_str(&saved).ok()
    };
    let older = || json_file(&profile.join("orca-data.json")).map(|mut saved| saved["repos"].take());
    saved().or_else(older).map(|repositories| orca_folders(&repositories)).unwrap_or_default()
}

fn orca(home: &Path, data: &Path) -> Option<OtherApp> {
    let profiles = folders_in(&data.join("orca").join("profiles"));
    let found = projects(home, profiles.iter().flat_map(|profile| orca_projects(profile)));
    (!profiles.is_empty()).then(|| OtherApp { id: "orca".to_owned(), name: "Orca".to_owned(), projects: found, theme: None })
}

fn t3_code(home: &Path) -> Option<OtherApp> {
    let database = database(&home.join(".t3").join("userdata").join("statev2.sqlite"))?;
    let mut asked = database.prepare("SELECT workspace_root FROM projection_projects WHERE deleted_at IS NULL ORDER BY updated_at DESC").ok()?;
    let folders: Vec<_> = asked.query_map([], |row| row.get::<_, String>(0)).ok()?.flatten().map(PathBuf::from).collect();
    Some(OtherApp { id: "t3code".to_owned(), name: "T3 Code".to_owned(), projects: projects(home, folders), theme: None })
}

/// The apps that hold something to take, those that drive agents first. `programs`: where the system installs them.
pub fn other_apps(home: &Path, env: &Environment, programs: &Path) -> Vec<OtherApp> {
    let Ok(home) = real_path(home) else { return Vec::new() };
    let data = data_folder(&home, env);
    let editors = EDITORS.iter().map(|one| editor(one, &home, &data, programs));
    [orca(&home, &data), t3_code(&home)].into_iter().chain(editors).flatten().filter(|app| !app.projects.is_empty() || app.theme.is_some()).collect()
}
