//! Updates: looked for, downloaded, installed when the user asks.

use rune::Tx;

use crate::{Atrium, Place};

#[derive(Default)]
pub struct Updater;

impl Place for Updater {}

/// What the notices and the settings show of a new version.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// the share downloaded, from 0 to 1
    Downloading(f32),
    /// the version that will be installed
    Ready(String),
}

pub fn status(_: &Atrium) -> Option<Status> {
    None
}

/// Restarts into the new version.
pub fn install(_: &mut Atrium, _: &mut Tx) {}
