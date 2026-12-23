//! The order of `localeCompare`: without accents and case first, then accents, then lowercase before uppercase; numbers
//! by value when asked. Right for the Latin letters, ASCII signs and digits a file or a name is made of.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// `a.localeCompare(b)`.
pub fn compare(a: &str, b: &str) -> Ordering {
    Key::of(a, false).cmp(&Key::of(b, false))
}

/// `a.localeCompare(b, undefined, { numeric: true })`: "file2" before "file10".
pub fn compare_numeric(a: &str, b: &str) -> Ordering {
    Key::of(a, true).cmp(&Key::of(b, true))
}

/// `a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })`: accents and case make no difference.
pub fn compare_numeric_base(a: &str, b: &str) -> Ordering {
    Key::of(a, true).letters.cmp(&Key::of(b, true).letters)
}

/// What a text is compared by, one after the other: its letters, then its accents, then its capitals.
#[derive(PartialEq, Eq, PartialOrd, Ord, Default)]
struct Key {
    letters: Vec<Letter>,
    accents: Vec<Vec<u32>>,
    capitals: Vec<bool>,
}

/// The variants are in the order they sort in.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Letter {
    Space(char),
    /// its rank among the signs of ASCII, then its code point for another one
    Sign(u32, u32),
    /// how many digits, then the digits: by value once the leading zeros are gone
    Number(usize, String),
    Other(char),
}

/// The ASCII signs as `localeCompare` orders them.
const SIGNS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
/// The accent of a letter written as another one with a difference (`œ` as `oe`): after every true accent.
const VARIANT: u32 = u32::MAX;

fn sign(c: char) -> Option<u32> {
    SIGNS.find(c).map(|at| at as u32 * 4)
}

/// Where a sign sorts: the dashes beside the hyphen, the currencies after `$`, any other sign or an emoji just before it.
fn other_sign(c: char) -> Letter {
    let beside = |ascii, offset: i32| sign(ascii).expect("a sign of ASCII").saturating_add_signed(offset);
    match c {
        '–' => Letter::Sign(beside('-', 1), 0),
        '\u{2014}' => Letter::Sign(beside('-', 2), 0),
        '¢'..='¥' | '\u{20a0}'..='\u{20c0}' => Letter::Sign(beside('$', 1), u32::from(c)),
        _ => sign(c).map_or(Letter::Sign(beside('$', -1), u32::from(c)), |rank| Letter::Sign(rank, 0)),
    }
}

impl Key {
    fn push(&mut self, letter: Letter, accent: Option<u32>, capital: bool) {
        self.letters.push(letter);
        self.accents.push(accent.into_iter().collect());
        self.capitals.push(capital);
    }

    fn of(text: &str, numeric: bool) -> Self {
        let mut key = Self::default();
        let mut characters = text.nfd().peekable();
        while let Some(c) = characters.next() {
            let capital = c.is_uppercase();
            // letters and signs that are two, or a variant of another one
            let written_as = match c {
                'ß' | 'ẞ' => "ss",
                'œ' | 'Œ' => "oe",
                'æ' | 'Æ' => "ae",
                'ø' | 'Ø' => "o",
                'đ' | 'Đ' => "d",
                'ł' | 'Ł' => "l",
                '…' => "...",
                '‘' | '’' => "'",
                '“' | '”' => "\"",
                _ => "",
            };
            if !written_as.is_empty() {
                for (index, other) in written_as.chars().enumerate() {
                    let letter = if other.is_alphabetic() { Letter::Other(other) } else { other_sign(other) };
                    key.push(letter, (index == 0).then_some(VARIANT), capital);
                }
            } else if is_combining_mark(c) {
                // the acute accent sorts before the grave one
                let accent = if c == '\u{301}' { 0x2ff } else { u32::from(c) };
                if let Some(accents) = key.accents.last_mut() {
                    accents.push(accent);
                }
            } else if c.is_whitespace() {
                key.push(Letter::Space(c), None, false);
            } else if c.is_ascii_digit() {
                let mut digits = String::from(c);
                while let Some(next) = characters.next_if(|next| numeric && next.is_ascii_digit()) {
                    digits.push(next);
                }
                let digits = if numeric { digits.trim_start_matches('0') } else { &digits };
                key.push(Letter::Number(digits.len(), digits.to_owned()), None, false);
            } else if c.is_alphanumeric() {
                key.push(Letter::Other(c.to_lowercase().next().unwrap_or(c)), None, capital);
            } else {
                key.push(other_sign(c), None, false);
            }
        }
        key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the words, then node 24's own `[...words].sort(...)` for each way of comparing
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        "b", "a", "A", "á", "Á", "ab", "a b", "a-b", "a_b", "a.b", "a1", "a2", "a10", "a01", "a001", "1", "10", "2", ".env", "_x", "-x", "(x)", "[x]", "@x", "#x", "~x", "$x",
        "+x", " x", "x", "é", "e", "f", "E", "zèbre", "zebre", "Zebra", "œuvre", "oeuvre", "of", "ø", "o", "p", "ß", "ss", "st", "æ", "ae", "af", "ça", "ca", "cb", "côte",
        "cote", "coté", "côté", "file.ts", "file.test.ts", "file-2.ts", "file10.ts", "file2.ts", "README.md", "readme.md", "v1.9.0", "v1.10.0", "α", "я", "漢", "Ω", "€", "£",
        "\u{2014}", "…", "’", "'", "\"", "naïve", "naive", "Naive", "!", "?", ",", ";", ":", "{", "}", "*", "/", "\\", "&", "%", "`", "^", "<", "=", ">", "|", "è", "ê", "ë",
        "Đ", "đ", "d", "e2", "Œ", "Æ", "ẞ", "📁", "A1", "a 1", "“x", "–x", "%20", "[1]", "a (2)", "Ł", "l",
    ];
    #[rustfmt::skip]
    const PLAIN: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "'", "’", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "10", "2", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a001", "a01",
        "a1", "A1", "a10", "a2", "ab", "ae", "æ", "Æ", "af", "b", "ca", "ça", "cb", "cote", "coté", "côte", "côté", "d", "đ", "Đ", "e", "E", "é", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file10.ts", "file2.ts", "l", "Ł", "naive", "Naive", "naïve", "o", "ø", "Œ", "oeuvre", "œuvre", "of", "p", "readme.md",
        "README.md", "ss", "ß", "ẞ", "st", "v1.10.0", "v1.9.0", "x", "Zebra", "zebre", "zèbre", "α", "Ω", "я", "漢",
    ];
    #[rustfmt::skip]
    const NUMERIC: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "'", "’", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "2", "10", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a1", "a01",
        "a001", "A1", "a2", "a10", "ab", "ae", "æ", "Æ", "af", "b", "ca", "ça", "cb", "cote", "coté", "côte", "côté", "d", "đ", "Đ", "e", "E", "é", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file2.ts", "file10.ts", "l", "Ł", "naive", "Naive", "naïve", "o", "ø", "Œ", "oeuvre", "œuvre", "of", "p", "readme.md",
        "README.md", "ss", "ß", "ẞ", "st", "v1.9.0", "v1.10.0", "x", "Zebra", "zebre", "zèbre", "α", "Ω", "я", "漢",
    ];
    #[rustfmt::skip]
    const BASE: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "’", "'", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "2", "10", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a1", "a01",
        "a001", "A1", "a2", "a10", "ab", "æ", "ae", "Æ", "af", "b", "ça", "ca", "cb", "côte", "cote", "coté", "côté", "Đ", "đ", "d", "é", "e", "E", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file2.ts", "file10.ts", "Ł", "l", "naïve", "naive", "Naive", "ø", "o", "Œ", "œuvre", "oeuvre", "of", "p", "README.md",
        "readme.md", "ß", "ss", "ẞ", "st", "v1.9.0", "v1.10.0", "x", "Zebra", "zèbre", "zebre", "α", "Ω", "я", "漢",
    ];

    fn sorted(by: fn(&str, &str) -> Ordering) -> Vec<&'static str> {
        let mut words = WORDS.to_vec();
        words.sort_by(|a, b| by(a, b));
        words
    }

    #[test]
    fn sorts_as_locale_compare_does() {
        assert_eq!(sorted(compare), PLAIN);
    }

    #[test]
    fn sorts_numbers_by_value_when_asked() {
        assert_eq!(sorted(compare_numeric), NUMERIC);
    }

    #[test]
    fn sorts_files_without_minding_accents_and_case() {
        assert_eq!(sorted(compare_numeric_base), BASE);
    }

    #[test]
    fn says_which_are_the_same() {
        use Ordering::{Equal, Greater, Less};
        for (a, b, plain, numeric, base) in [
            ("a", "A", Less, Less, Equal),
            ("a", "á", Less, Less, Equal),
            ("a1", "a01", Greater, Equal, Equal),
            ("e\u{301}", "é", Equal, Equal, Equal),
            ("", "a", Less, Less, Less),
            ("A", "á", Less, Less, Equal),
            ("ab", "Aa", Greater, Greater, Greater),
            ("cote", "côte", Less, Less, Equal),
            ("côte", "coté", Greater, Greater, Equal),
            ("a b", "ab", Less, Less, Less),
            ("10.2", "10.10", Greater, Less, Less),
            ("2.1.9", "2.1.10", Greater, Less, Less),
            ("œ", "oe", Greater, Greater, Equal),
            ("ß", "ss", Greater, Greater, Equal),
            ("æ", "ae", Greater, Greater, Equal),
        ] {
            assert_eq!((compare(a, b), compare_numeric(a, b), compare_numeric_base(a, b)), (plain, numeric, base), "{a:?} {b:?}");
            assert_eq!(compare(b, a), plain.reverse(), "{b:?} {a:?}");
        }
    }
}
