//! The apps a session's folder can run on a simulator or an emulator: its Expo and React Native apps, the targets of its
//! Xcode projects, the modules of its Gradle ones.

use std::fs::{self, FileType};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;
use shared::types::{AppKind, FoundApp};

use crate::base::json;
use crate::simulators::android::apps::app_modules;

#[derive(Debug, Clone, PartialEq)]
pub struct IosApp {
    pub found: FoundApp,
    /// the folder of its package.json, or of its Xcode project
    pub root: PathBuf,
    /// the folder of its Xcode project: `root`, or its `ios`, maybe not written yet (Expo)
    pub native: PathBuf,
    /// the target Xcode builds, or Gradle's module; "" until the project is written
    pub target: String,
}

/// The Xcode project of a folder and its app targets.
pub struct Project {
    pub file: PathBuf,
    pub targets: Vec<String>,
}

const MAX_DEPTH: usize = 3;
const MAX_FOLDERS: usize = 1000;
const MAX_APPS: usize = 60;
const MAX_FILE: u64 = 20 * 1024 * 1024;
const SKIPPED: [&str; 8] = ["node_modules", "Pods", "DerivedData", "build", "dist", "out", "vendor", "target"];

/// Whether a folder of this name is left unread when looking for apps.
pub(super) fn skipped(name: &str) -> bool {
    name.starts_with('.') || SKIPPED.contains(&name)
}

/// What a folder holds, by name; a link is neither a file nor a folder here.
pub(super) fn entries_of(folder: &Path) -> Vec<(String, FileType)> {
    let Ok(read) = fs::read_dir(folder) else { return Vec::new() };
    let mut entries: Vec<_> = read.filter_map(|entry| entry.ok()).filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.file_type().ok()?))).collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// A plain file of a reasonable size: a link could lead anywhere, an endless file included.
fn read_plain(folder: &Path, entries: &[(String, FileType)], name: &str) -> Option<String> {
    entries.iter().find(|(each, kind)| each == name && kind.is_file())?;
    let file = folder.join(name);
    (fs::metadata(&file).ok()?.len() <= MAX_FILE).then(|| fs::read(&file).ok()).flatten().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn parsed(text: Option<String>) -> Value {
    text.and_then(|text| json::parse(&text)).unwrap_or_default()
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

/// The iOS app targets of an Xcode project file, in its order: no extension, watch app, test, nor app of the Mac alone.
pub fn app_targets(project: &str) -> Vec<String> {
    static MAC: LazyLock<Regex> = LazyLock::new(|| pattern(r#"SDKROOT = macosx;"#));
    static PHONE: LazyLock<Regex> = LazyLock::new(|| pattern(r#"SDKROOT = "?(?:iphoneos|auto)"?;"#));
    static TARGET: LazyLock<Regex> = LazyLock::new(|| pattern(r#"isa = PBXNativeTarget;([\s\S]*?)productType = "([^"]+)";"#));
    static NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r#"\bname = (?:"([^"]+)"|([^;]+));"#));
    let is = |regex: &Regex| regex.is_match(project).unwrap_or(false);
    if is(&MAC) && !is(&PHONE) {
        return Vec::new();
    }
    TARGET
        .captures_iter(project)
        .filter_map(Result::ok)
        .filter(|found| &found[2] == "com.apple.product-type.application")
        .filter_map(|found| {
            let named = NAME.captures(found.get(1)?.as_str()).ok()??;
            Some(named.get(1).or_else(|| named.get(2))?.as_str().to_owned())
        })
        .collect()
}

/// The Xcode project of a folder and its app targets.
pub fn project_in(folder: &Path) -> Option<Project> {
    let (name, _) = entries_of(folder).into_iter().find(|(name, kind)| kind.is_dir() && name.ends_with(".xcodeproj") && name != "Pods.xcodeproj")?;
    let file = folder.join(name);
    let targets = app_targets(&read_plain(&file, &entries_of(&file), "project.pbxproj").unwrap_or_default());
    Some(Project { file, targets })
}

/// Whether React Native comes to a project as Swift packages (its default since 0.89) rather than by CocoaPods, whose
/// Podfile stays there unused.
pub fn uses_swift_packages(folder: &Path) -> bool {
    static LOCAL: LazyLock<Regex> = LazyLock::new(|| pattern(r#"XCLocalSwiftPackageReference;\s*relativePath = "?build/generated/"#));
    let Some(project) = project_in(folder) else { return false };
    let text = read_plain(&project.file, &entries_of(&project.file), "project.pbxproj").unwrap_or_default();
    LOCAL.is_match(&text).unwrap_or(false)
}

/// What xcodebuild opens in a folder: its workspace when it has one (CocoaPods; React Native leaves it behind when it
/// turns to Swift packages), else its project.
pub fn xcode_arguments(folder: &Path) -> Option<[String; 2]> {
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let workspace = entries_of(folder).into_iter().find(|(name, kind)| kind.is_dir() && name.ends_with(".xcworkspace"));
    match workspace {
        Some((name, _)) if !uses_swift_packages(folder) => Some(["-workspace".to_owned(), text(folder.join(name))]),
        _ => Some(["-project".to_owned(), text(project_in(folder)?.file)]),
    }
}

/// The Expo or React Native app a folder is, by its package.json: a package that only depends on one (a monorepo's top) is
/// none. Its id is still to be given.
fn script_app(root: &Path, entries: &[(String, FileType)]) -> Option<IosApp> {
    static CONFIG: LazyLock<Regex> = LazyLock::new(|| pattern(r"^app\.config\.[cm]?[jt]s$"));
    let manifest = parsed(read_plain(root, entries, "package.json"));
    let depends = |name: &str| ["dependencies", "devDependencies"].iter().any(|list| manifest[*list].get(name).is_some());
    let settings = parsed(read_plain(root, entries, "app.json"));
    let configured = settings.get("expo").is_some() || entries.iter().any(|(name, kind)| kind.is_file() && CONFIG.is_match(name).unwrap_or(false));
    let native = root.join("ios");
    let project = project_in(&native);
    let has_project = project.as_ref().is_some_and(|project| !project.targets.is_empty());
    let kind = if depends("expo") && configured {
        AppKind::Expo
    } else if depends("react-native") && (native.join("Podfile").exists() || has_project || !app_modules(&root.join("android")).is_empty()) {
        AppKind::ReactNative
    } else {
        return None;
    };
    let target = project.and_then(|project| project.targets.into_iter().next()).unwrap_or_default();
    let base = root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let named = [&settings["expo"]["name"], &settings["displayName"]].into_iter().filter_map(Value::as_str).find(|name| !name.is_empty());
    let name = named.or(Some(target.as_str())).filter(|name| !name.is_empty()).or_else(|| manifest["name"].as_str().filter(|name| !name.is_empty())).unwrap_or(&base);
    Some(IosApp { found: FoundApp { id: String::new(), name: name.chars().take(80).collect(), kind }, root: root.to_owned(), native, target })
}

/// The apps under a folder, those nearest its top first.
pub fn find_apps(folder: &Path) -> Vec<IosApp> {
    let mut apps: Vec<IosApp> = Vec::new();
    let mut level = vec![folder.to_owned()];
    let mut read = 0;
    let id_of = |root: &Path, target: &str| {
        let below = root.strip_prefix(folder).map(|below| below.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{}:{target}", if below.is_empty() { "." } else { &below })
    };
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for root in &level {
            read += 1;
            if read > MAX_FOLDERS || apps.len() >= MAX_APPS {
                return apps;
            }
            let entries = entries_of(root);
            let script = script_app(root, &entries);
            let is_script = script.is_some();
            if let Some(mut app) = script {
                app.found.id = id_of(root, app.found.kind.as_str());
                apps.push(app);
            } else {
                for target in project_in(root).map(|project| project.targets).unwrap_or_default() {
                    let found = FoundApp { id: id_of(root, &target), name: target.clone(), kind: AppKind::Xcode };
                    apps.push(IosApp { found, root: root.clone(), native: root.clone(), target });
                }
                for module in app_modules(root) {
                    let base = || root.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let name = if module.is_empty() || module == "app" { base() } else { module.clone() };
                    let found = FoundApp { id: id_of(root, &format!("gradle:{module}")), name, kind: AppKind::Gradle };
                    apps.push(IosApp { found, root: root.clone(), native: root.clone(), target: module });
                }
            }
            for (name, kind) in entries {
                let project = name.ends_with(".xcodeproj") || name.ends_with(".xcworkspace");
                let native = is_script && (name == "ios" || name == "android");
                if kind.is_dir() && !skipped(&name) && !project && !native {
                    next.push(root.join(name));
                }
            }
        }
        level = next;
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulators::apps::tests::folder;

    fn target(name: &str, kind: &str) -> String {
        format!("isa = PBXNativeTarget;\n name = {name};\n productType = \"com.apple.product-type.{kind}\";\n")
    }

    const EXPO: &str = r#"{"dependencies":{"expo":"^57.0.0"}}"#;

    fn names(root: &Path) -> Vec<(String, AppKind)> {
        find_apps(root).into_iter().map(|app| (app.found.name, app.found.kind)).collect()
    }

    #[test]
    fn keeps_the_app_targets_of_a_project_only() {
        let project = format!(
            "SDKROOT = iphoneos;{}{}{}{}",
            target("Randos", "application"),
            target("Widget", "app-extension"),
            target("\"Randos admin\"", "application"),
            target("Tests", "bundle.unit-test")
        );
        assert_eq!(app_targets(&project), ["Randos", "Randos admin"]);
        assert!(app_targets(&format!("SDKROOT = macosx;{}", target("Mac", "application"))).is_empty());
    }

    #[test]
    fn finds_an_expo_app_once_with_or_without_its_ios_project_and_the_others_of_a_monorepo() {
        let admin = target("Admin", "application");
        let carnet = target("Carnet", "application");
        let x = target("X", "application");
        let root = folder(&[
            ("package.json", EXPO),
            ("apps/carnet/package.json", EXPO),
            ("apps/carnet/app.json", r#"{"expo":{"name":"Carnet"}}"#),
            ("apps/carnet/ios/Carnet.xcodeproj/project.pbxproj", &carnet),
            ("admin/Admin.xcodeproj/project.pbxproj", &admin),
            ("node_modules/x/X.xcodeproj/project.pbxproj", &x),
        ]);
        assert_eq!(names(root.path()), [("Admin".to_owned(), AppKind::Xcode), ("Carnet".to_owned(), AppKind::Expo)]);
        let apps = find_apps(root.path());
        assert_eq!([apps[0].found.id.as_str(), apps[1].found.id.as_str()], ["admin:Admin", &format!("apps{}carnet:expo", std::path::MAIN_SEPARATOR)]);
        let unwritten = folder(&[("package.json", EXPO), ("app.config.ts", "")]);
        assert_eq!(find_apps(unwritten.path())[0].target, "");
        assert_eq!(find_apps(unwritten.path())[0].found.id, ".:expo");
    }

    #[test]
    fn finds_a_react_native_app_that_has_an_android_project_only() {
        let root = folder(&[
            ("package.json", r#"{"dependencies":{"react-native":"0.83"}}"#),
            ("android/settings.gradle", ""),
            ("android/app/build.gradle", "apply plugin: 'com.android.application'"),
        ]);
        assert_eq!(names(root.path()).into_iter().map(|(_, kind)| kind).collect::<Vec<_>>(), [AppKind::ReactNative]);
    }

    #[test]
    fn opens_the_workspace_of_cocoapods_rather_than_the_project() {
        let workspace = folder(&[("A.xcodeproj/project.pbxproj", ""), ("A.xcworkspace/x", "")]);
        assert_eq!(xcode_arguments(workspace.path()).unwrap()[0], "-workspace");
        let project = folder(&[("A.xcodeproj/project.pbxproj", "")]);
        assert_eq!(xcode_arguments(project.path()).unwrap()[0], "-project");
        assert!(xcode_arguments(folder(&[("readme.md", "")]).path()).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_a_link() {
        let root = folder(&[("app.json", r#"{"expo":{}}"#)]);
        std::os::unix::fs::symlink("/dev/zero", root.path().join("package.json")).unwrap();
        assert!(find_apps(root.path()).is_empty());
    }

    #[test]
    fn a_react_native_app_without_cocoapods_is_one_with_its_xcode_project_alone_and_says_its_libraries_are_swift_packages() {
        let manifest = r#"{"dependencies":{"react-native":"0.89.1"}}"#;
        let packages = format!("{} A7 /* x */ = {{isa = XCLocalSwiftPackageReference; relativePath = build/generated/autolinking;}};", target("Nue", "application"));
        let root = folder(&[("package.json", manifest), ("app.json", r#"{"displayName":"Nue"}"#), ("ios/Nue.xcodeproj/project.pbxproj", &packages)]);
        assert_eq!(names(root.path()), [("Nue".to_owned(), AppKind::ReactNative)]);
        assert!(uses_swift_packages(&root.path().join("ios")));
        let written = packages.replace("; relativePath", ";\n\t\t\trelativePath");
        let saved = folder(&[("Nue.xcodeproj/project.pbxproj", &written), ("Nue.xcworkspace/contents.xcworkspacedata", "")]);
        assert!(uses_swift_packages(saved.path()), "as Xcode writes it");
        assert_eq!(xcode_arguments(saved.path()).unwrap()[0], "-project", "not the workspace CocoaPods left");
    }

    #[test]
    fn cocoapods_is_taken_where_the_project_does_not_list_them_one_of_the_users_own_included() {
        let own = format!("{} B1 = {{isa = XCLocalSwiftPackageReference; relativePath = ../Kit;}};", target("App", "application"));
        assert!(!uses_swift_packages(folder(&[("Podfile", ""), ("App.xcodeproj/project.pbxproj", &own)]).path()));
        assert!(!uses_swift_packages(folder(&[("Podfile", "")]).path()));
    }
}
