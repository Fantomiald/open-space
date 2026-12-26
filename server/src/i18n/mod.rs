//! The server's texts in both languages: errors, notes in the thread, notifications, the instructions given to new
//! agents. en.rs and fr.rs hold them, words.rs their shape: a text is changed in all three at once.
//!
//! `st()` is read when a text is made, so that a change of the setting is followed: `st().sessions.closing`, and for a
//! text with parameters `(st().sessions.too_many)(12.0)`.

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
    fn a_text_is_found_by_its_key() {
        assert_eq!(st().forges.news.get("checksFailed"), Some("checks en échec"));
        assert_eq!(st().forges.news.get("nothing"), None);
    }
}
