//! The Desktop and Documents of Windows, wherever they were moved.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::base::{json, windows};

pub fn parse_known_folders(raw: &str) -> Vec<String> {
    let Some(Value::Array(values)) = json::parse(raw) else { return Vec::new() };
    values.iter().filter_map(Value::as_str).filter(|value| Path::new(value).has_root() && !value.contains('\0')).map(str::to_owned).collect()
}

const ASK_WINDOWS: &str = "ConvertTo-Json -Compress -InputObject @([Environment]::GetFolderPath('DesktopDirectory'), [Environment]::GetFolderPath('MyDocuments'))";

/// Windows known folders may live under OneDrive or on another drive. No folder contents are read.
pub async fn windows_known_folders(home: &Path, supplied: Option<&str>) -> Vec<String> {
    let given = supplied.map(parse_known_folders).unwrap_or_default();
    if !given.is_empty() {
        return given;
    }
    let found = parse_known_folders(&windows::script(ASK_WINDOWS, &[], Duration::from_secs(5)).await.unwrap_or_default());
    if found.is_empty() { ["Desktop", "Documents"].map(|name| home.join(name).to_string_lossy().into_owned()).to_vec() } else { found }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::guard::paths::suggest_roots;
    use crate::files::guard::paths::tests::{put, temporary};

    /// offers redirected Windows known folders, without scanning OneDrive, AppData or stale local copies
    #[tokio::test]
    async fn offers_redirected_known_folders() {
        let (_folder, home) = temporary();
        let (desktop, documents) = (home.join("OneDrive").join("Bureau"), home.join("OneDrive").join("Documents"));
        for folder in [&desktop, &documents, &home.join("Desktop"), &home.join("Documents")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        for project in ["AppData/project", "Code/app"] {
            put(home.join(project).join("package.json"), "{}");
        }
        let text = |path: &std::path::PathBuf| path.to_str().unwrap().to_owned();
        let supplied = serde_json::to_string(&[text(&desktop), text(&documents)]).unwrap();
        let paths = windows_known_folders(&home, Some(&supplied)).await;
        assert_eq!(paths, [text(&desktop), text(&documents)]);
        let offered: Vec<(String, f64)> = suggest_roots(&home, Some(&paths)).into_iter().map(|root| (root.path, root.projects.0)).collect();
        assert_eq!(offered, [(text(&home.join("Code")), 1.0), (text(&desktop), -1.0), (text(&documents), -1.0)]);
        assert_eq!(parse_known_folders(&serde_json::json!(["relative", 42, text(&desktop), format!("{}\0", text(&desktop))]).to_string()), [text(&desktop)]);
        assert!(parse_known_folders("bad json").is_empty() && parse_known_folders("{}").is_empty());
        assert!(!suggest_roots(&home, Some(&[text(&home.join("missing"))])).iter().any(|root| root.path.ends_with("missing")));
    }

    // not carried: saves native Windows notes settings and expands legacy native home paths
    // because: it reads settings.ts's parsePreferences, which the port of the settings holds; the paths themselves are tested in shared/lists/paths.rs

    #[test]
    fn offers_desktop_and_documents_unread_and_the_fullest_folders_first() {
        let (_folder, home) = temporary();
        for project in ["one/a", "two/a", "two/group/b", "Library/app", "Desktop/app"] {
            put(home.join(project).join("package.json"), "{}");
        }
        let offered: Vec<(String, f64)> = suggest_roots(&home, None).into_iter().map(|root| (root.path, root.projects.0)).collect();
        let at = |name: &str| home.join(name).to_str().unwrap().to_owned();
        assert_eq!(offered, [(at("two"), 2.0), (at("one"), 1.0), (at("Desktop"), -1.0)]);
        assert!(suggest_roots(&home.join("gone"), None).is_empty());
    }
}
