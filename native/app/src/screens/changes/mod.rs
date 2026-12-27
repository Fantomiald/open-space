//! The short diff of one edit (`src/command/DiffBlock.tsx`) and the counts of lines, which several screens show. What a
//! session changed is read in the Git panel, `screens::git`.

pub mod short;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use rune::{Cx, El, col};

use crate::screens::git::panel::GitPanel;
use crate::{Panel, Place, Snowkite};

pub use short::{counts, edit, line_counts, short};

#[derive(Default)]
pub struct Changes {
    /// the short diffs shown whole
    whole: HashSet<String>,
}

impl Place for Changes {}

impl Panel for Changes {
    /// The Git panel, in the place of the list of files there was.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        col().key("diff").w_full().grow(1.0).min_h(0.0).child(GitPanel::of(app, id, cx))
    }
}
