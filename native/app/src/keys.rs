//! The keys of the whole window. Its `Place` hooks come before every screen's.

use crate::Place;

#[derive(Default)]
pub struct Shortcuts;

impl Place for Shortcuts {}
