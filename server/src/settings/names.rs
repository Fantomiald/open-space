//! The name of a new session and its draft title (server/names.ts).

use std::collections::HashSet;

use crate::base::text;

pub fn pick_session_name(taken: &HashSet<String>) -> String {
    (1..).map(|number| format!("Session {number}")).find(|name| !taken.contains(name)).expect("a free number")
}

const DRAFT_MAX: usize = 30;

/// JavaScript's `\s`.
pub(super) fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

pub fn draft_title(prompt: &str) -> String {
    let tidy = |line: &str| line.split(is_space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let Some(line) = prompt.split('\n').map(tidy).find(|line| !line.is_empty()) else { return String::new() };
    let units: Vec<u16> = line.encode_utf16().collect();
    let cut = if units.len() <= DRAFT_MAX {
        line
    } else {
        let space = units[..=DRAFT_MAX].iter().rposition(|&unit| unit == u16::from(b' ')).filter(|&at| at > DRAFT_MAX / 2);
        let cut = text::slice(&line, 0, Some(space.unwrap_or(DRAFT_MAX) as i64));
        format!("{}…", cut.trim_end_matches(|c: char| is_space(c) || ",.;:!?-".contains(c)))
    };
    // `charAt(0)` is half of a character outside the first plane, which no capital changes
    match cut.chars().next() {
        Some(first) if first.len_utf16() == 1 => first.to_uppercase().chain(cut.chars().skip(1)).collect(),
        _ => cut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// takes the first words of the first message, with a capital
    #[test]
    fn takes_the_first_words_with_a_capital() {
        assert_eq!(draft_title("salut ca va tu fais quoi"), "Salut ca va tu fais quoi");
    }

    /// cuts a long message on a word, under 30 characters
    #[test]
    fn cuts_a_long_message_on_a_word() {
        let title = draft_title("refais le readme avec les nouvelles captures et le logo");
        assert_eq!(title, "Refais le readme avec les…");
        assert!(title.chars().count() <= 31);
    }

    /// keeps the first line and its spaces tidy
    #[test]
    fn keeps_the_first_line_tidy() {
        assert_eq!(draft_title("\n  fix   the build\nthen ship it"), "Fix the build");
    }

    /// cuts a word with no space in it
    #[test]
    fn cuts_a_word_with_no_space() {
        assert_eq!(draft_title(&"x".repeat(40)), format!("X{}…", "x".repeat(29)));
    }

    /// gives nothing for an empty message
    #[test]
    fn gives_nothing_for_an_empty_message() {
        assert_eq!(draft_title("  \n "), "");
    }

    // every expected value here was printed by node
    #[test]
    fn cuts_and_capitalises_as_javascript_does() {
        for (prompt, title) in [
            ("abcdefghij klmnopq, rstuvwxyz0123456789", "Abcdefghij klmnopq…"),
            ("ab cdefghijklmnopqrstuvwxyz0123456789", "Ab cdefghijklmnopqrstuvwxyz012…"),
            ("éàç\u{feff}\u{a0}ok\r", "Éàç ok"),
            ("ßig", "SSig"),
            ("😀 ok", "😀 ok"),
            ("𝐚bc", "𝐚bc"),
        ] {
            assert_eq!(draft_title(prompt), title, "{prompt:?}");
        }
    }

    #[test]
    fn names_a_session_with_the_first_free_number() {
        let taken = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<std::collections::HashSet<_>>();
        assert_eq!(pick_session_name(&taken(&[])), "Session 1");
        assert_eq!(pick_session_name(&taken(&["Session 1", "Session 3"])), "Session 2");
    }
}
