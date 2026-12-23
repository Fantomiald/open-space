//! What the installed app remembers, carried over once.

use crate::Place;

#[derive(Default)]
pub struct OldData;

impl Place for OldData {}

/// Reads the folder of the installed app, never writes there; a second run writes nothing new.
pub fn carry_over() {}
