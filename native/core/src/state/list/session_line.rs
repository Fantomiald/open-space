//! The one line under a session's title (src/state/session-line.ts): what it asks, the command in code, the last
//! sentence said, the error. Part "Main: a session's one line and tag dots" fills it.

use super::queue::Seen;
use crate::protocol::Session;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineTone {
    Asks,
    Error,
    Done,
    #[default]
    Quiet,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionLine {
    pub tone: LineTone,
    /// "wants to run", before what it wants
    pub lead: Option<String>,
    pub text: String,
    /// `text` is a command or a path
    pub code: bool,
    /// the questions after the first one
    pub more: Option<usize>,
}

/// What the session asks first, else the last sentence it said, else its state (`sessionLine`).
pub fn session_line(session: &Session, seen: &Seen) -> SessionLine {
    let _ = (session, seen);
    SessionLine::default()
}

/// The first of a run's sessions that asks something answered from the list, no key (`askerOf`).
pub fn asker_of<'a>(sessions: &[&'a Session]) -> Option<&'a Session> {
    let _ = sessions;
    None
}
