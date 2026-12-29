use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;

use super::Engine;
use crate::state::thread::search::find;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Match {
    pub(super) start: Point,
    pub(super) end: Point,
}

impl Match {
    pub(super) fn contains(&self, at: Point) -> bool {
        self.start <= at && at <= self.end
    }
}

impl Engine {
    pub fn find(&self, needle: &str) -> Vec<Match> {
        self.find_between(needle, self.term.topmost_line(), self.term.bottommost_line())
    }

    pub(super) fn found_on_screen(&self, needle: &str) -> Vec<Match> {
        let top = Line(0) - self.scrolled();
        self.find_between(needle, top, top + self.size.rows - 1)
    }

    fn find_between(&self, needle: &str, from: Line, to: Line) -> Vec<Match> {
        let mut found = Vec::new();
        if needle.is_empty() {
            return found;
        }
        let (mut text, mut places) = (String::new(), Vec::new());
        let mut line = self.first_of(from);
        while line <= to {
            text.clear();
            places.clear();
            line = self.read_whole(line, &mut text, &mut places);
            found.extend(find(text.trim_end(), needle).into_iter().map(|range| Match { start: places[range.start].0, end: places[range.end - 1].1 }));
        }
        found
    }

    fn wraps(&self, line: Line) -> bool {
        self.term.grid()[line][Column(self.size.columns - 1)].flags.contains(Flags::WRAPLINE)
    }

    fn first_of(&self, mut line: Line) -> Line {
        while line > self.term.topmost_line() && self.wraps(line - 1) {
            line -= 1;
        }
        line
    }

    fn read_whole(&self, mut line: Line, text: &mut String, places: &mut Vec<(Point, Point)>) -> Line {
        loop {
            for column in 0..self.size.columns {
                let cell = &self.term.grid()[line][Column(column)];
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                text.push(if cell.c == '\t' { ' ' } else { cell.c });
                text.extend(cell.zerowidth().into_iter().flatten());
                let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                let last = (column + width - 1).min(self.size.columns - 1);
                places.resize(text.len(), (Point::new(line, Column(column)), Point::new(line, Column(last))));
            }
            let goes_on = self.wraps(line) && line < self.term.bottommost_line();
            line += 1;
            if !goes_on {
                return line;
            }
        }
    }

    pub fn nearest(&self, matches: &[Match]) -> Option<usize> {
        let last = matches.len().checked_sub(1)?;
        let selected = self.term.selection.as_ref().and_then(|selection| selection.to_range(&self.term));
        Some(selected.map_or(last, |selected| matches.partition_point(|found| found.start < selected.start).min(last)))
    }

    pub fn show(&mut self, found: Match) {
        let mut selection = Selection::new(SelectionType::Simple, found.start, Side::Left);
        selection.update(found.end, Side::Right);
        self.term.selection = Some(selection);
        let top = -(self.scrolled() as i32);
        let rows = self.size.rows as i32;
        if !(top..top + rows).contains(&found.start.line.0) {
            self.scroll(rows / 2 - found.start.line.0 - self.scrolled() as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Engine, Palette, Pick};
    use crate::state::thread::search::fold_query;

    fn fed(columns: u16, rows: u16, data: &str) -> Engine {
        let mut engine = Engine::new(columns, rows);
        engine.feed(data, &Palette::DARK);
        engine
    }

    fn texts(engine: &mut Engine, query: &str) -> Vec<String> {
        engine
            .find(&fold_query(query))
            .into_iter()
            .map(|found| {
                engine.show(found);
                engine.selected().unwrap()
            })
            .collect()
    }

    #[test]
    fn capitals_and_accents_are_ignored_in_the_history_too() {
        let mut engine = fed(20, 3, "Échec\r\none\r\ntwo\r\nthree\r\nun echec\r\n$ ");
        assert_eq!(texts(&mut engine, "échec"), ["Échec", "echec"]);
        assert_eq!(texts(&mut engine, "nothing"), Vec::<String>::new());
        assert_eq!(texts(&mut engine, "  "), Vec::<String>::new());
    }

    #[test]
    fn a_match_goes_over_the_end_of_a_row_but_not_of_a_line() {
        let mut engine = fed(6, 4, "abcdefghi\r\njkl");
        assert_eq!(texts(&mut engine, "efgh"), ["efgh"]);
        assert_eq!(texts(&mut engine, "hij"), Vec::<String>::new());
    }

    #[test]
    fn a_wide_character_is_found_whole() {
        let mut engine = fed(20, 3, "a漢字b\r\n🚀 deploy");
        assert_eq!(texts(&mut engine, "漢字b"), ["漢字b"]);
        assert_eq!(texts(&mut engine, "🚀 dep"), ["🚀 dep"]);
    }

    #[test]
    fn a_match_out_of_sight_is_scrolled_to() {
        let mut engine = fed(20, 3, "needle\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n$ ");
        let found = engine.find("needle");
        engine.show(found[0]);
        assert!(engine.lines(&Palette::DARK).iter().any(|line| line.text() == "needle"));
    }

    #[test]
    fn the_match_looked_at_stays_the_same_as_output_comes() {
        let mut engine = fed(20, 3, "a err\r\nb err\r\nc err\r\n");
        let found = engine.find("err");
        assert_eq!(engine.nearest(&found), Some(2), "the latest at first");
        engine.show(found[1]);
        engine.feed("d err\r\ne err\r\n", &Palette::DARK);
        let found = engine.find("err");
        assert_eq!((engine.nearest(&found), found.len()), (Some(1), 5));
        assert_eq!(engine.nearest(&[]), None);
    }

    #[test]
    fn what_is_found_is_marked_and_the_one_looked_at_more_strongly() {
        let mut engine = fed(20, 3, "err err err");
        let found = engine.find("err");
        engine.show(found[1]);
        let line = &engine.lines_with(&Palette::DARK, "err")[0];
        let at = |column: usize| line.cells[column].background;
        assert_eq!((at(0), at(3), at(4), at(8)), (Some(Palette::DARK.found), None, Some(Palette::DARK.found_current), Some(Palette::DARK.found)));
        engine.select(Pick::Characters, 3, 0, false);
        engine.select_to(3, 0, true);
        assert_eq!(engine.lines_with(&Palette::DARK, "err")[0].cells[3].background, Some(Palette::DARK.selection));
    }
}
