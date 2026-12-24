//! What a session leaves pending (SessionInfo.pending): the lines its agent declares with the set_pending tool
//! (shared/pending.ts).

use serde_json::Value;

use super::js;
use crate::types::PendingItem;

/// How many lines a session may leave pending, and how long each may be.
pub const MAX_PENDING: usize = 8;
pub const MAX_PENDING_TEXT: usize = 200;
/// How many removed lines a session remembers, so that its agent does not set them again.
pub const MAX_DISMISSED: usize = 20;

/// The lines of untrusted input (strings, or objects with a `text`): trimmed, cut to MAX_PENDING_TEXT, the empty ones
/// left out, MAX_PENDING at most. A line already in `previous` keeps its id and its age.
pub fn clean_pending(items: &Value, now: f64, previous: &[PendingItem]) -> Vec<PendingItem> {
    let mut kept: Vec<PendingItem> = Vec::new();
    for item in items.as_array().into_iter().flatten() {
        if kept.len() == MAX_PENDING {
            break;
        }
        let line = item.as_str().or_else(|| item["text"].as_str()).unwrap_or_default();
        let text = js::head(js::trim(line), MAX_PENDING_TEXT);
        if text.is_empty() || kept.iter().any(|item| item.text == text) {
            continue;
        }
        let said = previous.iter().find(|item| item.text == text).cloned();
        kept.push(said.unwrap_or_else(|| PendingItem { id: js::random_id(16), text, since: now.into() }));
    }
    kept
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn texts(items: &[PendingItem]) -> Vec<&str> {
        items.iter().map(|item| item.text.as_str()).collect()
    }

    /// keeps a few short lines, without the empty ones
    #[test]
    fn keeps_a_few_short_lines() {
        let many: Value = (0..10).map(|index| format!("point {index}")).collect::<Vec<_>>().into();
        assert_eq!(clean_pending(&many, 1.0, &[]).len(), MAX_PENDING);
        assert_eq!(clean_pending(&json!(["x".repeat(300)]), 1.0, &[])[0].text.len(), MAX_PENDING_TEXT);
        let kept = clean_pending(&json!(["  ", " PR à ouvrir "]), 5.0, &[]);
        assert_eq!(texts(&kept), ["PR à ouvrir"]);
        assert_eq!(kept[0].since.0, 5.0);
    }

    /// reads untrusted input as nothing
    #[test]
    fn reads_untrusted_input_as_nothing() {
        assert_eq!(clean_pending(&json!("push"), 1.0, &[]), []);
        assert_eq!(texts(&clean_pending(&json!([3, null, { "text": "objet" }]), 1.0, &[])), ["objet"]);
    }

    /// keeps the id and the age of a line said again
    #[test]
    fn keeps_the_id_and_the_age() {
        let first = clean_pending(&json!(["Pas poussé"]), 100.0, &[]);
        let again = clean_pending(&json!(["Pas poussé", "Clé Stripe à demander"]), 200.0, &first);
        assert_eq!(again[0], first[0]);
        assert_eq!(again[1].since.0, 200.0);
        assert_ne!(again[1].id, first[0].id);
    }
}
