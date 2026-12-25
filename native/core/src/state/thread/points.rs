//! Where a conversation can go back to or be forked from (`src/state/message-points.ts`).

/// By the message of the user (its `seq`) before which the session goes back, or is forked; none where it cannot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MessagePoint {
    pub fork: Option<u64>,
    pub rewind: Option<u64>,
}
