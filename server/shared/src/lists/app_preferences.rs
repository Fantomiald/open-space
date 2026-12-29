//! The app's own settings (shared/app-preferences.ts): what is valid in untrusted JSON, and what the user is told of.

use serde_json::Value;

use super::js;
use super::paths::is_full_path;
use crate::types::{AttentionKind, Banner, BannerPlace, GitModel, Num, PartialPreferences, ProjectScripts, Record, SendKey, Snippet, ThreadSize, ThreadWidth};

pub const DEFAULT_BRANCH_PREFIX: &str = "os/";
/// Days without activity after which a finished worktree goes (0: never).
const CLEAN_WORKTREES_DAYS: [f64; 4] = [0.0, 7.0, 14.0, 30.0];
const MAX_BRANCH_PREFIX: usize = 40;
const MAX_FOLDER: usize = 1000;
const MAX_SCRIPT: usize = 2000;
const MAX_PROJECT_SCRIPTS: usize = 50;
const MAX_SNIPPETS: usize = 50;
const MAX_SNIPPET_NAME: usize = 40;
const MAX_SNIPPET_TEXT: usize = 8000;

/// A prefix git takes in a branch name: words joined by "/", "-", "_" or ".", never "..", ".lock" nor a leading "-".
pub fn is_branch_prefix(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let body = prefix.strip_suffix(['/', '-']).unwrap_or(prefix);
    let mut parts = body.split(['.', '/']);
    prefix.len() <= MAX_BRANCH_PREFIX
        && body.starts_with(word)
        && parts.all(|part| !part.is_empty() && part.chars().all(|c| word(c) || c == '-'))
        && !prefix.split('/').any(|part| part.starts_with('-') || part.to_ascii_lowercase().ends_with(".lock"))
}

/// '' or a full path that is a folder of its own: never a disk's root nor the home folder, which would open them whole
/// to the sessions.
pub fn is_worktrees_folder(folder: &str) -> bool {
    let typed = js::trim(folder);
    if typed.is_empty() {
        return true;
    }
    let parts: Vec<&str> = typed.split(['\\', '/']).filter(|part| !part.is_empty()).collect();
    js::len(typed) <= MAX_FOLDER && is_full_path(typed) && !parts.contains(&"..") && !parts.contains(&".") && parts.len() >= 2
}

/// A string without its NULs, cut; anything else is empty.
fn text(value: &Value, max: usize) -> String {
    js::head(&value.as_str().unwrap_or_default().replace('\0', ""), max)
}

fn project_scripts(raw: &Value) -> Option<Record<ProjectScripts>> {
    let kept = raw.as_object()?.iter().filter(|(root, scripts)| scripts.is_object() && is_full_path(root) && js::len(root) <= MAX_FOLDER);
    Some(
        kept.take(MAX_PROJECT_SCRIPTS)
            .map(|(root, scripts)| {
                (
                    root.clone(),
                    ProjectScripts {
                        setup: text(&scripts["setup"], MAX_SCRIPT),
                        archive: text(&scripts["archive"], MAX_SCRIPT),
                        commands: Some(text(&scripts["commands"], MAX_SCRIPT)).filter(|commands| !commands.is_empty()),
                    },
                )
            })
            .collect(),
    )
}

fn snippets(raw: &Value) -> Option<Vec<Snippet>> {
    let mut kept: Vec<Snippet> = Vec::new();
    for each in raw.as_array()? {
        let id = each["id"].as_str().filter(|id| (4..=24).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
        let Some(id) = id.filter(|id| !kept.iter().any(|other| other.id == *id)) else { continue };
        kept.push(Snippet { id: id.to_owned(), name: text(&each["name"], MAX_SNIPPET_NAME), text: text(&each["text"], MAX_SNIPPET_TEXT) });
    }
    kept.truncate(MAX_SNIPPETS);
    Some(kept)
}

fn word<W: for<'a> From<&'a str> + PartialEq>(raw: &Value, known: &[W]) -> Option<W> {
    Some(W::from(raw.as_str()?)).filter(|word| known.contains(word))
}

/// What is valid of the app's settings in `raw`, set in `found`; the rest left out.
pub fn parse_app_preferences(raw: &Value, found: &mut PartialPreferences) {
    let flag = |key: &str| raw[key].as_bool();
    found.notify_asks = flag("notifyAsks");
    found.notify_done = flag("notifyDone");
    found.notify_errors = flag("notifyErrors");
    found.keep_awake = flag("keepAwake");
    found.lid_awake = flag("lidAwake");
    found.confirm_quit = flag("confirmQuit");
    found.auto_update = flag("autoUpdate");
    found.git_draft = flag("gitDraft");
    found.clean_caches = flag("cleanCaches");
    found.caches_freed = raw["cachesFreed"].as_f64().filter(|bytes| *bytes >= 0.0).map(Num);
    found.send_key = word(&raw["sendKey"], &[SendKey::Enter, SendKey::Mod]);
    found.thread_size = word(&raw["threadSize"], &[ThreadSize::Small, ThreadSize::Medium, ThreadSize::Large, ThreadSize::Larger]);
    found.thread_width = word(&raw["threadWidth"], &[ThreadWidth::Narrow, ThreadWidth::Medium, ThreadWidth::Full]);
    found.banner = word(&raw["banner"], &[Banner::Aquarium, Banner::Train, Banner::Kite]);
    found.banner_place = word(&raw["bannerPlace"], &[BannerPlace::Bottom, BannerPlace::Top]);
    found.git_model = word(&raw["gitModel"], &[GitModel::Haiku, GitModel::Sonnet, GitModel::Opus]);
    found.clean_worktrees_days = raw["cleanWorktreesDays"].as_f64().filter(|days| CLEAN_WORKTREES_DAYS.contains(days)).map(Num);
    found.branch_prefix = raw["branchPrefix"].as_str().filter(|prefix| is_branch_prefix(prefix)).map(str::to_owned);
    found.worktrees_folder = raw["worktreesFolder"].as_str().filter(|folder| is_worktrees_folder(folder)).map(|folder| js::trim(folder).to_owned());
    found.project_scripts = project_scripts(&raw["projectScripts"]);
    found.snippets = snippets(&raw["snippets"]);
}

/// Whether the user wants to hear of an event of a session.
pub fn wants_news(kind: AttentionKind, asks: bool, done: bool, errors: bool) -> bool {
    match kind {
        AttentionKind::Error => errors,
        AttentionKind::Finished => done,
        _ => asks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn parsed(raw: Value) -> Value {
        let mut found = PartialPreferences::default();
        parse_app_preferences(&raw, &mut found);
        serde_json::to_value(found).unwrap()
    }

    #[test]
    fn keeps_what_is_valid_and_leaves_the_rest_out() {
        let raw = json!({ "keepAwake": false, "sendKey": "mod", "threadSize": "huge", "cleanWorktreesDays": 14, "gitModel": "gpt", "branchPrefix": "-x", "notifyDone": "no" });
        assert_eq!(parsed(raw), json!({ "keepAwake": false, "sendKey": "mod", "cleanWorktreesDays": 14 }));
        assert_eq!(parsed(json!({ "cleanWorktreesDays": 0 })), json!({ "cleanWorktreesDays": 0 }));
    }

    #[test]
    fn takes_a_prefix_git_accepts() {
        for prefix in ["", "os/", "feat/", "jul-", "team/web/", "v1.2/"] {
            assert!(is_branch_prefix(prefix), "{prefix}");
        }
        let long = "x".repeat(41);
        for prefix in ["-x", "/x", "a//b", "a..b", "a b", "x.lock/", "a/-b", "é/", "@{", long.as_str()] {
            assert!(!is_branch_prefix(prefix), "{prefix}");
        }
    }

    #[test]
    fn refuses_a_worktrees_folder_that_would_open_a_whole_disk_or_a_relative_path() {
        for folder in ["", "~/worktrees", "/Users/me/worktrees", r"C:\Users\me\worktrees"] {
            assert!(is_worktrees_folder(folder), "{folder}");
        }
        for folder in ["/", "~", "/Users", "worktrees", "~/a/../..", "/a/./b"] {
            assert!(!is_worktrees_folder(folder), "{folder}");
        }
    }

    #[test]
    fn keeps_scripts_by_full_path_and_prompts_by_id_once_each() {
        let scripts = json!({ "projectScripts": { "/code/a": { "setup": "npm ci" }, "relative": { "setup": "x" }, "/code/b": "x" } });
        assert_eq!(parsed(scripts), json!({ "projectScripts": { "/code/a": { "setup": "npm ci", "archive": "" } } }));
        let snippets =
            json!({ "snippets": [{ "id": "abcd", "name": "qa", "text": "!npm test" }, { "id": "abcd", "name": "again", "text": "" }, { "id": "../x", "name": "x", "text": "x" }] });
        assert_eq!(parsed(snippets), json!({ "snippets": [{ "id": "abcd", "name": "qa", "text": "!npm test" }] }));
    }

    #[test]
    fn tells_only_the_news_the_user_wants() {
        let told = [AttentionKind::Permission, AttentionKind::Question, AttentionKind::Finished, AttentionKind::Error].map(|kind| wants_news(kind, true, false, true));
        assert_eq!(told, [true, true, false, true]);
    }
}
