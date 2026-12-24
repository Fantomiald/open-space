//! The whiteboard's notes (shared/journal.ts): Markdown files directly inside the journal folder of the settings, one
//! per project, that Claude sessions write to as well.

use super::js;
use super::tags::unaccented;

/// The longest note read or written, in bytes (and so in characters).
pub const MAX_NOTE: usize = 1_000_000;

/// A note's file name: letters, digits, "_", " ", "." and "-", ending in ".md", neither hidden nor in a sub-folder.
pub fn is_note_name(name: &str) -> bool {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    name.strip_suffix(".md").is_some_and(|stem| stem.len() <= 96 && stem.bytes().next().is_some_and(word) && stem.bytes().all(|b| word(b) || b" .-".contains(&b)))
}

/// The file name of a note the user titled ("meadow" or "meadow.md": "meadow.md"), or None when it cannot be one.
pub fn note_file_name(title: &str) -> Option<String> {
    let title = js::trim(title);
    let stem = title.len().checked_sub(3).filter(|at| title.as_bytes()[*at..].eq_ignore_ascii_case(b".md")).map_or(title, |at| &title[..at]);
    let name = format!("{stem}.md");
    is_note_name(&name).then_some(name)
}

/// A note's title, as its tab shows it: its file name without ".md".
pub fn note_title(name: &str) -> &str {
    name.strip_suffix(".md").unwrap_or(name)
}

/// A character as the notes' search compares it: in lower case, without its accents ("É" is "e").
fn fold_character(c: char) -> String {
    unaccented(c.encode_utf8(&mut [0; 4]))
}

/// Where `query` is in `text`, case and accents aside: [start, end) in UTF-16 units of `text`, so the page can mark them
/// in the text it shows. Folding may change a character's length, hence the places kept for each folded unit.
pub fn find_in_note(text: &str, query: &str) -> Vec<(usize, usize)> {
    let needle: String = js::trim(query).chars().map(fold_character).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut folded = String::new();
    let (mut starts, mut ends) = (Vec::new(), Vec::new());
    let mut at = 0;
    for c in text.chars() {
        let fold = fold_character(c);
        let end = at + c.len_utf16();
        for _ in 0..js::len(&fold) {
            starts.push(at);
            ends.push(end);
        }
        // a mark folded away (a decomposed accent) goes with the character before it
        if fold.is_empty()
            && let Some(last) = ends.last_mut()
        {
            *last = end;
        }
        folded.push_str(&fold);
        at = end;
    }
    let (mut bytes, mut units) = (0, 0);
    let length = js::len(&needle);
    folded
        .match_indices(&needle)
        .map(|(found, _)| {
            units += js::len(&folded[bytes..found]);
            bytes = found;
            (starts[units], ends[units + length - 1])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_note_the_way_the_server_checks_it() {
        assert_eq!(note_file_name(" meadow ").as_deref(), Some("meadow.md"));
        assert_eq!(note_file_name("meadow.MD").as_deref(), Some("meadow.md"));
        assert_eq!(note_file_name("v1.2 - plan_b").as_deref(), Some("v1.2 - plan_b.md"));
        for refused in ["", ".hidden", "../x", "a/b", "été", "-x", &"a".repeat(97)] {
            assert_eq!(note_file_name(refused), None, "{refused}");
        }
        assert!(note_file_name(&"a".repeat(96)).is_some());
        assert!(is_note_name("a.md") && !is_note_name("a.md\n") && !is_note_name(".md"));
        assert_eq!(note_title("meadow.md"), "meadow");
        assert_eq!(note_title("meadow"), "meadow");
    }

    #[test]
    fn finds_in_a_note_in_the_offsets_of_the_text_shown() {
        assert_eq!(find_in_note("Été comme ete", "été"), [(0, 3), (10, 13)]);
        // a decomposed accent goes with the letter before it, an emoji counts two
        assert_eq!(find_in_note("😀 e\u{301}t", "E"), [(3, 5)]);
        assert_eq!(find_in_note("a😀b", "😀B"), [(1, 4)]);
        assert_eq!(find_in_note("abc", "  "), []);
    }
}
