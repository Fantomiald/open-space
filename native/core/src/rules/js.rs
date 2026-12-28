//! What JavaScript did without saying, for the rules of this folder: its white space, and texts counted in UTF-16 units.

pub use shared::lists::js::*;

/// As `localeCompare` orders names: without case nor accents first, then the small letter before the capital.
pub(crate) fn alphabetical(a: &str, b: &str) -> std::cmp::Ordering {
    let plain = |text: &str| super::tags::unaccented(&text.to_lowercase());
    plain(a).cmp(&plain(b)).then_with(|| b.cmp(a))
}
