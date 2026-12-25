//! What Settings > Keys shows of the vault: who each key is for and who used it, and whether it has not been used for
//! long (keys.ts).

use super::alphabetical;
use crate::protocol::{KeyScope, StoredKey};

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
