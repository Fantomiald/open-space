//! A Markdown text cut to a length, without leaving a code block open (shared/cut-markdown.ts).

use super::js;

/// Room kept for the closing fence and the mark that it goes on.
const ROOM_FOR_END: usize = 20;

/// The text within `max` UTF-16 units: cut at the end of a line, its code block closed, and said to go on.
pub fn cut_markdown(text: &str, max: usize) -> String {
    if js::len(text) <= max {
        return text.to_owned();
    }
    let room_for = max.saturating_sub(ROOM_FOR_END);
    let mut units = 0;
    let room: String = text
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= room_for
        })
        .collect();
    let kept = match room.rfind('\n') {
        Some(end) if js::len(&room[..end]) > js::len(&room) / 2 => &room[..end],
        _ => &room,
    }
    .trim_end();
    let fence = kept.split('\n').fold(String::new(), fence_after);
    let close = if fence.is_empty() { String::new() } else { format!("\n{fence}") };
    format!("{kept}{close}\n\n…")
}

/// The fence of the code block still open after `line` ("": none), from the one open before it.
fn fence_after(open: String, line: &str) -> String {
    // up to 3 spaces, then 3 backticks or tildes or more
    let start = line.trim_start_matches(' ');
    let mark = match start.chars().next() {
        Some(fence @ ('`' | '~')) if line.len() - start.len() <= 3 => &start[..start.len() - start.trim_start_matches(fence).len()],
        _ => "",
    };
    let mark = if mark.len() >= 3 { mark } else { "" };
    if open.is_empty() {
        mark.to_owned()
    } else if mark.starts_with(&open) && line.trim() == mark {
        String::new()
    } else {
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(line: impl Fn(usize) -> String) -> String {
        (0..50).map(line).collect::<Vec<_>>().join("\n")
    }

    /// cutMarkdown leaves a text within the limit as it is
    #[test]
    fn leaves_a_short_text_as_it_is() {
        assert_eq!(cut_markdown("short", 100), "short");
        assert_eq!(cut_markdown(&"x".repeat(100), 100), "x".repeat(100));
    }

    /// cutMarkdown stops at the end of a line, says it goes on, and stays within the limit
    #[test]
    fn stops_at_the_end_of_a_line() {
        let cut = cut_markdown(&lines(|i| format!("line {i}")), 200);
        assert!(js::len(&cut) <= 200);
        assert!(cut.starts_with("line 0\n"));
        let last = cut.strip_suffix("\n\n…").unwrap().lines().last().unwrap().to_owned();
        assert!(last.strip_prefix("line ").is_some_and(|number| number.parse::<usize>().is_ok()), "{last}");
        assert_eq!(cut_markdown(&cut, 200), cut, "a text already cut is not cut again");
    }

    /// cutMarkdown closes the code block it cuts, with its own fence
    #[test]
    fn closes_the_code_block_it_cuts() {
        let code = lines(|i| format!("const n{i} = {i};"));
        assert!(cut_markdown(&format!("Here:\n\n```ts\n{code}\n```\n\nEnd"), 300).ends_with(";\n```\n\n…"));
        assert!(cut_markdown(&format!("~~~~\n{code}\n~~~~"), 300).ends_with("\n~~~~\n\n…"));
        let closed = cut_markdown(&format!("```\na\n```\n\n{code}"), 300);
        assert!(closed.ends_with(";\n\n…"), "{closed}");
    }

    /// cutMarkdown never splits a character in two
    #[test]
    fn never_splits_a_character_in_two() {
        for max in [101, 102] {
            assert!(!cut_markdown(&"😀".repeat(200), max).contains('\u{fffd}'));
        }
    }
}
