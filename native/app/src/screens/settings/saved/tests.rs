//! The scripts of the repositories in a window, with real clicks and keys, and what the server is told.

use rune::{Cx, El, Key};
use serde_json::{Value, json};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::super::programs::tests::{Desk, page};
use crate::Snowkite;

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| page(app, || super::add_button(app).into_iter().chain([super::scripts(app, cx)]).collect());
    crate::frame(page, app, cx)
}

const API: &str = "/Users/me/code/acme-api";
const WEB: &str = "/Users/me/code/acme-web";

fn scripts(kept: Value, repos: &[&str]) -> Desk {
    let sessions: Vec<Value> = repos
        .iter()
        .enumerate()
        .map(|(at, repo)| json!({ "id": format!("s{at}"), "name": "Ada", "state": "wait", "cwd": repo, "createdAt": 1, "repo": { "root": repo, "main": repo, "branch": "main" } }))
        .collect();
    Desk::new(view, SettingsSection::Worktrees, json!({ "projectScripts": kept }), json!({ "sessions": sessions }))
}

#[test]
fn a_repository_of_the_list_has_its_two_scripts() {
    let mut desk = scripts(json!({}), &[WEB, API]);
    let words = &t().settings.prefs.rows.project_scripts;
    desk.tabs_to(words.add);
    desk.key(Key::Enter);
    for name in ["~/code/acme-api", "~/code/acme-web", words.elsewhere] {
        assert!(desk.says(name), "{name}");
    }
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "", "archive": "" } } }));
    assert!(desk.nodes().iter().any(|node| node["name"] == "acme-api" && node["role"] == "region"));
    desk.tabs_to(words.setup);
    desk.types("npm ci");
    desk.tabs_to(words.archive);
    desk.types("docker compose down");
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "npm ci", "archive": "docker compose down" } } }));
    desk.tabs_to(words.commands);
    desk.types("dev: make dev");
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "npm ci", "archive": "docker compose down", "commands": "dev: make dev" } } }));
    desk.click("scripts-add-trigger");
    assert!(!desk.shows(&format!("scripts-add-{API}")) && desk.shows(&format!("scripts-add-{WEB}")), "no longer offered");
    desk.key(Key::Escape);
    desk.tabs_to(&(words.remove)("acme-api"));
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), Value::Null, "asked first");
    desk.click("sure-yes");
    assert_eq!(desk.saved(), json!({ "projectScripts": {} }));
}

#[test]
fn a_typed_path_is_added_and_a_relative_one_refused() {
    let mut desk = scripts(json!({}), &[API]);
    let words = &t().settings.prefs.rows.project_scripts;
    desk.click("scripts-add-trigger");
    desk.click("scripts-add-other");
    // the field has the keyboard
    desk.types("code/x");
    desk.key(Key::Enter);
    assert!(desk.says(words.invalid));
    desk.click("scripts-add-typed");
    assert_eq!(desk.saved(), Value::Null);
    desk.click("scripts-other");
    desk.key(Key::End);
    for _ in 0..6 {
        desk.key(Key::Backspace);
    }
    desk.types("/srv/acme/ ");
    assert!(!desk.says(words.invalid));
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), json!({ "projectScripts": { "/srv/acme": { "setup": "", "archive": "" } } }));
    assert!(desk.shows("scripts-add-trigger"), "the list is back");
}

#[test]
fn with_no_repository_seen_the_path_is_typed_and_not_twice() {
    let mut desk = scripts(json!({ API: { "setup": "x", "archive": "" } }), &[]);
    assert!(!desk.shows("scripts-add-trigger") && !desk.shows("scripts-other"));
    desk.click("scripts-add");
    desk.types(API);
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), Value::Null, "it is there already");
    assert!(desk.says(API));
}

#[test]
fn a_repository_added_goes_after_the_others() {
    let mut desk = scripts(json!({ WEB: { "setup": "", "archive": "" } }), &[API]);
    desk.click("scripts-add-trigger");
    desk.click(&format!("scripts-add-{API}"));
    let shown: Vec<String> = desk.names("region").into_iter().filter(|name| name.starts_with("acme")).collect();
    assert_eq!(shown, ["acme-web", "acme-api"]);
}
#[test]
fn the_fiftieth_repository_is_the_last() {
    let all: serde_json::Map<String, Value> = (0..50).map(|at| (format!("/srv/p{at:02}"), json!({ "setup": "", "archive": "" }))).collect();
    let desk = scripts(json!(all), &[API]);
    assert!(!desk.shows("scripts-add-trigger") && !desk.shows("scripts-other"));
}

#[test]
fn a_project_says_what_its_sessions_start_on_and_shares_it() {
    let mut desk = scripts(json!({ API: { "setup": "", "archive": "" } }), &[API]);
    assert!(!desk.shows(&format!("scripts-mode-{API}-trigger")), "folded");
    desk.click(&format!("scripts-fold-{API}"));
    desk.click(&format!("scripts-mode-{API}-trigger"));
    desk.click(&format!("scripts-mode-{API}-option-plan"));
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "", "archive": "", "permissionMode": "plan" } } }));
    desk.click(&format!("scripts-branch-{API}-trigger"));
    desk.click(&format!("scripts-branch-{API}-option-on"));
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "", "archive": "", "permissionMode": "plan", "isolate": true } } }));
    desk.click(&format!("scripts-mode-{API}-trigger"));
    desk.click(&format!("scripts-mode-{API}-option-"));
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "", "archive": "", "isolate": true } } }));
    desk.click(&format!("scripts-share-{API}"));
}

#[test]
fn a_project_has_its_check_and_how_long_it_may_take_beside_its_scripts() {
    let mut desk = scripts(json!({ API: { "setup": "npm ci", "archive": "" }, WEB: { "setup": "", "archive": "", "check": "make test", "checkMinutes": 5 } }), &[]);
    let words = &t().settings.prefs.rows.project_scripts;
    desk.click(&format!("scripts-fold-{API}"));
    assert!(desk.says(words.check_hint));
    desk.tabs_to(words.check);
    desk.types("npm test");
    let web = json!({ "setup": "", "archive": "", "check": "make test", "checkMinutes": 5 });
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: { "setup": "npm ci", "archive": "", "check": "npm test" }, WEB: web } }));
    desk.tabs_to(words.check_minutes);
    desk.key(Key::Up);
    let api = json!({ "setup": "npm ci", "archive": "", "check": "npm test", "checkMinutes": 21 });
    assert_eq!(desk.saved(), json!({ "projectScripts": { API: api, WEB: web } }), "from the usual twenty, the other project as it was");
}
