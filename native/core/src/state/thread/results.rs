//! The cards of what a session finished, made again (`src/state/result-versions.ts`).

/// Which card of its title this is, from the same agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultVersion {
    /// from 1
    pub version: usize,
    /// a later one took its place: it is folded
    pub replaced: bool,
}
