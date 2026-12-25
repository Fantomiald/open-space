//! Going back in a conversation: the `rewindPreview` of `src/state/sessions.ts`.

use super::Effects;
use crate::protocol::Message;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// what going back would take out is known
    Preview,
}

/// What going back before a message would take out.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub session: String,
    pub before: u64,
    pub exchanges: u64,
    /// the files that would change; none when they cannot come back, and `why` says it
    pub files: Option<Vec<String>>,
    pub why: Option<String>,
}

#[derive(Default)]
pub struct Rewind {
    preview: Option<Preview>,
}

impl Rewind {
    /// The last one asked for, with `ClientMessage::PreviewRewind`: check it is of this session and this message.
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::RewindPreview { session_id, before, exchanges, files, why } = message {
            self.preview = Some(Preview { session: session_id.clone(), before: *before, exchanges: *exchanges, files: files.clone(), why: why.clone() });
            effects.changed(Change::Preview);
        }
    }
}
