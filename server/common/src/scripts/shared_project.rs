//! `snowkite.json` at the root of a repository: what a team shares of its project's settings. Someone else may have written
//! it: its scripts run only in a repository the user trusts (files/guard/trust.rs), and it never raises what a session may
//! do without asking.

use std::io;
use std::path::Path;

use serde_json::{Value, json};
use shared::accounts::providers::is_worker_cli;
use shared::lists::app_preferences::project_settings;
use shared::types::{PermissionMode, ProjectScripts};

use crate::base::json::{self, as_json};
use crate::base::stored_file::write_whole;
use crate::files::guard::read_regular;

pub const PROJECT_FILE: &str = "snowkite.json";

/// The keys of the file, beside those of the settings.
const NAMES: [(&str, &str); 6] =
    [("agent", "provider"), ("model", "model"), ("permissions", "permissionMode"), ("worktree", "isolate"), ("check", "check"), ("checkMinutes", "checkMinutes")];

/// The commands of the file: a table by name, as the settings hold them, one a line.
fn commands(raw: &Value) -> Value {
    let lines: Vec<String> = as_json(raw).iter().filter_map(|(name, command)| Some(format!("{name}: {}", command.as_str()?.lines().next()?))).collect();
    json!(lines.join("\n"))
}

pub fn read_shared(root: &Path) -> Option<ProjectScripts> {
    let raw = json::parse(&read_regular(&root.join(PROJECT_FILE))?).filter(Value::is_object)?;
    let mut settings = json!({ "setup": raw["setup"], "archive": raw["archive"], "commands": commands(&raw["commands"]) });
    for (written, kept) in NAMES {
        settings[kept] = raw[written].clone();
    }
    Some(project_settings(&settings))
}

/// Writes the user's settings of a project in its file, what else it holds kept.
pub fn write_shared(root: &Path, own: &ProjectScripts) -> io::Result<()> {
    let file = root.join(PROJECT_FILE);
    let there = read_regular(&file);
    let mut raw = match there.as_deref().map(json::parse) {
        Some(Some(raw)) if raw.is_object() => raw,
        None => json!({}),
        Some(_) => return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{PROJECT_FILE} is not JSON"))),
    };
    let settings = serde_json::to_value(own).unwrap_or_default();
    for (written, kept) in NAMES.into_iter().chain([("setup", "setup"), ("archive", "archive")]) {
        let value = &settings[kept];
        if value.is_null() || value == "" {
            continue;
        }
        raw[written] = value.clone();
    }
    // the minutes there were given for the command this one takes the place of
    if let Some(file) = raw.as_object_mut().filter(|_| own.check.is_some() && own.check_minutes.is_none()) {
        file.shift_remove("checkMinutes");
    }
    for line in own.commands.as_deref().unwrap_or_default().lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (name, command) = line.split_once(": ").unwrap_or((line, line));
        raw["commands"][name.trim()] = json!(command.trim());
    }
    write_whole(&file, &format!("{}\n", json::stringify_pretty(&raw)))
}

fn rank(mode: &PermissionMode) -> Option<u8> {
    match mode {
        PermissionMode::Plan => Some(0),
        PermissionMode::Manual => Some(1),
        PermissionMode::AcceptEdits => Some(2),
        PermissionMode::Auto => Some(3),
        PermissionMode::Other(_) => None,
    }
}

/// The settings of a project: the user's own, then the shared ones. `usual`: the mode of the user's sessions, which the file
/// may lower and never raise.
pub fn merged(own: Option<&ProjectScripts>, shared: Option<ProjectScripts>, usual: &PermissionMode) -> ProjectScripts {
    let own = own.cloned().unwrap_or_default();
    let shared = shared.unwrap_or_default();
    let said = |own: String, shared: String| if own.trim().is_empty() { shared } else { own };
    let provider = own.provider.clone().or(shared.provider.clone());
    // a model is one of an agent's: the file's goes with the file's agent
    let same = own.provider.is_none() || own.provider == shared.provider;
    // the minutes of the file are those of its own command
    let own_check = own.check.filter(|check| !check.trim().is_empty());
    let check_minutes = own.check_minutes.or(shared.check_minutes.filter(|_| own_check.is_none()));
    ProjectScripts {
        setup: said(own.setup, shared.setup),
        archive: said(own.archive, shared.archive),
        commands: Some([own.commands, shared.commands].into_iter().flatten().collect::<Vec<_>>().join("\n")).filter(|lines| !lines.trim().is_empty()),
        check: own_check.or(shared.check),
        check_minutes,
        provider: provider.filter(|provider| provider == "claude" || is_worker_cli(provider)),
        model: own.model.or(shared.model.filter(|_| same)),
        permission_mode: own.permission_mode.or(shared.permission_mode.filter(|mode| rank(mode) <= rank(usual))),
        isolate: own.isolate.or(shared.isolate),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use shared::types::Num;

    use super::*;

    const FILE: &str = r#"{
        "agent": "codex", "model": "gpt-6", "permissions": "auto", "worktree": true, "setup": "npm ci", "extra": { "kept": 1 },
        "commands": { "dev": "npm run dev", "bad": 3 }
    }"#;

    fn root(text: &str) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(PROJECT_FILE), text).unwrap();
        root
    }

    #[test]
    fn reads_what_a_team_shares() {
        let read = read_shared(root(FILE).path()).unwrap();
        assert_eq!((read.provider.as_deref(), read.model.as_deref(), read.isolate), (Some("codex"), Some("gpt-6"), Some(true)));
        assert_eq!((read.setup.as_str(), read.commands.as_deref()), ("npm ci", Some("dev: npm run dev")));
        assert_eq!(read_shared(root("not json").path()), None);
        assert_eq!(read_shared(root(r#"{ "agent": "--help", "model": 3, "permissions": "bypassPermissions" }"#).path()), Some(ProjectScripts::default()));
    }

    #[test]
    fn never_raises_what_a_session_does_without_asking() {
        let mode = |own: Option<PermissionMode>, usual| {
            let own = ProjectScripts { permission_mode: own, ..ProjectScripts::default() };
            merged(Some(&own), read_shared(root(FILE).path()), &usual).permission_mode
        };
        assert_eq!(mode(None, PermissionMode::Manual), None);
        assert_eq!(mode(None, PermissionMode::Auto), Some(PermissionMode::Auto));
        assert_eq!(mode(Some(PermissionMode::Auto), PermissionMode::Manual), Some(PermissionMode::Auto), "the user's own word");
    }

    #[test]
    fn puts_the_users_own_first() {
        let own =
            ProjectScripts { setup: " ".into(), archive: "make clean".into(), provider: Some("claude".into()), commands: Some("test: make".into()), ..ProjectScripts::default() };
        let read = merged(Some(&own), read_shared(root(FILE).path()), &PermissionMode::Auto);
        assert_eq!((read.setup.as_str(), read.archive.as_str(), read.commands.as_deref()), ("npm ci", "make clean", Some("test: make\ndev: npm run dev")));
        assert_eq!((read.provider.as_deref(), read.model), (Some("claude"), None), "the file's model is of another agent");
    }

    /// the file's minutes were measured on the file's command: they never go with the user's own
    #[test]
    fn takes_the_minutes_of_the_check_they_were_given_for() {
        let shared = root(r#"{ "check": "make check", "checkMinutes": 45 }"#);
        let check = |own: ProjectScripts| {
            let read = merged(Some(&own), read_shared(shared.path()), &PermissionMode::Auto);
            (read.check.unwrap_or_default(), read.check_minutes.map(|minutes| minutes.0))
        };
        let own = |check: Option<&str>, minutes: Option<f64>| ProjectScripts { check: check.map(str::to_owned), check_minutes: minutes.map(Num), ..ProjectScripts::default() };
        assert_eq!(check(own(None, None)), ("make check".to_owned(), Some(45.0)));
        assert_eq!(check(own(Some(" "), Some(5.0))), ("make check".to_owned(), Some(5.0)));
        assert_eq!(check(own(Some("npm test"), None)), ("npm test".to_owned(), None));
        assert_eq!(check(own(Some("npm test"), Some(5.0))), ("npm test".to_owned(), Some(5.0)));
        assert_eq!(read_shared(root(r#"{ "check": 3, "checkMinutes": 0 }"#).path()), Some(ProjectScripts::default()));
    }

    #[test]
    fn writes_the_check_and_never_leaves_the_minutes_of_another_one() {
        let shared = root(r#"{ "check": "make check", "checkMinutes": 45, "setup": "npm ci" }"#);
        let after = |own: ProjectScripts| {
            write_shared(shared.path(), &own).unwrap();
            serde_json::from_str::<Value>(&fs::read_to_string(shared.path().join(PROJECT_FILE)).unwrap()).unwrap()
        };
        assert_eq!(after(ProjectScripts::default()), json!({ "check": "make check", "checkMinutes": 45, "setup": "npm ci" }));
        assert_eq!(after(ProjectScripts { check: Some("npm test".into()), ..ProjectScripts::default() }), json!({ "check": "npm test", "setup": "npm ci" }));
        let own = ProjectScripts { check: Some("npm test".into()), check_minutes: Some(Num(5.0)), ..ProjectScripts::default() };
        assert_eq!(after(own), json!({ "check": "npm test", "setup": "npm ci", "checkMinutes": 5 }));
    }

    #[test]
    fn writes_the_settings_and_keeps_the_rest_of_the_file() {
        let root = root(FILE);
        let own = ProjectScripts { archive: "make clean".into(), isolate: Some(false), commands: Some("dev: vite\ntest: make test".into()), ..ProjectScripts::default() };
        write_shared(root.path(), &own).unwrap();
        let written: Value = serde_json::from_str(&fs::read_to_string(root.path().join(PROJECT_FILE)).unwrap()).unwrap();
        assert_eq!((&written["extra"]["kept"], &written["agent"], &written["worktree"]), (&json!(1), &json!("codex"), &json!(false)));
        assert_eq!((&written["archive"], &written["commands"]["dev"], &written["commands"]["test"]), (&json!("make clean"), &json!("vite"), &json!("make test")));
        let broken = self::root("{ broken");
        assert!(write_shared(broken.path(), &own).is_err());
        assert_eq!(fs::read_to_string(broken.path().join(PROJECT_FILE)).unwrap(), "{ broken", "a file being written by hand is left alone");
    }
}
