//! `src/state/hints.ts`: the "compact" hints the user closed on this computer, one per conversation and context level,
//! so that a fuller context, or a new conversation, shows it again. The list is kept by whoever remembers things.

use crate::protocol::Session;

/// The `poste:` key the list is remembered under.
pub const KEY: &str = "compactClosed";
pub const LIMIT: usize = 50;

pub fn compact_closed(closed: &[String], hint: &str) -> bool {
    closed.iter().any(|each| each == hint)
}

/// It is being compacted, or will be once its turn ends: nothing to ask for any more.
pub fn compacting(session: &Session) -> bool {
    session.compacting.is_some() || session.queued.iter().flatten().any(|message| message.text.split_whitespace().next() == Some("/compact"))
}

/// Adds a hint to those closed, the last closed last; the oldest are forgotten.
pub fn close_compact(closed: &mut Vec<String>, hint: &str) {
    closed.retain(|each| each != hint);
    closed.push(hint.to_owned());
    closed.drain(..closed.len().saturating_sub(LIMIT));
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, close_compact, compact_closed, compacting};
    use crate::protocol::{Compacting, QueuedMessage, Session};

    #[test]
    fn a_compaction_asked_for_is_known_from_the_queue_until_it_is_done() {
        let queued = |text: &str| Session { queued: Some(vec![QueuedMessage { text: text.to_owned(), ..QueuedMessage::default() }]), ..Session::default() };
        assert!(compacting(&queued("/compact Keep the decisions")) && !compacting(&queued("/compacted")) && !compacting(&queued("What is /compact?")));
        assert!(compacting(&Session { compacting: Some(Compacting::Manual), ..Session::default() }));
        assert!(!compacting(&Session::default()));
    }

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
