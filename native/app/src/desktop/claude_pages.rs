//! claude.ai pages inside the app, in the system's web view.

use rune::{Cx, El, Tx};

use crate::{Atrium, Place};

#[derive(Default)]
pub struct ClaudePages;

impl Place for ClaudePages {}

/// The page, signed in as `account`; None where it cannot be shown, and it opens in the browser.
pub fn page(_: &Atrium, _account: &str, _url: &str, _: &mut Cx<Atrium>) -> Option<El> {
    None
}

pub fn sign_out(_: &mut Atrium, _account: &str, _: &mut Tx) {}
