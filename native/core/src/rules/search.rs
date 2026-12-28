//! Finding words the way people type them: without caring about capitals or accents ("cafe" finds "Café")
//! (shared/search.ts). Offsets and lengths count UTF-16 units, as the page reads them.

pub use shared::lists::search::*;
