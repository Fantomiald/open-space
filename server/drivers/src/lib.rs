//! What the server drives on this computer: the browser, the screen, the simulators, the dictation.

use coding::agents;
#[cfg(test)]
use coding::claude;
use common::{base, files, i18n, keys};

pub mod browser;
pub mod computer;
pub mod dictation;
pub mod simulators;
