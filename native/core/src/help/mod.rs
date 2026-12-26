//! Formats, links, pictures and what the app remembers between two starts (`preferences`).

pub mod format;
pub mod images;
pub mod links;
pub mod lru;
pub mod markdown;
pub mod media;
pub mod platform;
pub mod preferences;
pub mod shell_code;
pub mod submenu;
#[cfg(test)]
mod tests;
