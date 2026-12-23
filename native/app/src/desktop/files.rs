//! Links, files and folders, handed to the system.

use std::path::Path;

use rune::Tx;

use crate::{Atrium, Place};

#[derive(Default)]
pub struct SystemFiles;

impl Place for SystemFiles {}

/// Opens an http or https link in the browser, and nothing else; false when it was refused.
pub fn open_link(_url: &str, _: &mut Tx) -> bool {
    false
}

/// Asks for a folder; `picked` is told the one chosen, and nothing when the question is closed.
pub fn pick_folder(_: &mut Tx, _picked: fn(&mut Atrium, &Path, &mut Tx)) {}

/// Shows a file in its folder.
pub fn reveal(_path: &Path) {}

/// A sent file in a window of the app.
pub fn open_file(_path: &Path, _: &mut Tx) {}

/// Asks where to save a copy of a file.
pub fn save_as(_path: &Path, _: &mut Tx) {}
