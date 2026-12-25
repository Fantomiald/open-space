//! What Settings > Keys shows of the vault: who each key is for and who used it, and whether it has not been used for
//! long (keys.ts).

use super::alphabetical;
use crate::protocol::{KeyLink, KeyScope, StoredKey};

/// A key not used for longer than this is shown in amber: maybe a key nobody needs any more.
pub const STALE_AFTER_MS: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// The keys in the order of the list: by name, then by scope (every session first).
pub fn sort_keys(keys: &[StoredKey]) -> Vec<StoredKey> {
    let rank = |scope: &KeyScope| match scope {
        KeyScope::All => 0,
        KeyScope::Project => 1,
        KeyScope::Trigger => 2,
        KeyScope::Mod => 3,
        KeyScope::Account => 4,
        KeyScope::Tool => 5,
        KeyScope::Other(_) => 6,
    };
    let owner = |key: &StoredKey| key.owner.clone().unwrap_or_default();
    let mut sorted = keys.to_vec();
    sorted.sort_by(|a, b| alphabetical(&a.name, &b.name).then_with(|| rank(&a.scope).cmp(&rank(&b.scope))).then_with(|| alphabetical(&owner(a), &owner(b))));
    sorted
}

pub fn is_stale(key: &StoredKey, now: f64) -> bool {
    key.last_used.as_ref().is_some_and(|used| now - used.at > STALE_AFTER_MS)
}

/// The projects a key can be kept for from the settings: those of the sessions, and those already holding a key, once each.
pub fn project_choices<'a>(sessions: impl IntoIterator<Item = Option<&'a str>>, keys: &'a [StoredKey]) -> Vec<String> {
    let holding = keys.iter().filter(|key| key.scope == KeyScope::Project).map(|key| key.owner.as_deref());
    let mut found: Vec<String> = sessions.into_iter().chain(holding).flatten().filter(|project| !project.is_empty()).map(str::to_owned).collect();
    found.sort_by(|a, b| alphabetical(a, b));
    found.dedup();
    found
}

/// The saved keys a trigger of `project` can be linked to: those for every session and its project's, that can still be
/// read.
pub fn linkable_keys(keys: &[StoredKey], project: Option<&str>) -> Vec<StoredKey> {
    let project = project.filter(|project| !project.is_empty());
    let fits = |key: &&StoredKey| !key.unreadable && (key.scope == KeyScope::All || key.scope == KeyScope::Project && project.is_some() && key.owner.as_deref() == project);
    sort_keys(&keys.iter().filter(fits).cloned().collect::<Vec<_>>())
}

pub fn is_linked(key: &StoredKey, links: &[KeyLink]) -> bool {
    links.iter().any(|link| link.name == key.name && link.scope == key.scope && link.project == key.owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str, scope: KeyScope, owner: Option<&str>) -> StoredKey {
        StoredKey { id: format!("{name}-{}", scope.as_str()), name: name.into(), scope, owner: owner.map(str::to_owned), ..StoredKey::default() }
    }

    /// offers a trigger the keys for every session and of its project, those it can read
    #[test]
    fn offers_the_keys_of_everywhere_and_of_the_project() {
        let keys = [
            key("B", KeyScope::Project, Some("/repo/app")),
            key("A", KeyScope::All, None),
            key("C", KeyScope::Project, Some("/repo/other")),
            key("A", KeyScope::Trigger, Some("t1")),
            StoredKey { unreadable: true, ..key("D", KeyScope::All, None) },
        ];
        let names = |project| linkable_keys(&keys, project).into_iter().map(|key| key.name).collect::<Vec<_>>();
        assert_eq!(names(Some("/repo/app")), ["A", "B"]);
        assert_eq!(names(None), ["A"]);
        // a project the server does not know is said as an empty one
        assert_eq!(names(Some("")), ["A"]);
    }

    /// tells the linked key from another of the same name
    #[test]
    fn tells_the_linked_key_from_its_namesake() {
        let links = [KeyLink { name: "A".into(), scope: KeyScope::Project, project: Some("/repo/app".into()), problem: None }];
        assert!(is_linked(&key("A", KeyScope::Project, Some("/repo/app")), &links));
        assert!(!is_linked(&key("A", KeyScope::All, None), &links));
    }
}
