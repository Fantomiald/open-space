//! The message box without a text field: what is sent, and which box is on screen.

use std::collections::HashMap;

use serde_json::{Value, json};

/// The longest message the server takes (MAX_TEXT in shared/protocol.ts): a longer one it drops without a word.
pub const MAX_TEXT: usize = 500_000;
/// Said above the box when a message is over it.
pub const TOO_LONG: &str = "This message is over 500,000 characters: it was not sent.";

/// What Enter does with the text of the box.
#[derive(Debug, PartialEq)]
pub enum Typed {
    Nothing,
    TooLong,
    /// the message for the server
    Send(Value),
}

pub fn typed(session: &str, value: &str) -> Typed {
    let text = value.trim();
    // counted as the server does, in UTF-16 units
    if text.encode_utf16().count() > MAX_TEXT {
        Typed::TooLong
    } else if text.is_empty() {
        Typed::Nothing
    } else {
        Typed::Send(json!({ "t": "send", "sessionId": session, "text": text }))
    }
}

/// The boxes of the sessions, each with its text (and its undo, if the toolkit's box has one). The one on screen is the
/// view's; the others wait here.
pub struct Drafts<T> {
    session: Option<String>,
    others: HashMap<String, T>,
}

impl<T> Drafts<T> {
    pub fn new(session: Option<String>) -> Self {
        Self { session, others: HashMap::new() }
    }

    /// The session the box on screen is for.
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Puts the box of `opened` in `shown`: that session's, or one made by `new`. True when `shown` is another box.
    pub fn follow(&mut self, opened: Option<&str>, shown: &mut T, new: impl FnOnce() -> T) -> bool {
        if opened == self.session() {
            return false;
        }
        let next = match opened.and_then(|id| self.others.remove(id)) {
            Some(draft) => draft,
            // there was no session: what was typed is for this one
            None if self.session.is_none() => {
                self.session = opened.map(str::to_owned);
                return false;
            }
            None => new(),
        };
        let left = std::mem::replace(shown, next);
        if let Some(id) = std::mem::replace(&mut self.session, opened.map(str::to_owned)) {
            self.others.insert(id, left);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Drafts, MAX_TEXT, Typed, typed};
    use serde_json::json;

    #[test]
    fn what_is_typed_is_sent_without_its_edges() {
        assert_eq!(typed("a", "  one\n  two \n"), Typed::Send(json!({ "t": "send", "sessionId": "a", "text": "one\n  two" })));
        for nothing in ["", "  ", "\n\t"] {
            assert_eq!(typed("a", nothing), Typed::Nothing);
        }
    }

    #[test]
    fn a_message_is_counted_as_the_server_does() {
        assert!(matches!(typed("a", &"a".repeat(MAX_TEXT)), Typed::Send(_)));
        // in UTF-16 units: an emoji is two
        assert_eq!(typed("a", &"😀".repeat(MAX_TEXT / 2 + 1)), Typed::TooLong);
    }

    #[test]
    fn each_session_keeps_its_box() {
        let mut drafts = Drafts::new(None);
        let mut shown = "typed before any session".to_owned();
        // there was no session: what was typed is for this one
        assert!(!drafts.follow(Some("a"), &mut shown, String::new));
        assert_eq!((drafts.session(), shown.as_str()), (Some("a"), "typed before any session"));
        assert!(!drafts.follow(Some("a"), &mut shown, String::new));
        assert!(drafts.follow(Some("b"), &mut shown, String::new));
        assert_eq!(shown, "");
        shown.push_str("for b");
        // no session is open: a box of its own, and b's is kept
        assert!(drafts.follow(None, &mut shown, String::new));
        assert_eq!((drafts.session(), shown.as_str()), (None, ""));
        assert!(drafts.follow(Some("a"), &mut shown, String::new));
        assert_eq!(shown, "typed before any session");
        assert!(drafts.follow(Some("b"), &mut shown, String::new));
        assert_eq!(shown, "for b");
    }
}
