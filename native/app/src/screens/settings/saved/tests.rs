//! The saved prompts and the scripts in a window, with real clicks and keys, and what the server is told.

use rune::{Cx, El, Key};
use serde_json::{Value, json};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::super::programs::tests::{Desk, page, settings};
use crate::Snowkite;

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| page(app, || vec![super::prompts(app, cx), super::scripts(app, cx)]);
    crate::frame(page, app, cx)
}

fn prompt(id: &str, name: &str, text: &str) -> Value {
    json!({ "id": id, "name": name, "text": text })
}

fn prompts(all: Value) -> Desk {
    Desk::new(view, SettingsSection::Snippets, json!({ "snippets": all }), json!({}))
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
fn a_prompt_is_added_named_and_written_from_the_keyboard() {
    let mut desk = prompts(json!([]));
    let words = &t().settings.prefs.rows.snippets;
    desk.tabs_to(words.add);
    desk.key(Key::Enter);
    // the name has the keyboard
    desk.types("qa");
    desk.tabs_to(words.text);
    desk.types("!npm test");
    let saved = desk.saved();
    let id = saved["snippets"][0]["id"].as_str().expect("an id").to_owned();
    assert!(id.len() >= 4 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()), "{id}");
    assert_eq!(saved, json!({ "snippets": [prompt(&id, "qa", "!npm test")] }));
}

#[test]
fn a_prompt_is_changed_and_another_removed() {
    let mut desk = prompts(json!([prompt("aaaa", "review", "Look"), prompt("bbbb", "ship", "Go")]));
    let words = &t().settings.prefs.rows.snippets;
    desk.click("snippet-name-bbbb");
    desk.key(Key::End);
    desk.types("ped");
    assert_eq!(desk.saved(), json!({ "snippets": [prompt("aaaa", "review", "Look"), prompt("bbbb", "shipped", "Go")] }));
    desk.tabs_to(&(words.remove)("review"));
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), json!({ "snippets": [prompt("bbbb", "shipped", "Go")] }));
    assert!(!desk.shows("snippet-name-aaaa"));
}

#[test]
fn a_name_is_kept_to_its_length() {
    let mut desk = prompts(json!([prompt("aaaa", &"n".repeat(40), "Look")]));
    desk.click("snippet-name-aaaa");
    desk.key(Key::End);
    desk.types("x");
    assert_eq!(desk.saved(), Value::Null, "nothing changed");
}

#[test]
fn the_fiftieth_prompt_is_the_last() {
    let all: Vec<Value> = (0..49).map(|at| prompt(&format!("id{at:02}"), "one", "text")).collect();
    let mut desk = prompts(json!(all));
    desk.tabs_to(t().settings.prefs.rows.snippets.add);
    desk.key(Key::Enter);
    assert_eq!(desk.saved()["snippets"].as_array().map(Vec::len), Some(50));
    assert!(desk.says(t().settings.prefs.rows.snippets.full));
    desk.click("snippets-add");
    assert_eq!(desk.saved(), Value::Null);
}

#[test]
fn a_prompt_changed_elsewhere_is_shown_as_it_is() {
    let mut desk = prompts(json!([prompt("aaaa", "review", "Look")]));
    desk.hears(json!({ "t": "preferences", "preferences": settings(json!({ "snippets": [prompt("aaaa", "reread", "Look")] })) }));
    assert!(desk.says("reread"));
}

#[test]
fn a_prompt_written_while_the_server_is_away_is_sent_when_it_is_back() {
    let kept = json!([prompt("aaaa", "review", "Look")]);
    let mut desk = prompts(kept.clone());
    desk.goes();
    desk.click("snippet-text-aaaa");
    desk.key(Key::End);
    desk.types("!");
    assert_eq!(desk.saved(), Value::Null);
    desk.comes_back(json!({ "snippets": kept }));
    assert!(desk.says("Look!"));
    // the settings are tried again after a moment
    let sent = (0..10).find_map(|_| Some(desk.saved()).filter(|saved| !saved.is_null()));
    assert_eq!(sent, Some(json!({ "snippets": [prompt("aaaa", "review", "Look!")] })));
}

#[test]
fn a_repository_of_the_list_has_its_two_scripts() {
    let mut desk = scripts(json!({}), &[WEB, API]);
    let words = &t().settings.prefs.rows.project_scripts;
    desk.tabs_to(words.add);
    desk.key(Key::Enter);
    for name in ["~/code/acme-api", "~/code/acme-web", words.other] {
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
    assert!(!desk.shows(&format!("scripts-add-option-{API}")), "no longer offered");
    desk.key(Key::Escape);
    desk.tabs_to(&(words.remove)("acme-api"));
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), json!({ "projectScripts": {} }));
}

#[test]
fn a_typed_path_is_added_and_a_relative_one_refused() {
    let mut desk = scripts(json!({}), &[API]);
    let words = &t().settings.prefs.rows.project_scripts;
    desk.click("scripts-add-trigger");
    desk.click("scripts-add-option-other");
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
    assert!(!desk.shows("scripts-add-trigger"));
    desk.click("scripts-other");
    desk.types(API);
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), Value::Null, "it is there already");
    assert!(desk.says(API));
}

#[test]
fn a_repository_added_goes_after_the_others() {
    let mut desk = scripts(json!({ WEB: { "setup": "", "archive": "" } }), &[API]);
    desk.click("scripts-add-trigger");
    desk.click(&format!("scripts-add-option-{API}"));
    let shown: Vec<String> = desk.names("region").into_iter().filter(|name| name.starts_with("acme")).collect();
    assert_eq!(shown, ["acme-web", "acme-api"]);
}
#[test]
fn the_fiftieth_repository_is_the_last() {
    let all: serde_json::Map<String, Value> = (0..50).map(|at| (format!("/srv/p{at:02}"), json!({ "setup": "", "archive": "" }))).collect();
    let desk = scripts(json!(all), &[API]);
    assert!(!desk.shows("scripts-add-trigger") && !desk.shows("scripts-other"));
}
