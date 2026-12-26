//! Searching and replacing in the code editor, as CodeMirror's search does: a text (`\n`, `\t` and `\\` are read) or a
//! regular expression, with its case or not, by whole words or not.

use std::ops::Range;

use fancy_regex::{Captures, Regex};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub search: String,
    pub replace: String,
    pub case: bool,
    pub regexp: bool,
    pub word: bool,
}

fn unquoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars().peekable();
    while let Some(letter) = rest.next() {
        let read = match (letter, rest.peek()) {
            ('\\', Some('n')) => Some('\n'),
            ('\\', Some('r')) => Some('\r'),
            ('\\', Some('t')) => Some('\t'),
            ('\\', Some('\\')) => Some('\\'),
            _ => None,
        };
        if read.is_some() {
            rest.next();
        }
        out.push(read.unwrap_or(letter));
    }
    out
}

/// `at` is between two letters of a word.
fn inside_a_word(text: &str, at: usize) -> bool {
    let word = |letter: char| letter.is_alphanumeric() || letter == '_';
    text[..at].chars().next_back().is_some_and(word) && text[at..].chars().next().is_some_and(word)
}

impl Query {
    fn finder(&self) -> Option<Regex> {
        if self.search.is_empty() {
            return None;
        }
        let pattern = if self.regexp { self.search.clone() } else { fancy_regex::escape(&unquoted(&self.search)).into_owned() };
        Regex::new(&format!("(?m{}){pattern}", if self.case { "" } else { "i" })).ok()
    }

    fn keeps(&self, text: &str, at: &Range<usize>) -> bool {
        !at.is_empty() && !(self.word && (inside_a_word(text, at.start) || inside_a_word(text, at.end)))
    }

    /// It can be looked for: there is something, and an expression that reads.
    pub fn valid(&self) -> bool {
        self.finder().is_some()
    }

    /// Where it is, in order, none over another.
    pub fn matches(&self, text: &str) -> Vec<Range<usize>> {
        let Some(finder) = self.finder() else { return vec![] };
        // an expression that takes too long stops there
        finder.find_iter(text).map_while(Result::ok).map(|found| found.range()).filter(|at| self.keeps(text, at)).collect()
    }

    fn written(&self, caps: &Captures<'_, str>) -> String {
        let with = unquoted(&self.replace);
        if !self.regexp {
            return with;
        }
        let mut out = String::new();
        let mut rest = with.as_str();
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            // "$12" is the group 12, else the group 1 and a 2
            let group = (1..=digits).rev().find_map(|len| rest[..len].parse().ok().filter(|group| (1..caps.len()).contains(group)).map(|group: usize| (group, len)));
            if let Some((group, len)) = group {
                out.push_str(caps.get(group).map_or("", |group| group.as_str()));
                rest = &rest[len..];
            } else if let Some(after) = rest.strip_prefix('&') {
                out.push_str(caps.get(0).map_or("", |whole| whole.as_str()));
                rest = after;
            } else {
                out.push('$');
                rest = rest.strip_prefix('$').unwrap_or(rest);
            }
        }
        out + rest
    }

    /// What the match `at` is replaced with; none when it is no match.
    pub fn replacement(&self, text: &str, at: &Range<usize>) -> Option<String> {
        let caps = self.finder()?.captures_from_pos(text, at.start).ok()??;
        (caps.get(0)?.range() == *at && self.keeps(text, at)).then(|| self.written(&caps))
    }

    /// The text with every match replaced, and how many there were; none without any.
    pub fn replace_all(&self, text: &str) -> Option<(String, usize)> {
        let finder = self.finder()?;
        let (mut out, mut from, mut count) = (String::with_capacity(text.len()), 0, 0);
        for caps in finder.captures_iter(text).map_while(Result::ok) {
            let Some(at) = caps.get(0).map(|whole| whole.range()).filter(|at| self.keeps(text, at)) else { continue };
            out.push_str(&text[from..at.start]);
            out.push_str(&self.written(&caps));
            from = at.end;
            count += 1;
        }
        (count > 0).then(|| (out + &text[from..], count))
    }
}

/// The first match from there, else the first of the text.
pub fn next(matches: &[Range<usize>], from: usize) -> Option<Range<usize>> {
    matches.get(matches.partition_point(|at| at.start < from)).or(matches.first()).cloned()
}

/// The last match before there, else the last of the text.
pub fn previous(matches: &[Range<usize>], to: usize) -> Option<Range<usize>> {
    matches[..matches.partition_point(|at| at.end <= to)].last().or(matches.last()).cloned()
}

/// Where a line asked for starts: "12", "+3", "-3", "50%", with a column ("12:4").
pub fn go_to(text: &str, caret: usize, asked: &str) -> Option<usize> {
    let (sign, rest) = match asked.as_bytes().first()? {
        b'+' => (1, &asked[1..]),
        b'-' => (-1, &asked[1..]),
        _ => (0, asked),
    };
    let (rest, part) = rest.strip_suffix('%').map_or((rest, false), |rest| (rest, true));
    let (line, column) = rest.split_once(':').map_or((rest, None), |(line, column)| (line, Some(column)));
    let number = |digits: &str| digits.bytes().all(|byte| byte.is_ascii_digit()).then(|| digits.parse::<i64>().unwrap_or(i64::from(u32::MAX)));
    let column = column.map_or(Some(0), |column| number(column).filter(|_| !column.is_empty()))?;
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let (count, here) = (starts.len() as i64, starts.partition_point(|start| *start <= caret) as i64);
    let asked = if line.is_empty() { None } else { Some(number(line)?) };
    let line = match asked {
        None => here,
        Some(line) if part => {
            let part = line as f64 / 100.0;
            let part = if sign == 0 { part } else { part * sign as f64 + here as f64 / count as f64 };
            (count as f64 * part).round() as i64
        }
        Some(line) if sign != 0 => here + sign * line,
        Some(line) => line,
    };
    let start = starts[(line.clamp(1, count) - 1) as usize];
    let line = text[start..].lines().next().unwrap_or_default();
    Some(start + line.char_indices().nth(column as usize).map_or(line.len(), |(at, _)| at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(search: &str) -> Query {
        Query { search: search.to_owned(), ..Query::default() }
    }

    fn found<'a>(query: &Query, text: &'a str) -> Vec<&'a str> {
        query.matches(text).into_iter().map(|at| &text[at]).collect()
    }

    #[test]
    fn a_text_is_found_whatever_its_case_unless_asked() {
        assert_eq!(found(&query("été"), "Été, été, ÉTÉ"), ["Été", "été", "ÉTÉ"]);
        assert_eq!(found(&Query { case: true, ..query("été") }, "Été, été, ÉTÉ"), ["été"]);
        assert_eq!(found(&query("a.b(c"), "a.b(c axb"), ["a.b(c"], "it is no expression");
        assert_eq!(found(&query(r"a\nb"), "a\nb a\\nb"), ["a\nb"]);
    }

    #[test]
    fn whole_words_only() {
        let words = Query { word: true, ..query("id") };
        assert_eq!(words.matches("id idea grid id_2 (id)"), [0..2, 19..21]);
    }

    #[test]
    fn an_expression_is_read_line_by_line_and_a_wrong_one_finds_nothing() {
        let lines = Query { regexp: true, ..query(r"^\w+$") };
        assert_eq!(found(&lines, "one\ntwo three\nfour"), ["one", "four"]);
        assert!(lines.valid());
        for wrong in ["(", "[a", ""] {
            let wrong = Query { regexp: true, ..query(wrong) };
            assert!(!wrong.valid() && wrong.matches("(").is_empty());
        }
        assert!(Query { regexp: true, ..query("x*") }.matches("aaa").is_empty(), "nothing is no match");
    }

    #[test]
    fn next_and_previous_go_round() {
        let all = query("a").matches("a b a b a");
        assert_eq!(next(&all, 1), Some(4..5));
        assert_eq!(next(&all, 9), Some(0..1));
        assert_eq!(previous(&all, 4), Some(0..1));
        assert_eq!(previous(&all, 0), Some(8..9));
        assert_eq!(next(&[], 0), None);
    }

    #[test]
    fn what_is_put_in_place_may_name_the_groups() {
        let swap = Query { replace: r"$2-$1 $& $$ $9\n".to_owned(), regexp: true, ..query(r"(\w)(\d)") };
        assert_eq!(swap.replacement("x a1", &(2..4)).unwrap(), "1-a a1 $ $9\n");
        assert_eq!(swap.replacement("x a1", &(0..1)), None);
        let plain = Query { replace: "$1".to_owned(), ..query("a") };
        assert_eq!(plain.replace_all("a b A").unwrap(), ("$1 b $1".to_owned(), 2));
        assert_eq!(plain.replace_all("b"), None);
    }

    #[test]
    fn a_line_is_gone_to_by_number_by_step_or_by_part() {
        let text = "one\ntwo\nthree\nfour";
        assert_eq!(go_to(text, 0, "3"), Some(8));
        assert_eq!(go_to(text, 0, "3:2"), Some(10));
        assert_eq!(go_to(text, 8, "-1"), Some(4));
        assert_eq!(go_to(text, 0, "+2"), Some(8));
        assert_eq!(go_to(text, 0, "50%"), Some(4));
        assert_eq!(go_to(text, 0, "99"), Some(14));
        assert_eq!(go_to(text, 0, "2:99"), Some(7));
        assert_eq!(go_to(text, 0, "two"), None);
    }
}
