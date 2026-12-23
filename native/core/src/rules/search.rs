//! Finding words the way people type them: without caring about capitals or accents ("cafe" finds "Café")
//! (shared/search.ts). Offsets and lengths count UTF-16 units, as the page reads them.

use super::js;
use super::tags::unaccented;

/// A text in lowercase without accents, and for each of its UTF-16 units, the unit of the text it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Folded {
    pub folded: String,
    pub origin: Vec<usize>,
}

pub fn fold(text: &str) -> Folded {
    let mut folded = String::with_capacity(text.len());
    let mut origin = Vec::with_capacity(text.len());
    let mut at = 0;
    for c in text.chars() {
        if c.is_ascii() {
            folded.push(c.to_ascii_lowercase());
            origin.push(at);
        } else if c.len_utf16() == 2 {
            // the page folds one UTF-16 unit at a time: half a pair stays as it is
            folded.push(c);
            origin.extend([at, at + 1]);
        } else {
            for plain in unaccented(c.encode_utf8(&mut [0; 4])).chars() {
                folded.push(plain);
                origin.push(at);
            }
        }
        at += c.len_utf16();
    }
    Folded { folded, origin }
}

pub fn fold_query(query: &str) -> String {
    fold(js::trim(query)).folded
}

/// Where `needle` (already folded) starts in `haystack` (folded), one match after the other without overlapping.
pub fn find_all(haystack: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    let (mut bytes, mut units) = (0, 0);
    haystack
        .match_indices(needle)
        .map(|(at, _)| {
            units += js::len(&haystack[bytes..at]);
            bytes = at;
            units
        })
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(js::is_space).filter(|word| !word.is_empty())
}

/// Every word of the query is in the text, in any order ("pack zen" finds "le zen du pack").
pub fn matches_all(text: &str, query: &str) -> bool {
    let wanted = fold_query(query);
    let folded = fold(text).folded;
    words(&wanted).next().is_some() && words(&wanted).all(|word| folded.contains(word))
}

/// A line around a match; `start` and `length`: where the match is in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Snippet {
    pub text: String,
    /// below zero when the match is longer than the line, and starts before it
    pub start: i64,
    pub length: usize,
}

/// The line of `text` around its first match of `query` (whole query first, else its first word), at most `width` units,
/// with "…" where it was cut. None when nothing matches.
pub fn snippet_of(text: &str, query: &str, width: usize) -> Option<Snippet> {
    let Folded { folded, origin } = fold(text);
    let needle = fold_query(query);
    let (at, matched) = match folded.find(&needle) {
        Some(at) => (at, needle.as_str()),
        None => words(&needle).next().and_then(|word| folded.find(word).map(|at| (at, word)))?,
    };
    if matched.is_empty() {
        return None;
    }
    let found = js::len(&folded[..at]);
    let from = origin[found];
    let to = origin[found + js::len(matched) - 1] + 1;
    let flat: String = text.chars().map(|c| if js::is_space(c) { ' ' } else { c }).collect();
    let total = js::len(&flat);
    let lead = (width as i64 - (to - from) as i64).div_euclid(3);
    let before = (from as i64 - lead).min(total as i64 - width as i64).max(0) as usize;
    let after = total.min(before + width);
    let head = if before > 0 { "…" } else { "" };
    let tail = if after < total { "…" } else { "" };
    Some(Snippet { text: format!("{head}{}{tail}", js::slice(&flat, before, after)), start: from as i64 - before as i64 + js::len(head) as i64, length: to - from })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ignores capitals and accents, and maps each match back to the original text
    #[test]
    fn maps_each_match_back_to_the_original_text() {
        let Folded { folded, origin } = fold("Élève CAFÉ");
        assert_eq!(folded, "eleve cafe");
        assert_eq!(origin.len(), folded.len());
        assert_eq!(find_all(&folded, &fold_query(" café ")), [6]);
        assert_eq!(origin[6], 6);
        assert_eq!(find_all("aaaa", "aa"), [0, 2], "no overlap");
        assert!(find_all("abc", "").is_empty());
    }

    #[test]
    fn folds_case_and_accents_and_keeps_where_each_unit_came_from() {
        let folded = fold("Éa😀");
        assert_eq!(folded.folded, "ea😀");
        assert_eq!(folded.origin, [0, 1, 2, 3]);
        assert_eq!(fold_query("  Café "), "cafe");
        // an accent written apart goes with no character of its own
        assert_eq!(fold("e\u{301}x").origin, [0, 2]);
    }

    #[test]
    fn finds_every_match_in_utf16_units() {
        assert_eq!(find_all("😀aaaa", "aa"), [2, 4]);
        assert_eq!(find_all("abc", ""), Vec::<usize>::new());
        assert!(matches_all("le zen du pack", "Pack ZÉN"));
        assert!(!matches_all("le zen du pack", "pack yoga"));
        assert!(!matches_all("anything", "  "));
    }

    #[test]
    fn says_a_match_longer_than_the_line_starts_before_it() {
        let text = format!("ab {}{}", "needle ".repeat(5), "x".repeat(20));
        let shown = snippet_of(&text, "needle needle needle", 10).expect("a match");
        assert_eq!(shown, Snippet { text: "…le needle …".into(), start: -3, length: 20 });
    }

    #[test]
    fn cuts_a_line_around_the_first_match() {
        let shown = snippet_of("Voici un\nbon Café noir", "cafe", 140).expect("a match");
        assert_eq!(shown, Snippet { text: "Voici un bon Café noir".into(), start: 13, length: 4 });
        let long = format!("{}needle{}", "a ".repeat(100), " b".repeat(100));
        let shown = snippet_of(&long, "needle", 20).expect("a match");
        assert_eq!(shown, Snippet { text: "…a a needle b b b b b…".into(), start: 5, length: 6 });
        assert_eq!(snippet_of("the zen pack", "pack zen", 140).map(|shown| (shown.start, shown.length)), Some((8, 4)), "else its first word");
        assert_eq!(snippet_of("abc", "z", 140), None);
        assert_eq!(snippet_of("abc", "  ", 140), None);
    }
}
