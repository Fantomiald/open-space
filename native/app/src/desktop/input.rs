//! The system's spell checking and the microphone.

use std::ops::Range;

use crate::Place;

#[derive(Default)]
pub struct Input;

impl Place for Input {}

/// The words of `text` to underline, as byte ranges; none where the system has no checker.
pub fn misspelled(_text: &str) -> Vec<Range<usize>> {
    Vec::new()
}

/// A recording in progress: the microphone is closed when it is stopped or dropped.
pub struct Recording;

impl Recording {
    /// Asks for the microphone at its first use.
    pub fn start() -> Result<Self, String> {
        Err("no microphone".to_owned())
    }

    /// The sound, as the server's transcription takes it.
    pub fn stop(self) -> Vec<u8> {
        Vec::new()
    }
}
