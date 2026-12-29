//! Search in a conversation, accents and case ignored, as the page does (`shared/search.ts`): the folding, the
//! matches over the texts each row shows, and which one is in view.

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The text in lowercase without accents, and for each of its bytes, the bytes of `text` it comes from.
fn fold(text: &str) -> (String, Vec<Range<usize>>) {
    let mut folded = String::with_capacity(text.len());
    let mut origin: Vec<Range<usize>> = Vec::with_capacity(text.len());
    for (at, character) in text.char_indices() {
        let source = at..at + character.len_utf8();
        let before = folded.len();
        folded.extend(std::iter::once(character).nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase));
        if folded.len() > before {
            origin.resize(folded.len(), source);
        } else {
            // an accent written apart belongs to the letter before it
            for letter in origin.iter_mut().rev().take_while(|letter| letter.end == at) {
                letter.end = source.end;
            }
        }
    }
    (folded, origin)
}

/// What is looked for, as `find` wants it.
pub fn fold_query(query: &str) -> String {
    fold(query.trim()).0
}

/// Where `needle` (from `fold_query`) is in `text`: byte ranges of `text`, one after the other without overlapping.
pub fn find(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return vec![];
    }
    if text.is_ascii() {
        return text.to_ascii_lowercase().match_indices(needle).map(|(at, _)| at..at + needle.len()).collect();
    }
    let (folded, origin) = fold(text);
    folded.match_indices(needle).map(|(at, _)| origin[at].start..origin[at + needle.len() - 1].end).collect()
}

/// One place where the words are: which row of the conversation, which of the texts it shows, which bytes of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub row: usize,
    pub block: usize,
    pub range: Range<usize>,
}

/// The matches of one query over a conversation. A row is the texts it shows; a match never goes from one to another.
#[derive(Debug, Default)]
pub struct Search {
    needle: String,
    /// in the order they are read
    matches: Vec<Found>,
    /// which one is in view, once there was one
    current: Option<usize>,
}

impl Search {
    /// A new query over every row. The latest match is in view: the end of the conversation is where one is.
    pub fn seek(&mut self, query: &str, rows: &[Vec<String>]) {
        *self = Self { needle: fold_query(query), ..Self::default() };
        self.read(0, rows);
    }

    /// The rows from `from` on changed, were added or are gone. The match in view stays the same one, or the one
    /// after its place when it is gone.
    pub fn read(&mut self, from: usize, rows: &[Vec<String>]) {
        let place = |found: &Found| (found.row, found.block, found.range.start);
        let looked_at = self.current().map(place);
        self.matches.truncate(self.matches.partition_point(|found| found.row < from));
        for (row, blocks) in rows.iter().enumerate().skip(from) {
            for (block, text) in blocks.iter().enumerate() {
                self.matches.extend(find(text, &self.needle).into_iter().map(|range| Found { row, block, range }));
            }
        }
        self.current = match self.matches.len() {
            0 => None,
            count => Some(looked_at.map_or(count - 1, |looked_at| self.matches.partition_point(|found| place(found) < looked_at).min(count - 1))),
        };
    }

    pub fn matches(&self) -> &[Found] {
        &self.matches
    }

    /// Those of one row.
    pub fn in_row(&self, row: usize) -> &[Found] {
        let start = self.matches.partition_point(|found| found.row < row);
        let end = self.matches.partition_point(|found| found.row <= row);
        &self.matches[start..end]
    }

    pub fn current(&self) -> Option<&Found> {
        self.matches.get(self.current?)
    }

    /// "3 of 17": which one is in view, from 1, and how many there are.
    pub fn position(&self) -> Option<(usize, usize)> {
        Some((self.current? + 1, self.matches.len()))
    }

    /// To the next match, or the previous one, going round.
    pub fn step(&mut self, forward: bool) {
        let count = self.matches.len();
        if let Some(at) = self.current {
            self.current = Some((at + if forward { 1 } else { count - 1 }) % count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Found, Search, find, fold_query};

    fn found(text: &str, query: &str) -> Vec<String> {
        find(text, &fold_query(query)).into_iter().map(|range| text[range].to_owned()).collect()
    }

    #[test]
    fn capitals_and_accents_are_ignored_both_ways() {
        assert_eq!(found("Le Café, le cafe, LE CAFÉ", "café"), ["Café", "cafe", "CAFÉ"]);
        assert_eq!(found("İstanbul and Łódź", "istanbul"), ["İstanbul"]);
        assert_eq!(found("straße", "STRASSE"), Vec::<String>::new(), "one letter is not two, as in the page");
    }

    #[test]
    fn an_accent_written_apart_stays_with_its_letter() {
        assert_eq!(found("e\u{301}te\u{301}", "ete"), ["e\u{301}te\u{301}"]);
        assert_eq!(found("cafe\u{301}!", "e"), ["e\u{301}"]);
    }

    #[test]
    fn matches_do_not_overlap_and_the_query_is_trimmed() {
        assert_eq!(found("aaaaa", "aa"), ["aa", "aa"]);
        assert_eq!(found("the other", "  The  "), ["the", "the"]);
        assert!(found("anything", "   ").is_empty());
        assert!(found("", "a").is_empty());
    }

    fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|blocks| blocks.iter().map(|block| (*block).to_owned()).collect()).collect()
    }

    fn at(search: &Search) -> (usize, usize, usize) {
        let Found { row, block, range } = search.current().expect("a match").clone();
        (row, block, range.start)
    }

    #[test]
    fn every_row_and_block_is_counted_and_a_new_query_starts_at_the_latest_match() {
        let mut search = Search::default();
        search.seek("the", &rows(&[&["The one"], &[], &["no", "then the end"]]));
        assert_eq!(search.matches().len(), 3);
        assert_eq!(search.position(), Some((3, 3)));
        assert_eq!(at(&search), (2, 1, 5));
    }

    #[test]
    fn next_and_previous_go_round() {
        let mut search = Search::default();
        search.seek("a", &rows(&[&["a a"], &["a"]]));
        search.step(true);
        assert_eq!((search.position(), at(&search)), (Some((1, 3)), (0, 0, 0)));
        search.step(false);
        assert_eq!(search.position(), Some((3, 3)));
        search.step(false);
        assert_eq!(at(&search), (0, 0, 2));
    }

    #[test]
    fn text_arriving_leaves_the_match_in_view_where_it_is() {
        let mut search = Search::default();
        search.seek("a", &rows(&[&["a"], &["a"]]));
        // only what changed is read again, from the row given
        search.read(2, &rows(&[&["a"], &["a"], &["a a"]]));
        assert_eq!((search.position(), at(&search)), (Some((2, 4)), (1, 0, 0)));
        // the row being written grows: read again, and counted once
        search.read(2, &rows(&[&["a"], &["a"], &["a a a"]]));
        assert_eq!(search.matches().len(), 5);
        // and goes: the match in view is the last one left
        search.seek("a", &rows(&[&["a"], &["a"]]));
        search.read(1, &rows(&[&["a"]]));
        assert_eq!((search.position(), at(&search)), (Some((1, 1)), (0, 0, 0)));
    }

    #[test]
    fn an_earlier_row_gaining_a_match_leaves_the_same_one_in_view() {
        let mut search = Search::default();
        search.seek("a", &rows(&[&["x"], &["a"], &["a"]]));
        search.step(false);
        assert_eq!(at(&search), (1, 0, 0));
        search.read(0, &rows(&[&["x", "a"], &["a"], &["a"]]));
        assert_eq!((search.position(), at(&search)), (Some((2, 3)), (1, 0, 0)));
        // and losing it
        search.read(0, &rows(&[&["x"], &["a"], &["a"]]));
        assert_eq!((search.position(), at(&search)), (Some((1, 2)), (1, 0, 0)));
    }

    #[test]
    fn nothing_found_has_no_position_and_stepping_does_nothing() {
        let mut search = Search::default();
        search.seek("zebra", &rows(&[&["a"]]));
        search.step(true);
        assert_eq!((search.position(), search.current()), (None, None));
        // the first one to come is shown
        search.read(1, &rows(&[&["a"], &["a zebra zebra"]]));
        assert_eq!(search.position(), Some((2, 2)));
        search.seek("  ", &rows(&[&["a"]]));
        assert!(search.matches().is_empty());
    }
}
