//! A long text in Markdown cut short, its code block closed (shared/cut-markdown.ts).

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::js;

const ROOM_FOR_END: usize = 20;

/// The fence open after `line`, `open` being the one open before it; empty when none is.
pub fn fence_after<'a>(open: &'a str, line: &'a str) -> &'a str {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| js::regex("^ {0,3}(`{3,}|~{3,})"));
    let mark = FENCE.captures(line).ok().flatten().and_then(|found| found.get(1)).map_or("", |mark| mark.as_str());
    if open.is_empty() {
        mark
    } else if mark.starts_with(open) && js::trim(line) == mark {
        ""
    } else {
        open
    }
}

/// `text` within `max` UTF-16 units: cut at the end of a line when one is near enough, its open code block closed, and
/// "…" to say it goes on.
pub fn cut_markdown(text: &str, max: usize) -> String {
    if js::len(text) <= max {
        return text.to_owned();
    }
    // the start of the character the limit falls in: never half of one
    let room = &text[..js::byte_at(text, max.saturating_sub(ROOM_FOR_END))];
    let kept = match room.rfind('\n') {
        Some(end) if js::len(&room[..end]) * 2 > js::len(room) => &room[..end],
        _ => room,
    };
    let kept = kept.trim_end_matches(js::is_space);
    let fence = kept.split('\n').fold("", fence_after);
    let closed = if fence.is_empty() { String::new() } else { format!("\n{fence}") };
    format!("{kept}{closed}\n\n…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::js;

    fn numbered(line: impl Fn(usize) -> String) -> String {
        (0..50).map(line).collect::<Vec<_>>().join("\n")
    }

    /// cutMarkdown leaves a text within the limit as it is
    #[test]
    fn leaves_a_short_text() {
        assert_eq!(cut_markdown("short", 100), "short");
        assert_eq!(cut_markdown(&"x".repeat(100), 100), "x".repeat(100));
    }

    /// cutMarkdown stops at the end of a line, says it goes on, and stays within the limit
    #[test]
    fn stops_at_the_end_of_a_line() {
        let cut = cut_markdown(&numbered(|i| format!("line {i}")), 200);
        assert!(js::len(&cut) <= 200);
        assert!(crate::rules::js::regex(r"^line 0\n[\s\S]*\nline \d+\n\n…$").is_match(&cut).unwrap(), "{cut}");
        assert_eq!(cut_markdown(&cut, 200), cut, "a text already cut is not cut again");
    }

    /// cutMarkdown closes the code block it cuts, with its own fence
    #[test]
    fn closes_the_code_block_it_cuts() {
        let code = numbered(|i| format!("const n{i} = {i};"));
        let cut = |text: String| cut_markdown(&text, 300);
        let ends = |text: &str, pattern: &str| assert!(crate::rules::js::regex(pattern).is_match(text).unwrap(), "{text}");
        ends(&cut(format!("Here:\n\n```ts\n{code}\n```\n\nEnd")), r"const n\d+ = \d+;\n```\n\n…$");
        ends(&cut(format!("~~~~\n{code}\n~~~~")), r"\n~~~~\n\n…$");
        ends(&cut(format!("```\na\n```\n\n{code}")), r"const n\d+ = \d+;\n\n…$");
    }

    /// cutMarkdown never splits a character in two
    #[test]
    fn never_splits_a_character() {
        for max in [101, 102] {
            assert!(!cut_markdown(&"😀".repeat(200), max).contains('\u{fffd}'));
        }
    }
}
