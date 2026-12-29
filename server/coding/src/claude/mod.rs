//! Claude Code: driving it, reading it, asking it small things.

pub mod asides;
pub mod process;
pub mod stream;
pub mod transcripts;

/// The session is done for now: its turn ended and nothing is queued (`Done`, or `Failed` when Claude Code ended it on an
/// error), the user stopped it (`Interrupted`), or its process went away on its own or was closed (`Exited`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    Failed,
    Interrupted,
    Exited,
}
