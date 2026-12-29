//! The settings of the app (shared/app-preferences.ts): what is told, what sends a message, the branches and worktrees,
//! the saved prompts and the scripts of a repository.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use super::js;
use super::paths::is_full_path;
use crate::protocol::{Banner, BannerPlace, GitModel, Preferences, ProjectScripts, SendKey, Snippet, ThreadSize, ThreadWidth};

/// Days without activity after which a finished worktree goes (0: never).
pub const CLEAN_WORKTREES_DAYS: [u64; 4] = [0, 7, 14, 30];
pub const DEFAULT_BRANCH_PREFIX: &str = "os/";
pub const MAX_BRANCH_PREFIX: usize = 40;
const MAX_FOLDER: usize = 1000;
pub const MAX_SCRIPT: usize = 2000;
pub const MAX_PROJECT_SCRIPTS: usize = 50;
pub const MAX_SNIPPETS: usize = 50;
pub const MAX_SNIPPET_NAME: usize = 40;
pub const MAX_SNIPPET_TEXT: usize = 8000;

shape!(fn like_a_prefix = r"^[A-Za-z0-9_][A-Za-z0-9_-]*(?:[./][A-Za-z0-9_-]+)*[/-]?$");
shape!(fn like_a_snippet_id = r"^[a-z0-9]{4,24}$");

/// The settings of the app, each with what main starts it with when the file says nothing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPreferences {
    pub notify_asks: bool,
    pub notify_done: bool,
    pub notify_errors: bool,
    pub keep_awake: bool,
    pub lid_awake: bool,
    pub confirm_quit: bool,
    pub auto_update: bool,
    pub send_key: SendKey,
    pub thread_size: ThreadSize,
    pub thread_width: ThreadWidth,
    pub banner: Banner,
    pub banner_place: BannerPlace,
    pub git_model: GitModel,
    pub git_draft: bool,
    pub branch_prefix: String,
    pub worktrees_folder: String,
    pub clean_worktrees_days: u64,
    pub clean_caches: bool,
    pub project_scripts: BTreeMap<String, ProjectScripts>,
    pub snippets: Vec<Snippet>,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            notify_asks: true,
            notify_done: true,
            notify_errors: true,
            keep_awake: true,
            lid_awake: false,
            confirm_quit: true,
            auto_update: true,
            send_key: SendKey::Enter,
            thread_size: ThreadSize::Medium,
            thread_width: ThreadWidth::Full,
            banner: Banner::Aquarium,
            banner_place: BannerPlace::Bottom,
            git_model: GitModel::Haiku,
            git_draft: false,
            branch_prefix: DEFAULT_BRANCH_PREFIX.to_owned(),
            worktrees_folder: String::new(),
            clean_worktrees_days: 7,
            clean_caches: true,
            project_scripts: BTreeMap::new(),
            snippets: Vec::new(),
        }
    }
}

impl AppPreferences {
    /// What the server said, the defaults of main for the rest.
    pub fn of(said: &Preferences) -> Self {
        let start = Self::default();
        Self {
            notify_asks: said.notify_asks.unwrap_or(start.notify_asks),
            notify_done: said.notify_done.unwrap_or(start.notify_done),
            notify_errors: said.notify_errors.unwrap_or(start.notify_errors),
            keep_awake: said.keep_awake.unwrap_or(start.keep_awake),
            lid_awake: said.lid_awake.unwrap_or(start.lid_awake),
            confirm_quit: said.confirm_quit.unwrap_or(start.confirm_quit),
            auto_update: said.auto_update.unwrap_or(start.auto_update),
            send_key: said.send_key.clone().filter(|word| !matches!(word, SendKey::Other(_))).unwrap_or(start.send_key),
            thread_size: said.thread_size.clone().filter(|word| !matches!(word, ThreadSize::Other(_))).unwrap_or(start.thread_size),
            thread_width: said.thread_width.clone().filter(|word| !matches!(word, ThreadWidth::Other(_))).unwrap_or(start.thread_width),
            banner: said.banner.clone().filter(|word| !matches!(word, Banner::Other(_))).unwrap_or(start.banner),
            banner_place: said.banner_place.clone().filter(|word| !matches!(word, BannerPlace::Other(_))).unwrap_or(start.banner_place),
            git_model: said.git_model.clone().filter(|word| !matches!(word, GitModel::Other(_))).unwrap_or(start.git_model),
            git_draft: said.git_draft.unwrap_or(start.git_draft),
            branch_prefix: said.branch_prefix.clone().unwrap_or(start.branch_prefix),
            worktrees_folder: said.worktrees_folder.clone().unwrap_or(start.worktrees_folder),
            clean_worktrees_days: said.clean_worktrees_days.unwrap_or(start.clean_worktrees_days),
            clean_caches: said.clean_caches.unwrap_or(start.clean_caches),
            project_scripts: said.project_scripts.clone().unwrap_or(start.project_scripts),
            snippets: said.snippets.clone().unwrap_or(start.snippets),
        }
    }
}

/// A prefix git takes in a branch name: words joined by "/", "-", "_" or ".", never "..", ".lock" nor a leading "-".
pub fn is_branch_prefix(prefix: &str) -> bool {
    let lock = prefix.to_ascii_lowercase().split('/').any(|part| part.ends_with(".lock"));
    prefix.is_empty() || (prefix.len() <= MAX_BRANCH_PREFIX && like_a_prefix(prefix) && !lock && !prefix.split('/').any(|part| part.starts_with('-')))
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

fn text(value: &Value, max: usize) -> String {
    value.as_str().map_or_else(String::new, |text| js::head(&text.replace('\0', ""), max))
}

pub fn parse_project_scripts(raw: &Value) -> Option<BTreeMap<String, ProjectScripts>> {
    let kept = raw.as_object()?.iter().filter(|(root, scripts)| scripts.is_object() && is_full_path(root) && js::len(root) <= MAX_FOLDER);
    let read = |scripts: &Value| ProjectScripts {
        setup: text(&scripts["setup"], MAX_SCRIPT),
        archive: text(&scripts["archive"], MAX_SCRIPT),
        commands: Some(text(&scripts["commands"], MAX_SCRIPT)).filter(|commands| !commands.is_empty()),
    };
    Some(kept.take(MAX_PROJECT_SCRIPTS).map(|(root, scripts)| (root.clone(), read(scripts))).collect())
}

pub fn parse_snippets(raw: &Value) -> Option<Vec<Snippet>> {
    let mut ids = HashSet::new();
    let kept = raw.as_array()?.iter().filter_map(|each| {
        let id = each["id"].as_str().filter(|id| like_a_snippet_id(id) && ids.insert(id.to_string()))?;
        Some(Snippet { id: id.to_owned(), name: text(&each["name"], MAX_SNIPPET_NAME), text: text(&each["text"], MAX_SNIPPET_TEXT) })
    });
    Some(kept.take(MAX_SNIPPETS).collect())
}

/// What is valid in untrusted JSON, the rest left out.
pub fn parse_app_preferences(raw: &Value) -> Preferences {
    let switch = |key: &str| raw[key].as_bool();
    let word = |key: &str| raw[key].as_str();
    Preferences {
        notify_asks: switch("notifyAsks"),
        notify_done: switch("notifyDone"),
        notify_errors: switch("notifyErrors"),
        keep_awake: switch("keepAwake"),
        lid_awake: switch("lidAwake"),
        confirm_quit: switch("confirmQuit"),
        auto_update: switch("autoUpdate"),
        git_draft: switch("gitDraft"),
        clean_caches: switch("cleanCaches"),
        send_key: word("sendKey").map(SendKey::from).filter(|word| !matches!(word, SendKey::Other(_))),
        thread_size: word("threadSize").map(ThreadSize::from).filter(|word| !matches!(word, ThreadSize::Other(_))),
        thread_width: word("threadWidth").map(ThreadWidth::from).filter(|word| !matches!(word, ThreadWidth::Other(_))),
        banner: word("banner").map(Banner::from).filter(|word| !matches!(word, Banner::Other(_))),
        banner_place: word("bannerPlace").map(BannerPlace::from).filter(|word| !matches!(word, BannerPlace::Other(_))),
        git_model: word("gitModel").map(GitModel::from).filter(|word| !matches!(word, GitModel::Other(_))),
        clean_worktrees_days: raw["cleanWorktreesDays"].as_u64().filter(|days| CLEAN_WORKTREES_DAYS.contains(days)),
        branch_prefix: word("branchPrefix").filter(|prefix| is_branch_prefix(prefix)).map(str::to_owned),
        worktrees_folder: word("worktreesFolder").filter(|folder| is_worktrees_folder(folder)).map(|folder| js::trim(folder).to_owned()),
        project_scripts: parse_project_scripts(&raw["projectScripts"]),
        snippets: parse_snippets(&raw["snippets"]),
        ..Preferences::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    Permission,
    Question,
    Finished,
    Error,
}

/// Whether the user wants to hear of an event of a session.
pub fn wants_news(kind: News, preferences: &AppPreferences) -> bool {
    match kind {
        News::Error => preferences.notify_errors,
        News::Finished => preferences.notify_done,
        News::Permission | News::Question => preferences.notify_asks,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::protocol::{Preferences, ProjectScripts, SendKey, Snippet, ThreadSize, ThreadWidth};

    fn read(raw: serde_json::Value) -> Preferences {
        parse_app_preferences(&raw)
    }

    /// keeps what is valid and leaves the rest out
    #[test]
    fn keeps_what_is_valid() {
        let found =
            read(json!({ "keepAwake": false, "sendKey": "mod", "threadSize": "huge", "cleanWorktreesDays": 14, "gitModel": "gpt", "branchPrefix": "-x", "notifyDone": "no" }));
        assert_eq!(found, Preferences { keep_awake: Some(false), send_key: Some(SendKey::Mod), clean_worktrees_days: Some(14), ..Preferences::default() });
        assert_eq!(read(json!({ "cleanWorktreesDays": 0 })).clean_worktrees_days, Some(0));
    }

    /// takes a prefix git accepts
    #[test]
    fn takes_a_prefix_git_accepts() {
        for prefix in ["", "os/", "feat/", "jul-", "team/web/", "v1.2/"] {
            assert!(is_branch_prefix(prefix), "{prefix}");
        }
        for prefix in ["-x", "/x", "a//b", "a..b", "a b", "x.lock/", "a/-b", "é/", "@{", &"x".repeat(41)] {
            assert!(!is_branch_prefix(prefix), "{prefix}");
        }
    }

    /// refuses a worktrees folder that would open a whole disk or a relative path
    #[test]
    fn refuses_a_folder_that_opens_too_much() {
        for folder in ["", "~/worktrees", "/Users/me/worktrees", "C:\\Users\\me\\worktrees"] {
            assert!(is_worktrees_folder(folder), "{folder}");
        }
        for folder in ["/", "~", "/Users", "worktrees", "~/a/../..", "/a/./b"] {
            assert!(!is_worktrees_folder(folder), "{folder}");
        }
    }

    /// keeps scripts by full path and prompts by id, once each
    #[test]
    fn keeps_scripts_and_prompts_once() {
        let found = read(json!({ "projectScripts": { "/code/a": { "setup": "npm ci" }, "relative": { "setup": "x" }, "/code/b": "x" } }));
        let scripts = ProjectScripts { setup: "npm ci".into(), archive: String::new(), commands: None };
        assert_eq!(found.project_scripts.unwrap().into_iter().collect::<Vec<_>>(), [("/code/a".to_owned(), scripts)]);
        let found = read(
            json!({ "snippets": [{ "id": "abcd", "name": "qa", "text": "!npm test" }, { "id": "abcd", "name": "again", "text": "" }, { "id": "../x", "name": "x", "text": "x" }] }),
        );
        assert_eq!(found.snippets.unwrap(), [Snippet { id: "abcd".into(), name: "qa".into(), text: "!npm test".into() }]);
        let many: serde_json::Map<_, _> = (0..80).map(|n| (format!("/code/p{n}"), json!({ "setup": "a\u{0}".repeat(3000) }))).collect();
        let many = read(json!({ "projectScripts": many })).project_scripts.unwrap();
        assert_eq!((many.len(), many.values().next().unwrap().setup.len()), (MAX_PROJECT_SCRIPTS, MAX_SCRIPT));
    }

    /// is told of errors, of the end and of what waits, each on its own switch
    #[test]
    fn hears_each_news_on_its_own_switch() {
        let wanted = AppPreferences::of(&Preferences { notify_done: Some(false), ..Preferences::default() });
        let told = [News::Permission, News::Question, News::Finished, News::Error].map(|kind| wants_news(kind, &wanted));
        assert_eq!(told, [true, true, false, true]);
    }

    /// settings saved before these read as main starts them
    #[test]
    fn settings_saved_before_read_with_the_defaults_of_main() {
        let before: Preferences = serde_json::from_value(json!({ "language": "fr", "savedTags": [{ "name": "Pro", "hint": "" }] })).unwrap();
        let read = AppPreferences::of(&before);
        assert_eq!(read, AppPreferences::default());
        let script = "const { DEFAULT_APP_PREFERENCES } = await import('./shared/app-preferences.ts'); console.log(JSON.stringify(DEFAULT_APP_PREFERENCES));";
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let node = std::process::Command::new("node").current_dir(root).args(["--input-type=module", "-e", script]).output().expect("Node is needed to read the page's defaults");
        assert_eq!(serde_json::to_value(&read).unwrap(), serde_json::from_slice::<serde_json::Value>(&node.stdout).expect("the defaults of the page"));
        let said: Preferences =
            serde_json::from_value(json!({ "notifyAsks": false, "threadSize": "larger", "threadWidth": "narrow", "branchPrefix": "", "cleanWorktreesDays": 30 })).unwrap();
        let said = AppPreferences::of(&said);
        assert_eq!(
            (said.notify_asks, said.thread_size, said.thread_width, said.branch_prefix.as_str(), said.clean_worktrees_days),
            (false, ThreadSize::Larger, ThreadWidth::Narrow, "", 30)
        );
    }
}
