//! The message box without a text field: what is sent.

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

#[cfg(test)]
mod tests {
    use super::{MAX_TEXT, Typed, typed};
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
}
