//! What the mods' web view needs on Windows and Linux.

use crate::Place;

#[derive(Default)]
pub struct WebView;

impl Place for WebView {}

/// Why this system can show no web view, in words for the user.
pub fn why_not() -> Option<String> {
    None
}
