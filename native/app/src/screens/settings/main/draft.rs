//! The settings being changed: what may be sent, what is sent, and what the server answers.

use std::collections::HashSet;

use serde_json::{Map, Value};
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{DeviceScope, Preferences};
use snowkite_core::rules::app_preferences::{is_branch_prefix, is_worktrees_folder};
use snowkite_core::rules::paths::is_full_path;
use snowkite_core::state::store::Store;
use snowkite_core::state::store::scope::changed_settings;
use snowkite_core::words::t;

use crate::desktop::server;
use crate::kit::autosave::Autosave;

/// The most sites kept, on top of Google's (`shared/browser.ts`).
const MAX_KEPT_SITES: usize = 50;
/// The longest address of the webhooks (`shared/triggers.ts`).
const MAX_ADDRESS: usize = 300;

/// The settings that are typed. While something is being typed, the server's writing of them (a slash less, a space less)
/// waits: the text must not move under the cursor.
const TYPED: [&str; 13] = [
    "agentNote",
    "autoTagRule",
    "gitRule",
    "gitPullRule",
    "keptSites",
    "hooksAddress",
    "journalFolder",
    "automataFolder",
    "claude",
    "customStyles",
    "branchPrefix",
    "worktreesFolder",
    "projectScripts",
];

/// One for all the sections: they are saved together, and only what changed is sent.
pub struct Draft {
    pub now: Preferences,
    /// what the server has, as far as this window knows
    pub sent: Preferences,
    pub save: Autosave<Preferences>,
}

/// This computer's settings as they are shown here: the folders from the home, and those that OFFICE_ROOTS sets.
fn shown(store: &Store) -> Option<Preferences> {
    let mut preferences = store.preferences()?.clone();
    if store.roots_locked() {
        preferences.roots = Some(store.home(None).roots.clone());
    }
    for folder in [&mut preferences.journal_folder, &mut preferences.automata_folder, &mut preferences.worktrees_folder] {
        *folder = folder.as_deref().map(home_relative);
    }
    Some(preferences)
}

fn written(preferences: &Preferences) -> Map<String, Value> {
    match serde_json::to_value(preferences) {
        Ok(Value::Object(written)) => written,
        _ => Map::new(),
    }
}

impl Draft {
    pub fn new(store: &Store) -> Option<Self> {
        let now = shown(store)?;
        Some(Self { sent: now.clone(), save: Autosave::new(now.clone()), now })
    }

    pub fn is_saved(&self) -> bool {
        self.now == self.sent
    }

    /// The server said its settings again: what is not being changed here follows, so that a value it refused or that
    /// was changed elsewhere is shown as it is. True when the draft moved.
    pub fn follow(&mut self, store: &Store, typing: bool) -> bool {
        let Some(told) = shown(store) else { return false };
        let (told, mut now, mut sent) = (written(&told), written(&self.now), written(&self.sent));
        let keys: HashSet<String> = told.keys().chain(sent.keys()).cloned().collect();
        let mut moved = false;
        for key in keys {
            if now.get(&key) != sent.get(&key) || sent.get(&key) == told.get(&key) || typing && TYPED.contains(&key.as_str()) {
                continue;
            }
            for side in [&mut now, &mut sent] {
                match told.get(&key) {
                    Some(value) => side.insert(key.clone(), value.clone()),
                    None => side.remove(&key),
                };
            }
            moved = true;
        }
        if moved {
            let read = |side: Map<String, Value>| serde_json::from_value(Value::Object(side)).unwrap_or_default();
            (self.now, self.sent) = (read(now), read(sent));
        }
        moved
    }
}

/// Why the settings cannot be saved as they are.
pub fn refusal(next: &Preferences) -> Option<String> {
    let words = &t().settings.dialog;
    let text = |field: &Option<String>| field.as_deref().unwrap_or_default().trim().to_owned();
    if next.roots.as_ref().is_none_or(Vec::is_empty) {
        return Some(words.no_folder.to_owned());
    }
    if !is_full_path(&text(&next.journal_folder)) {
        return Some(words.journal_folder_invalid.to_owned());
    }
    let automata = text(&next.automata_folder);
    if !automata.is_empty() && !is_full_path(&automata) {
        return Some(words.automata_folder_invalid.to_owned());
    }
    let rows = &t().settings.prefs.rows;
    if !is_branch_prefix(next.branch_prefix.as_deref().unwrap_or_default()) {
        return Some(format!("{}: {}", rows.branch_prefix.title, rows.branch_prefix.invalid));
    }
    if !is_worktrees_folder(next.worktrees_folder.as_deref().unwrap_or_default()) {
        return Some(format!("{}: {}", rows.worktrees_folder.title, rows.worktrees_folder.invalid));
    }
    if !is_hooks_address(&text(&next.hooks_address)) {
        return Some(words.hooks_address_invalid.to_owned());
    }
    let wrong = next.kept_sites.iter().flatten().find(|site| !site.trim().is_empty() && kept_site(site).is_none())?;
    Some((words.kept_site_invalid)(wrong.trim()))
}

/// What is to be sent of `next`, the server having `sent`: only what changed and may be changed from here.
pub fn changes(scope: Option<&DeviceScope>, sent: &Preferences, next: &Preferences) -> Preferences {
    changed_settings(scope, &sendable(sent), &sendable(next))
}

/// The kept sites as a list of sites rather than the lines typed, the folders as the server names them.
fn sendable(draft: &Preferences) -> Preferences {
    let mut seen = HashSet::new();
    let sites = draft.kept_sites.iter().flatten().filter_map(|site| kept_site(site)).filter(|site| seen.insert(site.clone()));
    let kept_sites = draft.kept_sites.is_some().then(|| sites.take(MAX_KEPT_SITES).collect());
    let there = |folder: &Option<String>| folder.as_deref().map(server::folder_there);
    let (journal_folder, automata_folder, worktrees_folder) = (there(&draft.journal_folder), there(&draft.automata_folder), there(&draft.worktrees_folder));
    Preferences { kept_sites, journal_folder, automata_folder, worktrees_folder, ..draft.clone() }
}

/// A host name of two labels or more, the last one not a number, in lower case (`keptSiteOf`).
fn kept_site(typed: &str) -> Option<String> {
    let host = typed.trim().to_lowercase();
    let label = |label: &str| {
        (1..=63).contains(&label.len()) && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let labels: Vec<&str> = host.split('.').collect();
    let last = labels.last()?;
    (host.len() <= 253 && labels.len() > 1 && labels.iter().all(|each| label(each)) && last.starts_with(|c: char| c.is_ascii_lowercase())).then_some(host)
}

/// Nothing, or an http(s) address without credentials, query nor fragment (`hooksAddressOf`).
fn is_hooks_address(typed: &str) -> bool {
    if typed.is_empty() {
        return true;
    }
    let Some((scheme, rest)) = typed.split_once("://") else { return false };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !port.contains(']') => (name, Some(port)),
        _ => (host, None),
    };
    let named = !name.is_empty() && (name.starts_with('[') && name.ends_with(']') || name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_')));
    let ported = port.is_none_or(|port| port.is_empty() || port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok());
    web && named && ported && typed.len() <= MAX_ADDRESS && !path.contains(['?', '#']) && !typed.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(more: Value) -> Preferences {
        let mut all = json!({ "roots": ["/w"], "journalFolder": "~/Journal", "automataFolder": "", "hooksAddress": "", "keptSites": [] });
        for (key, value) in more.as_object().expect("settings") {
            all[key] = value.clone();
        }
        serde_json::from_value(all).expect("settings")
    }

    fn store(preferences: Value) -> Store {
        let mut state = snowkite_core::state::State::default();
        let hello = json!({ "t": "hello", "sessions": [], "preferences": preferences, "roots": ["/w"] });
        state.hear(&snowkite_core::protocol::parse(&hello.to_string()).expect("a message"));
        state.store
    }

    /// each wrong value keeps the settings here, with its reason
    #[test]
    fn a_value_that_cannot_be_kept_says_why() {
        let words = &t().settings.dialog;
        assert_eq!(refusal(&settings(json!({}))), None);
        assert_eq!(refusal(&settings(json!({ "roots": [] }))).as_deref(), Some(words.no_folder));
        assert_eq!(refusal(&settings(json!({ "journalFolder": "notes" }))).as_deref(), Some(words.journal_folder_invalid));
        assert_eq!(refusal(&settings(json!({ "automataFolder": "runs" }))).as_deref(), Some(words.automata_folder_invalid));
        assert_eq!(refusal(&settings(json!({ "hooksAddress": "hooks.example.com" }))).as_deref(), Some(words.hooks_address_invalid));
        for (key, wrong) in [("branchPrefix", "-a"), ("branchPrefix", "a b"), ("worktreesFolder", "trees"), ("worktreesFolder", "/")] {
            assert!(refusal(&settings(json!({ key: wrong }))).is_some(), "{key}: {wrong}");
        }
        assert_eq!(refusal(&settings(json!({ "branchPrefix": "", "worktreesFolder": "~/trees" }))), None);
        assert_eq!(refusal(&settings(json!({ "keptSites": ["example.com", " ", "not a site"] }))), Some((words.kept_site_invalid)("not a site")));
    }

    #[test]
    fn the_address_of_the_webhooks_is_one_of_the_web() {
        for good in ["", "https://hooks.example.com", "HTTP://localhost:4849/", "https://example.com/a/b/", "http://[::1]:80/x"] {
            assert!(is_hooks_address(good), "{good}");
        }
        for wrong in [
            "example.com",
            "ftp://example.com",
            "https://",
            "https://a b.com",
            "https://me:pw@example.com",
            "https://example.com/?a=1",
            "https://example.com/#a",
            "https://example.com:99999",
        ] {
            assert!(!is_hooks_address(wrong), "{wrong}");
        }
    }

    #[test]
    fn a_kept_site_is_a_host_name() {
        assert_eq!(kept_site(" GitHub.com ").as_deref(), Some("github.com"));
        for wrong in ["localhost", "10.0.0.1", "https://github.com", "github.com:443", "*.github.com", "-a.com", "a..com"] {
            assert_eq!(kept_site(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_sites_are_sent_as_a_list_and_nothing_else_with_them() {
        let next = settings(json!({ "keptSites": ["Example.com", "", "example.com", "two.example.com"] }));
        assert_eq!(serde_json::to_value(changes(None, &settings(json!({})), &next)).unwrap(), json!({ "keptSites": ["example.com", "two.example.com"] }));
        assert_eq!(changes(None, &settings(json!({})), &settings(json!({ "keptSites": [""] }))), Preferences::default(), "an empty line is no change");
    }

    #[test]
    fn what_is_not_being_changed_follows_the_server() {
        let mut draft = Draft::new(&store(json!({ "maxLive": 12, "timestamps": true, "agentNote": "a" }))).expect("settings");
        draft.now.timestamps = Some(false);
        let told = store(json!({ "maxLive": 5, "timestamps": true, "agentNote": "b", "journalFolder": "/Users/me/Notes" }));
        assert!(draft.follow(&told, true));
        assert_eq!((draft.now.max_live, draft.now.timestamps, draft.now.agent_note.as_deref()), (Some(5), Some(false), Some("a")), "a change here stays, a text being typed too");
        assert!(draft.follow(&told, false));
        assert_eq!((draft.now.agent_note.as_deref(), draft.now.journal_folder.as_deref()), (Some("b"), Some("~/Notes")));
        assert!(!draft.follow(&told, false));
    }
}
