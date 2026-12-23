//! Triggers, pipelines, cron, scripts: the pure rules of shared/teams.ts, triggers.ts, cron.ts, scripts.ts and
//! automata.ts, one module for each.

/// A function that says whether a text has the shape of a regex of the TypeScript. Its classes are written out: `\w` and
/// `\d` are ASCII there and any alphabet here.
macro_rules! shape {
    ($(#[$meta:meta])* $visibility:vis fn $name:ident = $pattern:literal) => {
        $(#[$meta])*
        $visibility fn $name(text: &str) -> bool {
            static SHAPE: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| crate::lists::js::regex($pattern));
            SHAPE.is_match(text).unwrap_or(false)
        }
    };
}

pub mod automata;
pub mod cron;
pub mod scripts;
pub mod teams;
pub mod triggers;

/// `[...new Set(list)]`.
fn once(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|item| seen.insert(item.clone())).collect()
}
