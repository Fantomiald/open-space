//! What is typed in a session's field and not sent yet, kept per session (`src/state/drafts.ts`), written under
//! `drafts` in what the app remembers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The new session field's draft, among the sessions' ones.
pub const LAUNCHER_DRAFT: &str = "launcher";

/// By session id. No `Debug`: the words are the user's own.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Drafts(BTreeMap<String, String>);

impl Drafts {
    pub fn read(&self, session: &str) -> &str {
        self.0.get(session).map_or("", String::as_str)
    }

    /// Keeps the words, or forgets them when there are only blanks. True when something changed.
    pub fn write(&mut self, session: &str, words: &str) -> bool {
        if words.trim().is_empty() {
            return self.0.remove(session).is_some();
        }
        self.0.insert(session.to_owned(), words.to_owned()).as_deref() != Some(words)
    }

    /// Forgets the drafts of the sessions that are gone. True when something changed.
    pub fn keep(&mut self, keeps: impl Fn(&str) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|id, _| id == LAUNCHER_DRAFT || keeps(id));
        self.0.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_found_again_until_emptied_or_its_session_goes() {
        let mut drafts = Drafts::default();
        assert!(drafts.write("a", "half typed"));
        assert!(!drafts.write("a", "half typed"));
        assert!(drafts.write(LAUNCHER_DRAFT, "new one"));
        assert_eq!((drafts.read("a"), drafts.read("b")), ("half typed", ""));
        assert!(drafts.write("a", "  \n "), "blank: forgotten");
        assert!(!drafts.write("a", ""));
        drafts.write("a", "again");
        drafts.write("b", "kept");
        // the new session field's own is never let go of
        assert!(drafts.keep(|id| id == "b"));
        assert_eq!((drafts.read("a"), drafts.read("b"), drafts.read(LAUNCHER_DRAFT)), ("", "kept", "new one"));
        assert!(!drafts.keep(|id| id == "b"));
        // the shape the page keeps
        assert_eq!(serde_json::to_value(&drafts).unwrap(), serde_json::json!({ "b": "kept", "launcher": "new one" }));
    }
}
