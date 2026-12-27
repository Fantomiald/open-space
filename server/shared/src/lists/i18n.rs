//! The languages Snowkite speaks (shared/i18n.ts). The page and the server each keep their own words; the language itself
//! is a setting, guessed from the browser until the user picks one.

use crate::types::Language;

pub const LANGUAGES: [Language; 2] = [Language::Fr, Language::En];

pub fn is_language(value: &str) -> bool {
    LANGUAGES.iter().any(|language| language.as_str() == value)
}

/// The first of the browser's languages that Snowkite speaks (navigator.languages), English when none.
pub fn language_of(tags: &[impl AsRef<str>]) -> Language {
    let primary = tags.iter().map(|tag| tag.as_ref().to_lowercase().split('-').next().unwrap_or_default().to_owned());
    primary.filter(|tag| is_language(tag)).map(|tag| Language::from(tag.as_str())).next().unwrap_or(Language::En)
}

/// The locale dates and numbers are written in.
pub fn locale_of(language: &Language) -> &'static str {
    if *language == Language::Fr { "fr-FR" } else { "en-US" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_the_first_language_it_knows() {
        assert_eq!(language_of(&["de-DE", "FR-ca", "en"]), Language::Fr);
        assert_eq!(language_of(&["en-GB"]), Language::En);
        assert_eq!(language_of(&["de"]), Language::En);
        assert_eq!(language_of(&[] as &[&str]), Language::En);
        assert!(is_language("fr") && !is_language("de") && !is_language("FR"));
        assert_eq!((locale_of(&Language::Fr), locale_of(&Language::En)), ("fr-FR", "en-US"));
    }
}
