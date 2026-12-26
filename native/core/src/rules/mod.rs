//! The pure functions of `shared/` the page uses: lists, tags, search, shortcuts and the rest.
//!
//! Each file is the Rust of the TypeScript file of the same name. Nothing here reads a clock, a time zone or a disk: they
//! are given. Lengths, cuts and the places found in a text count UTF-16 units, as JavaScript does: [`js::byte_at`] gives
//! the byte of a place.
//!
//! `languageOf` and `localeOf` (`shared/i18n.ts`) are with the words, in [`crate::words`].

/// A function that says whether a text has the shape of a regex of the TypeScript. Its classes are written out: `\w` and
/// `\d` are ASCII there and any alphabet here.
macro_rules! shape {
    ($(#[$meta:meta])* $visibility:vis fn $name:ident = $pattern:literal) => {
        $(#[$meta])*
        $visibility fn $name(text: &str) -> bool {
            static SHAPE: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| $crate::rules::js::regex($pattern));
            SHAPE.is_match(text).unwrap_or(false)
        }
    };
}

pub mod app_preferences;
pub mod cache;
pub mod capabilities;
pub mod cron;
pub mod custom_command;
pub mod custom_style;
pub mod cut_markdown;
pub mod cuts;
pub mod dashboard_grid;
pub mod dashboards;
pub mod dictation;
pub mod file_mentions;
pub mod folders;
pub mod git;
pub mod js;
pub mod list_sections;
pub mod machines;
pub mod mentions;
pub mod mods;
pub mod paths;
pub mod pending;
pub mod places;
pub mod plain_formats;
pub mod providers;
pub mod rail;
pub mod redact;
pub mod scripts;
pub mod search;
pub mod session_names;
pub mod shortcuts;
pub mod simulator;
pub mod simulator_app;
pub mod simulator_settings;
pub mod tag_rules;
pub mod tags;
pub mod teams;
pub mod tools;
pub mod triggers;
pub mod usage;
pub mod worktrees;

/// A name usable as an environment variable: `^[A-Za-z_][A-Za-z0-9_]{0,99}$` (`isSecretName`, shared/secrets.ts).
fn is_secret_name(name: &str) -> bool {
    name.len() <= 100 && name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Each one once, where it comes first (`[...new Set(list)]`).
pub(crate) fn once(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

// What a tool call or a permission request shows is written by the server (shared/activity.ts): the window draws the
// text it is given.
// not carried: keeps the useful part of the usual tools and never throws on odd input
// because: the server writes the detail of a tool call
// not carried: shows commands relative to the session folder, in full
// because: the server writes the detail of a tool call
// not carried: clips a long tool input
// because: the server writes the detail of a tool call
// not carried: cuts nothing and adds no ellipsis as asked
// because: the server writes the detail of a tool call
// not carried: rewrites nothing as asked
// because: the server writes the detail of a tool call
