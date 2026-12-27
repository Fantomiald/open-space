//! What JavaScript did without saying, for the rules of this folder: its white space, and texts counted in UTF-16 units.

use std::hash::{BuildHasher, Hasher, RandomState};

/// What `\s` of a JavaScript regex matches, for a class of ours: Rust's has U+0085 and lacks U+FEFF.
pub const SPACES: &str = r"\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

pub fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.replace(/\s+/g, ' ').trim()`.
pub fn squeeze(text: &str) -> String {
    text.split(is_space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `text.length`.
pub fn len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `Math.round(number)`: a half goes up, below zero too.
pub fn round(number: f64) -> f64 {
    (number + 0.5).floor()
}

/// Where the UTF-16 unit `units` of `text` is, in bytes; the start of its character when it falls inside one.
pub fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (at, c) in text.char_indices() {
        seen += c.len_utf16();
        if seen > units {
            return at;
        }
    }
    text.len()
}

/// A regex written in this code, so one that compiles.
pub fn regex(pattern: &str) -> fancy_regex::Regex {
    fancy_regex::Regex::new(pattern).expect("a pattern of this code")
}

/// `text.slice(from, to)`, both from the start. A cut through an emoji leaves half of it, which a String cannot hold:
/// U+FFFD, as node writes it out.
pub fn slice(text: &str, from: usize, to: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().skip(from).take(to.saturating_sub(from)).collect();
    String::from_utf16_lossy(&units)
}

/// `text.slice(0, length)`.
pub fn head(text: &str, length: usize) -> String {
    // no text has fewer bytes than UTF-16 units
    if text.len() <= length { text.to_owned() } else { slice(text, 0, length) }
}

/// `/^[\w-]{1,max}$/`.
pub fn is_id(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `[...new Set(list)]`: each one once, where it comes first.
pub fn once(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

/// `encodeURIComponent(text)`.
pub fn encode_uri_component(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// Eight random digits of `radix`, for an id that only has to differ from the others (not a secret).
pub fn random_id(radix: u32) -> String {
    // the standard library seeds each of these at random
    let mut bits = RandomState::new().build_hasher().finish();
    let base = u64::from(radix);
    (0..8)
        .filter_map(|_| {
            let digit = char::from_digit((bits % base) as u32, radix);
            bits /= base;
            digit
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_cuts_in_utf16_units() {
        assert_eq!(len("a😀é"), 4);
        assert_eq!(head("a😀b", 3), "a😀");
        assert_eq!(head("a😀b", 2), "a\u{fffd}", "half an emoji, as node writes it out");
        assert_eq!(head("abc", 9), "abc");
    }

    #[test]
    fn trims_the_white_space_of_javascript() {
        assert_eq!(trim("\u{feff}\u{a0} a b \u{2028}\n"), "a b");
        assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
    }

    #[test]
    fn makes_ids_of_the_shape_of_the_old_ones() {
        let ids: std::collections::HashSet<String> = (0..1000).map(|_| random_id(36)).collect();
        assert_eq!(ids.len(), 1000);
        assert!(ids.iter().all(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())));
        assert!(random_id(16).bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
