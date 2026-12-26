//! `src/state/hints.ts`: the "compact" hints the user closed on this computer, one per conversation and context level,
//! so that a fuller context, or a new conversation, shows it again. The list is kept by whoever remembers things.

/// The `poste:` key the list is remembered under.
pub const KEY: &str = "compactClosed";
pub const LIMIT: usize = 50;

pub fn compact_closed(closed: &[String], hint: &str) -> bool {
    closed.iter().any(|each| each == hint)
}

/// Adds a hint to those closed, the last closed last; the oldest are forgotten.
pub fn close_compact(closed: &mut Vec<String>, hint: &str) {
    closed.retain(|each| each != hint);
    closed.push(hint.to_owned());
    closed.drain(..closed.len().saturating_sub(LIMIT));
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, close_compact, compact_closed};

    #[test]
    fn a_closed_hint_stays_closed_and_the_oldest_are_forgotten() {
        let mut closed = vec![];
        close_compact(&mut closed, "a:high");
        close_compact(&mut closed, "b:high");
        close_compact(&mut closed, "a:high");
        assert_eq!(closed, ["b:high", "a:high"]);
        assert!(compact_closed(&closed, "a:high") && !compact_closed(&closed, "a:rising"));
        for i in 0..LIMIT {
            close_compact(&mut closed, &format!("{i}"));
        }
        assert_eq!(closed.len(), LIMIT);
        assert!(!compact_closed(&closed, "a:high"));
    }
}
