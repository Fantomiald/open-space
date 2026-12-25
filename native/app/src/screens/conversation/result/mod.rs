//! The card of what a session finished (`src/command/ResultCard.tsx`).

use atrium_core::protocol::{ResultInfo, SentFile};
use atrium_core::state::thread::results::ResultVersion;
use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// Which cards and which outputs were opened, by session.
#[derive(Default)]
pub struct Results {}

impl Place for Results {}

/// The card `key` of a session: its pictures, then what was checked. One a later card replaced is folded.
pub fn card(_: &Atrium, _session: &str, _key: &str, _files: &[SentFile], _: &ResultInfo, _: ResultVersion, _: &mut Cx<Atrium>) -> El {
    el()
}

/// Pictures, films and pages side by side, or on a line that scrolls, each under its label when it has one.
pub fn strip(_: &Atrium, _session: &str, _key: &str, _files: &[SentFile], _labels: &[String], _: &mut Cx<Atrium>) -> El {
    el()
}
