//! The words of the interface in French and English, made from `src/i18n` by `native/tools/convert-words.ts`: change the
//! texts there and run it again (the tests here fail while the Rust is behind).
//!
//! `t()` is read each time something is drawn, so that a change of language shows at the next frame:
//! `t().common.copied`, and for a text with parameters `(t().common.since)("2h")`. Whoever hears the preferences calls
//! `follow` with the user's choice, at the start too; until then the words are French, as in the page's tests.

#[cfg(test)]
mod compare;
mod en;
mod fr;
mod system;
// every group and text of the page, in its words
#[allow(clippy::module_inception)]
mod words;

pub use words::*;

/// Read by the texts of fr.rs and en.rs.
const WINDOWS: bool = cfg!(windows);

/// The same texts for a server in WSL.
#[cfg(windows)]
#[allow(clippy::duplicate_mod)]
#[path = "."]
mod in_wsl {
    use super::*;

    const WINDOWS: bool = false;

    #[path = "en.rs"]
    pub mod en;
    #[path = "fr.rs"]
    pub mod fr;
}

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether English is shown.
#[cfg(not(any(test, feature = "language-per-thread")))]
fn english<T>(ask: impl FnOnce(&AtomicBool) -> T) -> T {
    static ENGLISH: AtomicBool = AtomicBool::new(false);
    ask(&ENGLISH)
}

/// In the tests, one for each thread, so that a test that chooses English changes nothing for the others.
#[cfg(any(test, feature = "language-per-thread"))]
fn english<T>(ask: impl FnOnce(&AtomicBool) -> T) -> T {
    thread_local!(static ENGLISH: AtomicBool = const { AtomicBool::new(false) });
    ENGLISH.with(ask)
}

/// The language shown from now on: the user's choice (`Preferences.language`), else the system's.
pub fn follow(choice: Option<&str>) {
    let system: Vec<&str> = system::languages().iter().map(String::as_str).collect();
    follow_among(choice, &system);
}

/// As the page does it (`languageOf`, shared/i18n.ts): the first system language that is spoken, English when none.
fn follow_among(choice: Option<&str>, system: &[&str]) {
    let spoken = |tag: &str| ["fr", "en"].into_iter().find(|language| tag.split('-').next().is_some_and(|primary| primary.eq_ignore_ascii_case(language)));
    let language = choice.filter(|&chosen| chosen == "fr" || chosen == "en").or_else(|| system.iter().find_map(|tag| spoken(tag))).unwrap_or("en");
    english(|english| english.store(language == "en", Ordering::Relaxed));
}

/// "fr" or "en".
pub fn language() -> &'static str {
    if english(|english| english.load(Ordering::Relaxed)) { "en" } else { "fr" }
}

/// The locale dates and numbers are written in.
pub fn locale() -> &'static str {
    if language() == "fr" { "fr-FR" } else { "en-US" }
}

/// To be called before the window opens.
pub fn server_is_in_wsl() {
    IN_WSL.store(true, Ordering::Relaxed);
}

static IN_WSL: AtomicBool = AtomicBool::new(false);

/// Not `cfg!(windows)`: the window may be there and its server in WSL.
pub fn server_on_windows() -> bool {
    cfg!(windows) && !IN_WSL.load(Ordering::Relaxed)
}

/// The texts in the language shown.
pub fn t() -> &'static Dictionary {
    #[cfg(windows)]
    if !server_on_windows() {
        return if language() == "fr" { &in_wsl::fr::FR } else { &in_wsl::en::EN };
    }
    if language() == "fr" { &fr::FR } else { &en::EN }
}

/// "1 session", "3 sessions": the singular for what the language counts as one (0 too in French).
fn plural(count: f64, one: &str, many: &str) -> String {
    let single = if language() == "fr" { count.abs() < 2.0 } else { count.abs() == 1.0 };
    format!("{count} {}", if single { one } else { many })
}

/// `Math.round`: a half goes up, below zero too.
fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// A name in the middle of a sentence: without its capital, unless it is an acronym.
fn uncapped(kind: &str) -> String {
    let mut chars = kind.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => first.to_lowercase().chain(kind.chars().skip(1)).collect(),
        _ => kind.to_owned(),
    }
}

/// Several of them, in French: its first word says so.
fn plural_first(kind: &str) -> String {
    let end = kind.find(char::is_whitespace).unwrap_or(kind.len());
    let (first, rest) = kind.split_at(end);
    if first.is_empty() || first.ends_with(['s', 'x', 'z']) { kind.to_owned() } else { format!("{first}s{rest}") }
}

/// Several of them, in English: its last word says so.
fn plural_last(kind: &str) -> String {
    if kind.is_empty() || kind.ends_with('s') { kind.to_owned() } else { format!("{kind}s") }
}

/// `String(value).padStart(2, '0')`: the seconds after the minutes.
fn two_digits(value: f64) -> String {
    format!("{:0>2}", value)
}

/// `value.toLocaleString(language)`: thousands apart, three decimals at most.
fn grouped(value: f64, language: &str) -> String {
    let (thousands, decimal) = if language == "fr" { ('\u{202f}', ',') } else { (',', '.') };
    let written = format!("{:.3}", (value.abs() * 1000.0).round() / 1000.0);
    let written = written.trim_end_matches('0').trim_end_matches('.');
    let (whole, fraction) = written.split_once('.').map_or((written, None), |(whole, fraction)| (whole, Some(fraction)));
    let mut out = String::from(if value < 0.0 { "-" } else { "" });
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            out.push(thousands);
        }
        out.push(digit);
    }
    if let Some(fraction) = fraction {
        out.push(decimal);
        out.push_str(fraction);
    }
    out
}

/// `Intl.NumberFormat` with the compact notation and one decimal at most: "1,3 M" in French, "1.3M" in English.
fn compact(count: f64, locale: &str) -> String {
    let french = locale.starts_with("fr");
    let units = if french { ["", "\u{a0}k", "\u{a0}M", "\u{a0}Md", "\u{a0}Bn"] } else { ["", "K", "M", "B", "T"] };
    let tenth = |value: f64| (value * 10.0).round() / 10.0;
    let mut value = count.abs();
    let mut unit = 0;
    while unit + 1 < units.len() && tenth(value) >= 1000.0 {
        value /= 1000.0;
        unit += 1;
    }
    let number = tenth(value).to_string();
    let number = if french { number.replace('.', ",") } else { number };
    format!("{}{number}{}", if count < 0.0 { "-" } else { "" }, units[unit])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::process::Command;

    use super::*;

    #[test]
    fn french_until_a_language_is_followed() {
        assert_eq!((language(), locale()), ("fr", "fr-FR"));
        assert_eq!(t().common.copied, "Copié");
    }

    #[cfg(windows)]
    #[test]
    fn with_a_server_in_wsl_the_folders_are_written_as_on_linux() {
        for (windows, wsl) in [(&en::EN, &in_wsl::en::EN), (&fr::FR, &in_wsl::fr::FR)] {
            assert!(windows.settings.folders.other_placeholder.starts_with("C:"));
            assert!(wsl.settings.folders.other_placeholder.starts_with('/'));
        }
    }

    #[test]
    fn the_users_choice_comes_before_the_systems_and_changes_at_once() {
        follow_among(Some("en"), &["fr-FR"]);
        assert_eq!((language(), locale(), t().common.copied), ("en", "en-US", "Copied"));
        follow_among(Some("fr"), &["en-US"]);
        assert_eq!(t().common.copied, "Copié");
    }

    #[test]
    fn without_a_choice_the_first_system_language_that_is_spoken_else_english() {
        // the cases of languageOf (shared/i18n.ts), which the page follows
        for (system, spoken) in [(&["fr-CA", "en-US"][..], "fr"), (&["de-DE", "FR"], "fr"), (&["en-GB"], "en"), (&["de-DE", "it"], "en"), (&[], "en")] {
            follow_among(None, system);
            assert_eq!(language(), spoken, "{system:?}");
        }
    }

    #[test]
    fn a_choice_that_is_no_language_of_ours_falls_back_to_the_system() {
        follow_among(Some("de"), &["fr-FR"]);
        assert_eq!(language(), "fr");
        follow_among(Some(""), &["de-DE"]);
        assert_eq!(language(), "en");
    }

    #[test]
    fn a_table_is_read_by_its_key() {
        assert_eq!(t().common.quota.windows.get("five_hour"), Some("5 heures"));
        assert_eq!(t().common.quota.windows.get("nothing"), None);
    }

    #[test]
    fn what_each_system_says_of_its_languages_is_read() {
        let mac = "(\n    \"fr-FR\",\n    \"en-GB\",\n    ja\n)\n";
        assert_eq!(system::from_defaults(mac), ["fr-FR", "en-GB", "ja"]);
        let windows = "\r\nHKEY_CURRENT_USER\\Control Panel\\International\\User Profile\r\n    Languages    REG_MULTI_SZ    fr-FR\\0en-US\r\n\r\n";
        assert_eq!(system::from_registry(windows), ["fr-FR", "en-US"]);
        let env = |pairs: &'static [(&str, &str)]| move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned());
        assert_eq!(system::from_environment(env(&[("LANG", "fr_FR.UTF-8")])), ["fr-FR"]);
        assert_eq!(system::from_environment(env(&[("LANGUAGE", "de:fr_BE"), ("LANG", "en_US.UTF-8")])), ["de", "fr-BE", "en-US"]);
        assert_eq!(system::from_environment(env(&[("LC_ALL", "fr_FR"), ("LC_MESSAGES", "en_US")])), ["fr-FR"]);
        assert_eq!(system::from_environment(env(&[("LANG", "C"), ("LANGUAGE", "fr")])), [""; 0]);
        assert_eq!(system::from_environment(env(&[])), [""; 0]);
    }

    /// What the converter prints; it needs Node and the packages of `npm ci`.
    fn converter(asked: &str) -> Vec<u8> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/convert-words.ts");
        let run = Command::new("node").arg(script).arg(asked).output().expect("Node is needed to compare the texts");
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        run.stdout
    }

    #[test]
    fn the_rust_is_not_behind_the_page() {
        converter("--check");
    }

    #[test]
    fn every_text_is_the_one_node_gives() {
        let node: serde_json::Value = serde_json::from_slice(&converter("--values")).expect("the script prints JSON");
        for (language, words) in [("fr", &fr::FR), ("en", &en::EN)] {
            follow_among(Some(language), &[]);
            let texts = node[language].as_array().expect("a list of texts");
            let mut keys = BTreeSet::new();
            let mut differ = Vec::new();
            for text in texts {
                let key = text["key"].as_str().expect("a key");
                keys.insert(key);
                let ours = compare::value(words, key, &text["args"]);
                if ours.as_ref() != Some(&text["value"]) {
                    differ.push(format!("{key} {}\n  node: {}\n  rust: {ours:?}", text["args"], text["value"]));
                }
            }
            assert!(differ.is_empty(), "{language}: {} texts differ, the first:\n{}", differ.len(), differ[..differ.len().min(5)].join("\n"));
            assert_eq!(keys, compare::KEYS.iter().copied().collect(), "{language}: not the same keys");
        }
    }
}
