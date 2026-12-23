//! What JavaScript did with text without saying, for the rules of this folder: its spaces, its trim, its lengths and cuts
//! in UTF-16 units.

/// What `\s` matches and `text.trim()` takes away. Not Rust's own list: that one has U+0085 and not U+FEFF.
pub(super) fn is_space(char: char) -> bool {
    char == '\u{feff}' || (char.is_whitespace() && char != '\u{85}')
}

/// `text.trim()`.
pub(super) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.length`.
pub(super) fn len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, max)`. A cut through an emoji leaves half of it, which a String cannot hold: U+FFFD, as node writes it
/// out.
pub(super) fn cut(text: &str, max: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&units)
}
