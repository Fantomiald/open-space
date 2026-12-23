//! The keys the server has the app seal, as the installed app sealed them.

use crate::Place;

#[derive(Default)]
pub struct SavedKeys;

impl Place for SavedKeys {}

/// None where the system keeps no key: never written in clear.
pub fn seal(_clear: &str) -> Option<Vec<u8>> {
    None
}

pub fn open(_sealed: &[u8]) -> Option<String> {
    None
}
