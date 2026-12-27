//! The folders offered for what the user typed (src/state/folders.ts).

use crate::help::format::{folder_name, home_relative};

/// Those whose path holds it, the ones whose own name starts with it first, the way they are shown ("~/…"). Nothing
/// typed: all of them, up to `limit` (the page's: 50).
pub fn match_folders<'a>(directories: &'a [String], typed: &str, limit: usize) -> Vec<&'a str> {
    let normalized = |value: &str| home_relative(value).replace('\\', "/").to_lowercase();
    let query = normalized(typed.trim());
    if query.is_empty() {
        return directories.iter().take(limit).map(String::as_str).collect();
    }
    let name = query.split('/').rfind(|part| !part.is_empty()).unwrap_or(&query);
    let found = directories.iter().map(String::as_str).filter(|directory| normalized(directory).contains(&query));
    let (mut first, rest): (Vec<&str>, Vec<&str>) = found.partition(|directory| folder_name(directory).to_lowercase().starts_with(name));
    first.extend(rest);
    first.truncate(limit);
    first
}
