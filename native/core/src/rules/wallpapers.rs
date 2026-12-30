//! What is shown behind Snowkite (shared/wallpapers.ts).

use super::js;

pub const WALLPAPERS: [&str; 5] = ["eclipse", "ember", "dots", "halo", "haze"];
pub const WALLPAPER_VERSIONS: [&str; 3] = ["auto", "light", "dark"];
pub const MAX_WALLPAPERS: usize = 12;
pub const MAX_WALLPAPER_NAME: usize = 40;
pub const MAX_WALLPAPER_BYTES: u64 = 30 * 1024 * 1024;
/// What the panels let through once a first picture is chosen, in percent.
pub const FIRST_OPACITY: u64 = 60;

pub fn is_built_in_wallpaper(id: &str) -> bool {
    WALLPAPERS.contains(&id)
}

/// The name of a file without its extension.
pub fn wallpaper_name(file: &str) -> String {
    let name = file.rsplit_once('.').map_or(file, |(name, extension)| if extension.is_empty() { file } else { name });
    js::head(js::trim(&js::squeeze(name)), MAX_WALLPAPER_NAME)
}

/// Its address on the server. `small`: as it is offered in the settings.
pub fn wallpaper_path(id: &str, version: &str, dark_theme: bool, small: bool) -> String {
    if !is_built_in_wallpaper(id) {
        return format!("/wallpapers/{id}");
    }
    let version = match version {
        "light" | "dark" => version,
        _ if dark_theme => "dark",
        _ => "light",
    };
    format!("/backdrops/{id}-{version}{}.webp", if small { "-small" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_follows_the_theme_unless_one_version_was_chosen() {
        assert_eq!(wallpaper_path("halo", "auto", true, false), "/backdrops/halo-dark.webp");
        assert_eq!(wallpaper_path("halo", "", false, true), "/backdrops/halo-light-small.webp");
        assert_eq!(wallpaper_path("halo", "light", true, false), "/backdrops/halo-light.webp");
        assert_eq!(wallpaper_path("0123456789abcdef.png", "light", true, true), "/wallpapers/0123456789abcdef.png");
    }

    #[test]
    fn a_picture_is_named_after_its_file() {
        assert_eq!(wallpaper_name(" The  sea.at night.jpeg"), "The sea.at night");
        assert_eq!(wallpaper_name(&format!("{}.png", "a".repeat(60))).len(), MAX_WALLPAPER_NAME);
    }
}
