//! The server's texts in both languages: errors, notes in the thread, notifications, the instructions given to new
//! agents. They are written by scripts/convert-server-words.ts from server/i18n/.
//!
//! `st()` is read when a text is made, so that a change of the setting is followed: `st().sessions.closing`, and for a
//! text with parameters `(st().sessions.too_many)(12.0)`.

#[cfg(test)]
mod compare;
mod en;
mod fr;
mod words;

pub use en::EN;
pub use fr::FR;
pub use words::*;

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether English was chosen. One for the server, as `st` is in the old one: a slow read sent to another thread makes
/// its errors in that language too.
#[cfg(not(test))]
fn english<T>(ask: impl FnOnce(&AtomicBool) -> T) -> T {
    static ENGLISH: AtomicBool = AtomicBool::new(false);
    ask(&ENGLISH)
}

/// In the tests, one for each thread, so that a test that chooses English changes nothing for the others.
#[cfg(test)]
fn english<T>(ask: impl FnOnce(&AtomicBool) -> T) -> T {
    thread_local!(static ENGLISH: AtomicBool = const { AtomicBool::new(false) });
    ENGLISH.with(ask)
}

/// The texts in the language of the settings: French when nothing was chosen (and in the tests).
pub fn st() -> &'static ServerDictionary {
    if english(|english| english.load(Ordering::Relaxed)) { &EN } else { &FR }
}

/// Follows `Preferences.language`: "en", or French for anything else.
pub fn set_server_language(language: &str) {
    english(|english| english.store(language == "en", Ordering::Relaxed));
}

/// `value.toFixed(2)`: Rust rounds a half to the even digit, JavaScript away from zero.
fn to_fixed2(value: f64) -> String {
    // the only numbers halfway between two hundredths that a float holds exactly are the odd eighths
    let halfway = (value * 8.0).fract() == 0.0 && (value * 4.0).fract() != 0.0;
    let value = match (halfway, value > 0.0) {
        (false, _) => value,
        (true, true) => value.next_up(),
        (true, false) => value.next_down(),
    };
    format!("{value:.2}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    use super::*;

    #[test]
    fn french_until_english_is_chosen() {
        assert_eq!(st().terminal.failed, "Le terminal ne s’ouvre pas.");
        set_server_language("en");
        assert_eq!(st().terminal.failed, "The terminal won’t open.");
        assert_eq!((st().terminal.too_many)(4.0), "A session has at most 4 terminals.");
        set_server_language("de");
        assert_eq!(st().terminal.failed, "Le terminal ne s’ouvre pas.");
    }

    #[test]
    fn a_text_is_found_by_the_key_the_old_server_reads_it_with() {
        assert_eq!(st().forges.news.get("checksFailed"), Some("checks en échec"));
        assert_eq!(st().forges.news.get("nothing"), None);
    }

    /// What Node makes of server/i18n/: every key of both languages, with the arguments it was given. `None` where there
    /// is no Node or no old server to ask, which CI may not be.
    fn node_texts() -> Option<serde_json::Value> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let run = Command::new("node").arg(root.join("scripts/convert-server-words.ts")).arg("--values").output();
        match run {
            Ok(output) if output.status.success() => Some(serde_json::from_slice(&output.stdout).expect("the script prints JSON")),
            Ok(output) if root.join("server/i18n/fr.ts").exists() => panic!("{}", String::from_utf8_lossy(&output.stderr)),
            _ => {
                assert!(std::env::var_os("CI").is_none(), "Node and server/i18n/ are needed to compare the texts");
                eprintln!("no Node or no server/i18n/: the texts were not compared");
                None
            }
        }
    }

    #[test]
    fn every_text_is_the_one_node_gives() {
        let Some(node) = node_texts() else { return };
        for (language, words) in [("fr", &fr::FR), ("en", &en::EN)] {
            let texts = node[language].as_array().expect("a list of texts");
            let mut keys = BTreeSet::new();
            let mut differ = Vec::new();
            for text in texts {
                let key = text["key"].as_str().expect("a key");
                keys.insert(key);
                let ours = compare::text(words, key, &text["args"]);
                if ours.as_deref() != text["value"].as_str() {
                    differ.push(format!("{key} {}\n  node: {}\n  rust: {ours:?}", text["args"], text["value"]));
                }
            }
            assert!(differ.is_empty(), "{language}: {} texts differ, the first:\n{}", differ.len(), differ[..differ.len().min(5)].join("\n"));
            assert_eq!(keys, compare::KEYS.iter().copied().collect(), "{language}: not the same keys");
        }
    }
}
