//! Runtime configuration, read from environment variables once at startup.
//!   PORT                  port of the server (default 4848)
//!   OFFICE_HOOKS_PORT     the port that only answers webhooks, for a tunnel (default: PORT + 1)
//!   OFFICE_MODS_PORT      the port the mods' pages are served on, each under <mod>.localhost (default: PORT + 2)
//!   OFFICE_ROOTS          folders sessions may run in, separated like PATH (default: the ones chosen in the page, settings.json)
//!   OFFICE_DIR            where sessions and their logs are stored (default: ~/.open-space)
//!   OFFICE_MAX_LIVE       maximum number of claude processes alive at once (default: the one chosen in the page, else 12)
//!   OFFICE_IDLE_MINUTES   a waiting session releases its process after this long (default: 30)
//!   OFFICE_ENV_PASSTHROUGH  extra environment variable names handed to claude (default: none)

use std::path::{Component, Path, PathBuf};

use super::environment::{DELIMITER, Environment, parse_passthrough};
use super::text;

// ponytail: shared/places.ts and shared/paths.ts are not in the shared crate yet: take theirs once they are
const DEFAULT_MAX_LIVE: u64 = 12;

/// "~" is the home, followed by / or, on Windows, \\.
fn expand_home(value: &str, home: &str) -> String {
    match value.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with(['/', '\\']) => format!("{}{rest}", home.strip_suffix(['/', '\\']).unwrap_or(home)),
        _ => value.to_owned(),
    }
}

// ponytail: Number() also reads 0x10, which nobody types for a port or a count
fn positive_integer(raw: &str) -> Option<u64> {
    text::trim(raw).parse::<f64>().ok().filter(|value| value.is_finite() && value.fract() == 0.0 && *value > 0.0).map(|value| value as u64)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub port: u32,
    pub hooks_port: u32,
    pub mods_port: u32,
    /// the folders sessions may run in: OFFICE_ROOTS, or else the user's choice (set at startup from the settings)
    pub roots: Vec<PathBuf>,
    /// set by OFFICE_ROOTS: the page cannot change them
    pub roots_locked: bool,
    /// Snowkite's own folders where sessions may run too, never offered among the user's (the mods)
    pub own_roots: Vec<PathBuf>,
    pub data_dir: PathBuf,
    /// changed with the settings unless OFFICE_MAX_LIVE locks it
    pub max_live: u64,
    /// set by OFFICE_MAX_LIVE: the page cannot change it
    pub max_live_locked: bool,
    /// how long an automaton's run or a pipeline's agent waits for a place among the max_live ones before it fails
    pub seat_wait_ms: u64,
    pub idle_ms: u64,
    pub passthrough: Vec<String>,
}

/// Windows would read "////" as a share of no name. Node reads two separators so only when a server and a share follow:
/// else they are the root of the drive.
#[cfg(windows)]
fn one_root(path: &str) -> &str {
    let separator = |c: char| c == '/' || c == '\\';
    let bare = path.trim_start_matches(separator);
    let separators = path.len() - bare.len();
    let share = separators == 2 && bare.split(separator).filter(|part| !part.is_empty()).nth(1).is_some();
    if separators < 2 || share { path } else { &path[separators - 1..] }
}

/// `path.resolve(path)`: absolute, with no `.` nor `..` left, without following links.
pub fn resolve(path: &str) -> PathBuf {
    #[cfg(windows)]
    let path = one_root(path);
    // only an empty path or a gone working folder fail
    let absolute = std::path::absolute(path).or_else(|_| std::env::current_dir()).unwrap_or_else(|_| PathBuf::from(path));
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }
    resolved
}

/// `exists`: `Path::exists`, or a test's own answer.
pub fn load_config(env: &Environment, home: &str, exists: impl Fn(&Path) -> bool) -> Config {
    let value = |name: &str| env.get(name).map(String::as_str);
    let folder = |typed: &str| resolve(&expand_home(typed, home));
    let roots: Vec<PathBuf> =
        value("OFFICE_ROOTS").unwrap_or_default().split(DELIMITER).map(text::trim).filter(|root| !root.is_empty()).map(folder).filter(|root| exists(root)).collect();
    let number = |name: &str, fallback: u64| value(name).and_then(positive_integer).unwrap_or(fallback);
    let port = |name: &str, fallback: u32| value(name).and_then(positive_integer).map_or(fallback, |port| u32::try_from(port).unwrap_or(u32::MAX));
    let main = port("PORT", 4848);
    Config {
        port: main,
        hooks_port: port("OFFICE_HOOKS_PORT", main.saturating_add(1)),
        mods_port: port("OFFICE_MODS_PORT", main.saturating_add(2)),
        roots_locked: !roots.is_empty(),
        roots,
        own_roots: Vec::new(),
        data_dir: folder(value("OFFICE_DIR").unwrap_or("~/.open-space")),
        max_live: number("OFFICE_MAX_LIVE", DEFAULT_MAX_LIVE),
        max_live_locked: value("OFFICE_MAX_LIVE").and_then(positive_integer).is_some(),
        seat_wait_ms: number("OFFICE_SEAT_WAIT_MINUTES", 120).saturating_mul(60_000),
        idle_ms: number("OFFICE_IDLE_MINUTES", 30).saturating_mul(60_000),
        passthrough: parse_passthrough(value("OFFICE_ENV_PASSTHROUGH")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(pairs: &[(&str, &str)]) -> Config {
        let env = pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        load_config(&env, "/h", |_| true)
    }

    /// has safe defaults: no root until the user chooses some, data outside Documents
    #[test]
    fn has_safe_defaults() {
        let config = load_config(&Environment::new(), "/home/max", Path::exists);
        assert!(config.roots.is_empty() && config.own_roots.is_empty() && !config.roots_locked);
        assert_eq!(config.data_dir, resolve("/home/max/.open-space"));
        assert_eq!((config.port, config.hooks_port, config.mods_port, config.max_live), (4848, 4849, 4850, 12));
        assert_eq!((config.seat_wait_ms, config.idle_ms), (120 * 60_000, 30 * 60_000));
        assert!(config.passthrough.is_empty());
    }

    /// reads roots like PATH, expands ~, makes them absolute, keeps those that exist, and locks them
    #[test]
    fn reads_roots_like_path() {
        let roots = ["~/a", "/srv/b", "/gone", " "].join(&super::super::environment::DELIMITER.to_string());
        let env = Environment::from([("OFFICE_ROOTS".to_string(), roots)]);
        let config = load_config(&env, "/home/max/", |folder| folder != resolve("/gone"));
        assert_eq!(config.roots, [resolve("/home/max/a"), resolve("/srv/b")]);
        assert!(config.roots_locked);
    }

    /// ignores invalid numbers
    #[test]
    fn ignores_invalid_numbers() {
        let config = load(&[("PORT", "abc"), ("OFFICE_MAX_LIVE", "-3"), ("OFFICE_IDLE_MINUTES", "1.5"), ("OFFICE_SEAT_WAIT_MINUTES", "0")]);
        assert_eq!((config.port, config.max_live, config.idle_ms, config.seat_wait_ms), (4848, 12, 30 * 60_000, 120 * 60_000));
        assert_eq!(load(&[("OFFICE_SEAT_WAIT_MINUTES", "30")]).seat_wait_ms, 30 * 60_000);
        // as Number() takes them
        assert_eq!(load(&[("PORT", " 5000\n")]).port, 5000);
        assert_eq!(load(&[("PORT", "inf")]).port, 4848);
    }

    /// locks the number of live sessions when OFFICE_MAX_LIVE is a positive whole number
    #[test]
    fn locks_the_number_of_live_sessions() {
        for (raw, live) in [("8", 8), ("60", 60)] {
            let config = load(&[("OFFICE_MAX_LIVE", raw)]);
            assert_eq!((config.max_live, config.max_live_locked), (live, true));
        }
        for raw in ["", "abc", "-3", "0", "1.5"] {
            let config = load(&[("OFFICE_MAX_LIVE", raw)]);
            assert_eq!((config.max_live, config.max_live_locked), (12, false), "{raw:?}");
        }
        assert!(!load(&[]).max_live_locked);
    }

    /// Node reads two separators as a share only when a server and a share follow.
    #[cfg(windows)]
    #[test]
    fn takes_separators_that_name_no_share_for_the_root_of_the_drive() {
        let root = resolve("\\");
        for (path, rest) in [("//", ""), ("////", ""), (r"\\\\", ""), ("//alone", "alone"), ("////a/b", r"a\b")] {
            assert_eq!(resolve(path), root.join(rest), "{path}");
        }
        assert_eq!(resolve(r"\\host\share\x").to_str(), Some(r"\\host\share\x"));
        assert_eq!(resolve("//host/share/x").to_str(), Some(r"\\host\share\x"));
    }

    #[test]
    fn resolves_as_node_does() {
        if cfg!(windows) {
            return;
        }
        for (path, resolved) in [("/a/./b/../c/", "/a/c"), ("//a//b", "/a/b"), ("/../..", "/")] {
            assert_eq!(resolve(path).to_str(), Some(resolved), "{path}");
        }
        assert_eq!(resolve("x/y"), std::env::current_dir().unwrap().join("x/y"));
        assert_eq!(resolve(""), std::env::current_dir().unwrap());
    }
}
