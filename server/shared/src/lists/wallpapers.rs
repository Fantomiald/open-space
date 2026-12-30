//! What is shown behind Snowkite (shared/wallpapers.ts).

use std::collections::HashSet;

use serde_json::Value;

use super::js;
use crate::types::SavedWallpaper;

pub const WALLPAPERS: [&str; 5] = ["eclipse", "ember", "dots", "halo", "haze"];
pub const MAX_WALLPAPERS: usize = 12;
pub const MAX_WALLPAPER_NAME: usize = 40;

/// A picture of the user's, as the server names it: `0123456789abcdef.png`.
pub fn is_own_wallpaper(id: &str) -> bool {
    let hex = |name: &str| name.len() == 16 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    id.split_once('.').is_some_and(|(name, format)| hex(name) && ["png", "jpg", "webp"].contains(&format))
}

/// "" for none.
pub fn is_wallpaper(id: &str) -> bool {
    id.is_empty() || WALLPAPERS.contains(&id) || is_own_wallpaper(id)
}

pub fn parse_wallpapers(raw: &Value) -> Option<Vec<SavedWallpaper>> {
    let mut seen = HashSet::new();
    let read = |each: &Value| {
        let id = each["id"].as_str().filter(|id| is_own_wallpaper(id) && seen.insert((*id).to_owned()))?;
        Some(SavedWallpaper { id: id.to_owned(), name: js::head(&js::squeeze(each["name"].as_str().unwrap_or_default()), MAX_WALLPAPER_NAME) })
    };
    Some(raw.as_array()?.iter().take(MAX_WALLPAPERS).filter_map(read).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_the_pictures_the_server_named() {
        let own = "0123456789abcdef.png";
        let raw = json!([{ "id": own, "name": " My   sea " }, { "id": own, "name": "again" }, { "id": "../secret" }, { "id": "eclipse" }, 4, { "id": "0123456789abcdef.svg" }]);
        let kept = parse_wallpapers(&raw).unwrap();
        assert_eq!(kept, [SavedWallpaper { id: own.to_owned(), name: "My sea".to_owned() }]);
        assert_eq!(parse_wallpapers(&json!({})), None);
        assert!(["", "halo", own].iter().all(|id| is_wallpaper(id)));
        assert!(!["dune", "0123456789ABCDEF.png", "0123456789abcdef.png/x", "/etc/passwd"].iter().any(|id| is_wallpaper(id)));
    }
}
