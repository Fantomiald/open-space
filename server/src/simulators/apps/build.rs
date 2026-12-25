//! What Xcode's tools print, read: the file being compiled, the errors of a build, the settings of a target, the log of an
//! app, the apps of a device. Pure functions, on real outputs of Xcode 27.3.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;
use shared::types::{AppLogLevel, BuildError, InstalledApp, Num};
use url::Url;

use crate::base::json;

/// The app a scheme builds.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltApp {
    pub path: PathBuf,
    pub bundle_id: String,
    pub executable: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub level: AppLogLevel,
    pub text: String,
}

const MAX_ERRORS: usize = 50;
const MAX_MESSAGE: usize = 2000;
/// The apps of iOS worth opening from the page; the others are its own workings.
const SYSTEM_APPS: [&str; 6] = ["com.apple.Preferences", "com.apple.mobilesafari", "com.apple.mobileslideshow", "com.apple.DocumentsApp", "com.apple.Maps", "com.apple.Health"];
/// where React Native's console goes in the system's log
const JS_CONSOLE: &str = "com.facebook.react.log";
/// what React Native says as it runs the app's code
pub(crate) const CODE_STARTS: &str = "Running \"";

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

/// The first group of `regex` in `text`.
fn first<'a>(regex: &Regex, text: &'a str) -> Option<&'a str> {
    Some(regex.captures(text).ok()??.get(1)?.as_str())
}

fn matches(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

fn cut(text: &str, at: usize) -> String {
    text.chars().take(at).collect()
}

/// The file a line of xcodebuild says it compiles, None for any other line.
pub fn compiled_file(line: &str) -> Option<String> {
    static SWIFT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^SwiftCompile \S+ \S+ Compiling\\ (.+?\.swift)(?: |$)"));
    static C: LazyLock<Regex> = LazyLock::new(|| pattern(r"^CompileC \S+ (.+?\.(?:mm|m|cpp|cc|c)) normal "));
    if let Some(files) = first(&SWIFT, line) {
        return Some(files.split(r",\ ").next()?.replace(r"\ ", " "));
    }
    let file = first(&C, line)?.replace(r"\ ", " ");
    Some(Path::new(&file).file_name()?.to_string_lossy().into_owned())
}

/// The errors of `xcresulttool get build-results`, each once; its lines count from 0. `folders`: the session's, as given
/// and by its real path; `read` gives the text of a source that may be shown.
pub fn build_errors(json: &str, folders: &[PathBuf], read: impl Fn(&Path) -> Option<String>) -> Vec<BuildError> {
    let listed = json::parse(json).unwrap_or_default();
    let mut errors: Vec<BuildError> = Vec::new();
    for error in json::as_array(&listed["errors"]) {
        let message = cut(json::as_string(&error["message"], ""), MAX_MESSAGE);
        let (file, line) = source_of(json::as_string(&error["sourceURL"], "")).unwrap_or_default();
        let code = if line > 0 { read(&file).and_then(|text| text.split('\n').nth(line - 1).map(|code| cut(code.trim(), 300))) } else { None };
        let short = folders.iter().find_map(|folder| file.strip_prefix(folder).ok()).unwrap_or(&file);
        let error = BuildError { file: short.to_string_lossy().into_owned(), line: Num(line as f64), message, code: code.unwrap_or_default() };
        if !errors.iter().any(|each| (&each.file, each.line, &each.message) == (&error.file, error.line, &error.message)) {
            errors.push(error);
            if errors.len() == MAX_ERRORS {
                break;
            }
        }
    }
    errors
}

/// The file a source URL names and its line, 0 when it says none.
fn source_of(source: &str) -> Option<(PathBuf, usize)> {
    let mut url = Url::parse(source).ok().filter(|url| url.scheme() == "file")?;
    let started = url::form_urlencoded::parse(url.fragment().unwrap_or_default().as_bytes())
        .find(|(name, _)| name == "StartingLineNumber")
        .and_then(|(_, value)| value.parse::<usize>().ok());
    url.set_fragment(None);
    Some((url.to_file_path().ok()?, started.map_or(0, |line| line.saturating_add(1))))
}

/// The app a scheme builds, by `xcodebuild -showBuildSettings -json`.
pub fn built_app(json: &str, scheme: &str) -> Option<BuiltApp> {
    let listed = json::parse(json)?;
    let apps: Vec<&Value> = json::as_array(&listed).iter().filter(|each| each["buildSettings"]["PRODUCT_TYPE"] == "com.apple.product-type.application").collect();
    let settings = &apps.iter().find(|each| each["target"] == scheme).or_else(|| apps.first())?["buildSettings"];
    let read = |name: &str| settings[name].as_str().filter(|value| !value.is_empty());
    let (folder, name, bundle_id) = (read("TARGET_BUILD_DIR")?, read("FULL_PRODUCT_NAME")?, read("PRODUCT_BUNDLE_IDENTIFIER")?);
    let executable = read("EXECUTABLE_NAME").unwrap_or_else(|| name.strip_suffix(".app").unwrap_or(name));
    Some(BuiltApp { path: Path::new(folder).join(name), bundle_id: bundle_id.to_owned(), executable: executable.to_owned() })
}

/// The schemes of `xcodebuild -list -json`, of a project or a workspace.
pub fn schemes_of(json: &str) -> Vec<String> {
    let listed = json::parse(json).unwrap_or_default();
    let of = if listed["workspace"].is_null() { &listed["project"] } else { &listed["workspace"] };
    json::as_array(&of["schemes"]).iter().filter_map(Value::as_str).filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

/// The scheme that builds a target: its own, else one named after it ("App (Dev)"), else the project's only one.
pub fn scheme_for<'a>(target: &str, schemes: &'a [String]) -> Option<&'a str> {
    let own = schemes.iter().find(|each| *each == target).or_else(|| schemes.iter().find(|each| each.starts_with(target)));
    own.or_else(|| if schemes.len() == 1 { schemes.first() } else { None }).map(String::as_str)
}

/// What an app prints: a line as it is, or an NSLog without its date and process, which the page shows its own way.
pub fn printed_line(line: &str) -> Option<Said> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+ [^\[]+\[\d+:\d+\] "));
    static LAUNCHED: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[\w.-]+: \d+$"));
    static FATAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bFatal error\b|Terminating app due to uncaught exception"));
    let text = DATE.replace(line.strip_suffix('\r').unwrap_or(line), "");
    if text.trim().is_empty() || matches(&LAUNCHED, &text) {
        return None;
    }
    let level = if matches(&FATAL, &text) { AppLogLevel::Error } else { AppLogLevel::Info };
    Some(Said { level, text: cut(&text, MAX_MESSAGE) })
}

/// What the code's server prints: the app's console (" WARN  text"), or code it cannot read (the true), which the app never
/// says; None for its progress and its banner.
pub fn metro_line(line: &str) -> Option<(Said, bool)> {
    static COLOURS: LazyLock<Regex> = LazyLock::new(|| pattern("\u{1b}\\[[0-9;?]*[A-Za-z]"));
    static SAID: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)^ (LOG|INFO|DEBUG|WARN|ERROR) {2}(.*)$"));
    static BROKEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:iOS |Android )?Bundling failed|^SyntaxError:|^Unable to resolve "));
    let text = COLOURS.replace_all(line, "");
    let text = text.trim_end();
    let said = SAID.captures(text).ok().flatten();
    let words = cut(said.as_ref().and_then(|said| said.get(2)).map_or(text, |words| words.as_str()).trim(), MAX_MESSAGE);
    if matches(&BROKEN, &words) {
        return Some((Said { level: AppLogLevel::Error, text: words }, true));
    }
    let level = match said?.get(1)?.as_str() {
        "WARN" => AppLogLevel::Warn,
        "ERROR" => AppLogLevel::Error,
        _ => AppLogLevel::Info,
    };
    (!words.is_empty()).then_some((Said { level, text: words }, false))
}

/// Whether an entry of the system's log says that an app's JavaScript starts: at its launch, and at each reload.
pub fn starts_code(line: &str) -> bool {
    let entry = json::parse(line).unwrap_or_default();
    entry["subsystem"] == JS_CONSOLE && json::as_string(&entry["eventMessage"], "").starts_with(CODE_STARTS)
}

/// An entry of `log stream --style ndjson`, already narrowed to the app's own code; None for its first lines, which are no
/// JSON.
pub fn system_line(line: &str) -> Option<Said> {
    let entry = json::parse(line)?;
    let text = json::as_string(&entry["eventMessage"], "");
    if text.trim().is_empty() || starts_code(line) {
        return None;
    }
    let level = if entry["messageType"] == "Error" || entry["messageType"] == "Fault" { AppLogLevel::Error } else { AppLogLevel::Info };
    Some(Said { level, text: cut(text.trim(), MAX_MESSAGE) })
}

/// What narrows `log stream` to an app: what its own binaries say, not Apple's; of a JavaScript app, its console and its
/// errors, not its libraries' chatter.
pub fn log_predicate(executable: &str, script: bool) -> String {
    let own = format!(r#"process == "{}" AND senderImagePath CONTAINS ".app/""#, executable.replace(['"', '\\'], ""));
    if !script {
        return own;
    }
    format!(r#"{own} AND ((subsystem == "{JS_CONSOLE}" AND category == "javascript") OR (subsystem != "{JS_CONSOLE}" AND (messageType == error OR messageType == fault)))"#)
}

/// The apps of `simctl listapps` (as JSON): the user's own first, then the few of iOS worth opening.
pub fn installed_apps(json: &str, running: &[String]) -> Vec<InstalledApp> {
    let listed = json::parse(json).unwrap_or_default();
    let apps: Vec<InstalledApp> = json::as_json(&listed)
        .values()
        .map(|app| {
            let read = |name: &str| json::as_string(&app[name], "").to_owned();
            let bundle_id = read("CFBundleIdentifier");
            let name = [read("CFBundleDisplayName"), read("CFBundleName"), bundle_id.clone()].into_iter().find(|name| !name.is_empty()).unwrap_or_default();
            let (version, built) = (read("CFBundleShortVersionString"), read("CFBundleVersion"));
            let version = [version, if built.is_empty() { built } else { format!("({built})") }].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
            InstalledApp { own: app["ApplicationType"] == "User", running: running.contains(&bundle_id), bundle_id, name, version }
        })
        .collect();
    let (mut own, others): (Vec<_>, Vec<_>) = apps.into_iter().partition(|app| app.own);
    own.sort_by_cached_key(|app| app.name.to_lowercase());
    own.extend(SYSTEM_APPS.iter().filter_map(|id| others.iter().find(|app| app.bundle_id == *id).cloned()));
    own
}

/// The apps on screen or behind, by `launchctl list` in the device.
pub fn running_apps(listed: &str) -> Vec<String> {
    static OPEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"UIKitApplication:([\w.-]+)\["));
    OPEN.captures_iter(listed).filter_map(Result::ok).filter_map(|found| Some(found.get(1)?.as_str().to_owned())).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shared::types::Num;

    use super::*;

    fn said(level: AppLogLevel, text: &str) -> Said {
        Said { level, text: text.to_owned() }
    }

    #[test]
    fn names_the_file_being_compiled_and_nothing_for_its_other_lines() {
        assert_eq!(compiled_file(r"SwiftCompile normal arm64 Compiling\ RandoDetail.swift,\ RandoList.swift /tmp/a.swift (in target)").unwrap(), "RandoDetail.swift");
        assert_eq!(compiled_file(r"SwiftCompile normal arm64 Compiling\ Ma\ Liste.swift /tmp/a.swift").unwrap(), "Ma Liste.swift");
        assert_eq!(compiled_file(r"CompileC /b/o.o /src/Pods/RCT\ View.mm normal arm64 objective-c++ com.apple").unwrap(), "RCT View.mm");
        for line in ["", "Ld /b/App normal", "SwiftCompile normal arm64 /tmp/a.swift"] {
            assert_eq!(compiled_file(line), None, "{line}");
        }
    }

    #[test]
    #[cfg_attr(windows, ignore = "Xcode's errors, whose addresses have no drive letter")]
    fn tells_each_error_once_with_its_line_its_code_and_a_path_from_the_folder() {
        let file = Path::new("/work/my randos/Randos/App.swift");
        let error = json!({ "message": "Cannot find 'manquant' in scope", "sourceURL": "file:///work/my%20randos/Randos/App.swift#StartingLineNumber=1&StartingColumnNumber=4" });
        let listed = json!({ "errors": [error, error, { "message": "No profile" }] }).to_string();
        let errors = build_errors(&listed, &[PathBuf::from("/work/my randos")], |asked| (asked == file).then(|| "import SwiftUI\n  Text(manquant)\n".to_owned()));
        assert_eq!(
            errors,
            [
                BuildError { file: "Randos/App.swift".to_owned(), line: Num(2.0), message: "Cannot find 'manquant' in scope".to_owned(), code: "Text(manquant)".to_owned() },
                BuildError { file: String::new(), line: Num(0.0), message: "No profile".to_owned(), code: String::new() },
            ]
        );
        assert!(build_errors("not json", &[], |_| None).is_empty());
    }

    #[test]
    fn finds_the_app_built_and_the_scheme_that_builds_a_target_among_a_hundred_libraries() {
        let settings = |target: &str, kind: &str| json!({ "target": target, "buildSettings": { "PRODUCT_TYPE": kind, "TARGET_BUILD_DIR": "/b", "FULL_PRODUCT_NAME": format!("{target}.app"), "PRODUCT_BUNDLE_IDENTIFIER": format!("com.exemple.{target}"), "EXECUTABLE_NAME": target } });
        let listed = json!([
            settings("Lib", "com.apple.product-type.framework"),
            settings("Autre", "com.apple.product-type.application"),
            settings("Randos", "com.apple.product-type.application")
        ])
        .to_string();
        assert_eq!(
            built_app(&listed, "Randos"),
            Some(BuiltApp { path: PathBuf::from("/b/Randos.app"), bundle_id: "com.exemple.Randos".to_owned(), executable: "Randos".to_owned() })
        );
        assert_eq!(built_app("[]", "Randos"), None);
        assert_eq!(schemes_of(r#"{"workspace":{"schemes":["A","B"]}}"#), ["A", "B"]);
        let schemes = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(scheme_for("Randos", &schemes(&["EXApp", "Randos (Dev)", "Randos"])), Some("Randos"));
        assert_eq!(scheme_for("Randos", &schemes(&["EXApp", "Randos (Dev)"])), Some("Randos (Dev)"));
        assert_eq!(scheme_for("Randos", &schemes(&["Prod"])), Some("Prod"));
        assert_eq!(scheme_for("Randos", &schemes(&["EXApp", "EXCore"])), None);
    }

    #[test]
    fn reads_what_an_app_prints_without_the_date_of_an_nslog_nor_the_line_of_simctl() {
        assert_eq!(printed_line("2026-12-22 14:40:55.567 Randos[98219:117519097] liste affichée\r"), Some(said(AppLogLevel::Info, "liste affichée")));
        assert_eq!(printed_line("Randos/App.swift:15: Fatal error: rando introuvable").unwrap().level, AppLogLevel::Error);
        for line in ["com.exemple.randos: 98219", "  "] {
            assert_eq!(printed_line(line), None, "{line}");
        }
    }

    #[test]
    fn reads_metros_console_and_the_code_it_cannot_read_not_its_progress() {
        assert_eq!(metro_line(" \u{1b}[33mWARN\u{1b}[39m  image absente"), Some((said(AppLogLevel::Warn, "image absente"), false)));
        assert_eq!(metro_line(" ERROR  montee manquante "), Some((said(AppLogLevel::Error, "montee manquante"), false)));
        assert_eq!(metro_line("iOS Bundling failed 41ms index.js"), Some((said(AppLogLevel::Error, "iOS Bundling failed 41ms index.js"), true)));
        for line in ["iOS Bundled 812ms index.js (620 modules)", "Starting Metro Bundler", " LOG  "] {
            assert_eq!(metro_line(line), None, "{line}");
        }
    }

    #[test]
    fn reads_the_systems_log_and_knows_when_the_code_of_an_app_starts() {
        assert_eq!(system_line(r#"{"eventMessage":"rando absente","messageType":"Error","subsystem":"com.exemple"}"#), Some(said(AppLogLevel::Error, "rando absente")));
        assert_eq!(system_line(r#"{"eventMessage":"prête","messageType":"Default"}"#).unwrap().level, AppLogLevel::Info);
        assert_eq!(system_line(r#"{"eventMessage":"Running \"main\" with {}","subsystem":"com.facebook.react.log"}"#), None);
        assert_eq!(system_line(r#"Filtering the log data using "process == x""#), None);
        assert!(starts_code(r#"{"eventMessage":"Running \"main\" with {}","subsystem":"com.facebook.react.log"}"#));
        assert!(!starts_code(r#"{"eventMessage":"Running \"main\" with {}","subsystem":"com.exemple"}"#));
        for line in [r#"{"eventMessage":"prête","subsystem":"com.facebook.react.log"}"#, "Filtering the log data", ""] {
            assert!(!starts_code(line), "{line}");
        }
    }

    #[test]
    fn never_lets_the_name_of_a_program_out_of_its_quotes() {
        assert!(log_predicate(r#"A" OR process != "B"#, false).starts_with(r#"process == "A OR process != B" AND "#));
        assert!(log_predicate("A", true).contains(r#"category == "javascript""#));
    }

    #[test]
    fn lists_the_users_apps_first_then_a_few_of_ios_those_open_told() {
        let app = |id: &str, kind: &str, name: &str| json!({ "CFBundleIdentifier": id, "ApplicationType": kind, "CFBundleDisplayName": name, "CFBundleShortVersionString": "1.4", "CFBundleVersion": "52" });
        let listed =
            json!({ "a": app("com.apple.Maps", "System", "Plans"), "b": app("com.apple.Hidden", "System", ""), "c": app("com.exemple.randos", "User", "Randos") }).to_string();
        let open = running_apps("123\t0\tUIKitApplication:com.exemple.randos[c1d2][rb-legacy]\n-\t0\tcom.apple.other");
        let row = |bundle_id: &str, name: &str, own, running| InstalledApp { bundle_id: bundle_id.to_owned(), name: name.to_owned(), version: "1.4 (52)".to_owned(), own, running };
        assert_eq!(installed_apps(&listed, &open), [row("com.exemple.randos", "Randos", true, true), row("com.apple.Maps", "Plans", false, false)]);
    }
}
