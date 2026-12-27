//! What the code editor does to a text by itself, as CodeMirror does: the commands on lines, the comments, the folds,
//! the words it proposes and the language of a file. Offsets are in bytes.

use std::collections::BTreeSet;
use std::ops::Range;

use rune_kit::code_editor::match_bracket;
use rune_kit::syntax::{known, lang_for_path};

/// What a level of indentation is, in every language (CodeMirror's `indentUnit`).
const UNIT: &str = "  ";
/// The most words proposed at once.
const PROPOSED: usize = 100;

/// A text put in place of another, and the selection after it.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub at: Range<usize>,
    pub with: String,
    pub anchor: usize,
    pub focus: usize,
}

type Selection = (usize, usize);

/// The ending written for a new line in this file. Those already there are read where they are ([`ending`]): a file may
/// mix both.
fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// What ends the line that stops at `end`, "" after the last one.
fn ending(text: &str, end: usize) -> &'static str {
    ["\r\n", "\n"].into_iter().find(|ending| text[end..].starts_with(ending)).unwrap_or_default()
}

/// The lines a selection is in, without the end of the last. One only touched at its start is not among them.
fn lines_of(text: &str, (from, to): Selection) -> Range<usize> {
    let start = text[..from].rfind('\n').map_or(0, |at| at + 1);
    let to = if to > from && text[..to].ends_with('\n') { to - 1 } else { to };
    let end = text[to..].find('\n').map_or(text.len(), |at| to + at);
    // the `\r` of a Windows ending is no part of the line
    let end = if end > start && text[end..].starts_with('\n') && text[..end].ends_with('\r') { end - 1 } else { end };
    start..end
}

/// The lines moved past the one above, or under.
pub fn move_lines(text: &str, on: Selection, up: bool) -> Option<Change> {
    let lines = lines_of(text, on);
    let moved = &text[lines.clone()];
    if up {
        let before = lines.start.checked_sub(1)?;
        let above = lines_of(text, (before, before));
        let by = lines.start - above.start;
        // the ending between the two stays between them
        let between = &text[above.end..lines.start];
        let with = format!("{moved}{between}{}", &text[above.clone()]);
        // past the lines: at the start of the next one, which the selection goes on up to
        let next = above.start + moved.len() + between.len();
        let at = |was: usize| if was > lines.end { next } else { was - by };
        return Some(Change { at: above.start..lines.end, with, anchor: at(on.0), focus: at(on.1) });
    }
    if lines.end == text.len() {
        return None;
    }
    let next = lines.end + ending(text, lines.end).len();
    let below = lines_of(text, (next, next));
    let between = &text[lines.end..next];
    let by = below.len() + between.len();
    let with = format!("{}{between}{moved}", &text[below.clone()]);
    // past the lines: at the start of the next one, or the end of a file with no ending there
    let after = below.end + ending(text, below.end).len();
    let at = |was: usize| if was > lines.end { after } else { was + by };
    Some(Change { at: lines.start..below.end, with, anchor: at(on.0), focus: at(on.1) })
}

/// The lines written once more, the selection on those above or under.
pub fn copy_lines(text: &str, on: Selection, up: bool) -> Option<Change> {
    let (lines, eol) = (lines_of(text, on), eol(text));
    let by = lines.len() + eol.len();
    // above, a selection up to the start of the next line goes past the ending just written
    let above = |was: usize| if was > lines.end { lines.end + eol.len() } else { was };
    let at = |was: usize| if up { above(was) } else { was + by };
    Some(Change { at: lines.end..lines.end, with: format!("{eol}{}", &text[lines.clone()]), anchor: at(on.0), focus: at(on.1) })
}

pub fn delete_lines(text: &str, on: Selection) -> Option<Change> {
    let lines = lines_of(text, on);
    // with the ending after the lines, or the one before the last
    let at = if lines.end < text.len() {
        lines.start..lines.end + ending(text, lines.end).len()
    } else {
        let before = lines.start.checked_sub(1).map_or(0, |last| lines_of(text, (last, last)).end);
        before..lines.end
    };
    let caret = if lines.end < text.len() { lines.start } else { at.start };
    (!at.is_empty()).then(|| Change { at, with: String::new(), anchor: caret, focus: caret })
}

fn margin(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// A line under this one, as far in.
pub fn blank_line(text: &str, on: Selection) -> Option<Change> {
    let line = lines_of(text, (on.1, on.1));
    let with = format!("{}{}", eol(text), margin(&text[line.clone()]));
    let caret = line.end + with.len();
    Some(Change { at: line.end..line.end, with, anchor: caret, focus: caret })
}

/// The whole of the lines, the end of the last with them.
pub fn select_lines(text: &str, on: Selection) -> Selection {
    let end = text[on.1..].find('\n').map_or(text.len(), |at| on.1 + at + 1);
    (lines_of(text, (on.0, on.0)).start, end)
}

/// Each line changed at one place, `(from, how much goes, what comes)` from its start; the selection follows.
fn each_line(text: &str, on: Selection, lines: Range<usize>, change: impl Fn(&str) -> Option<(usize, usize, String)>) -> Option<Change> {
    let (mut with, mut at) = (String::new(), lines.start);
    let (mut anchor, mut focus) = on;
    let mut changed = false;
    for (index, line) in text[lines.clone()].split('\n').enumerate() {
        if index > 0 {
            with.push('\n');
        }
        if let Some((from, gone, put)) = change(line) {
            changed = true;
            for (end, before) in [(&mut anchor, on.0), (&mut focus, on.1)] {
                if before >= at + from {
                    *end = *end + put.len() - gone.min(before - at - from);
                }
            }
            with.extend([&line[..from], &put, &line[from + gone..]]);
        } else {
            with.push_str(line);
        }
        at += line.len() + 1;
    }
    changed.then_some(Change { at: lines, with, anchor, focus })
}

/// The lines one level further in, or back.
pub fn indent(text: &str, on: Selection, more: bool) -> Option<Change> {
    each_line(text, on, lines_of(text, on), |line| {
        if more {
            return Some((0, 0, UNIT.to_owned()));
        }
        let gone = if line.starts_with('\t') { 1 } else { line.bytes().take(UNIT.len()).take_while(|byte| *byte == b' ').count() };
        (gone > 0).then(|| (0, gone, String::new()))
    })
}

/// What starts a comment of a line, or what is around one.
fn comment(language: &str) -> Option<(&'static str, &'static str)> {
    Some(match language {
        "css" => ("/*", "*/"),
        "html" | "xml" | "svg" | "markdown" | "vue" | "vue-html" | "svelte" | "astro" | "angular-html" | "handlebars" => ("<!--", "-->"),
        "python" | "ruby" | "shell" | "shellscript" | "yaml" | "toml" | "dockerfile" | "makefile" | "perl" | "r" | "julia" | "cmake" | "coffee" | "nginx" | "powershell"
        | "elixir" | "properties" | "ini" | "tcl" | "graphql" | "nim" | "crystal" | "gherkin" | "puppet" => ("#", ""),
        "sql" | "plsql" | "lua" | "haskell" | "elm" | "vhdl" | "ada" => ("--", ""),
        "erlang" | "latex" | "matlab" => ("%", ""),
        "clojure" | "scheme" | "lisp" | "common-lisp" | "asm" => (";", ""),
        "vb" | "vbscript" => ("'", ""),
        "json" | "diff" | "plain" | "http" | "csv" => return None,
        _ => ("//", ""),
    })
}

/// The lines made a comment, or no longer one when they all are.
pub fn toggle_comment(text: &str, on: Selection, language: Option<&str>) -> Option<Change> {
    let (open, close) = comment(language?)?;
    let lines = lines_of(text, on);
    if !close.is_empty() {
        // around the lines, as there is no comment of a line alone
        let whole = &text[lines.clone()];
        let from = lines.start + margin(whole).len();
        let inside = whole.trim();
        let bare = inside.strip_prefix(open).and_then(|rest| rest.strip_suffix(close));
        let with = match bare {
            Some(bare) => bare.strip_prefix(' ').unwrap_or(bare).strip_suffix(' ').unwrap_or(bare.trim()).to_owned(),
            None => format!("{open} {inside} {close}"),
        };
        let end = from + inside.len();
        let moved = |at: usize| match (at <= from, at >= end) {
            (true, false) => at,
            (_, true) => at + with.len() - inside.len(),
            _ if bare.is_some() => at.saturating_sub(open.len() + 1).max(from),
            _ => at + open.len() + 1,
        };
        return (!inside.is_empty()).then(|| Change { at: from..end, anchor: moved(on.0), focus: moved(on.1), with: with.clone() });
    }
    let written = || text[lines.clone()].split('\n').filter(|line| !line.trim().is_empty());
    let least = written().map(|line| margin(line).len()).min()?;
    if written().all(|line| line.trim_start().starts_with(open)) {
        return each_line(text, on, lines.clone(), |line| {
            let from = margin(line).len();
            let rest = line[from..].strip_prefix(open)?;
            Some((from, open.len() + usize::from(rest.starts_with(' ')), String::new()))
        });
    }
    each_line(text, on, lines.clone(), |line| (!line.trim().is_empty()).then(|| (least, 0, format!("{open} "))))
}

/// The mark of a list or a quote at the start of a line, and the one of the next line.
fn mark(line: &str) -> Option<(usize, String)> {
    let from = margin(line);
    let rest = &line[from.len()..];
    if let Some(quoted) = rest.strip_prefix('>') {
        let len = 1 + usize::from(quoted.starts_with(' '));
        return Some((from.len() + len, format!("{from}{}", &rest[..len])));
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (len, next) = if digits > 0 {
        let after = rest[digits..].chars().next().filter(|after| matches!(after, '.' | ')'))?;
        (digits + 1, format!("{}{after}", rest[..digits].parse::<u32>().ok()? + 1))
    } else {
        (1, rest.get(..1).filter(|bullet| matches!(*bullet, "-" | "*" | "+"))?.to_owned())
    };
    let task = [" [ ] ", " [x] ", " [X] "].iter().any(|task| rest[len..].starts_with(task));
    rest[len..].starts_with(' ').then(|| (from.len() + len + if task { 5 } else { 1 }, format!("{from}{next} {}", if task { "[ ] " } else { "" })))
}

/// A new line in a text that is no code: as far in as this one, and one more item of a list. None in code, where a
/// bracket or a colon goes further in: the editor does it.
pub fn enter(text: &str, on: Selection, language: Option<&str>) -> Option<Change> {
    if language.is_some_and(|language| language != "markdown") {
        return None;
    }
    let line = lines_of(text, (on.0, on.0));
    let before = &text[line.start..on.0];
    if let Some((len, next)) = language.and_then(|_| mark(before)) {
        if before.len() == len && line.end == on.1 {
            // nothing in it: the list is over
            return Some(Change { at: line.start..on.1, with: String::new(), anchor: line.start, focus: line.start });
        }
        let caret = on.0 + eol(text).len() + next.len();
        return Some(Change { at: on.0..on.1, with: format!("{}{next}", eol(text)), anchor: caret, focus: caret });
    }
    let with = format!("{}{}", eol(text), margin(before));
    let caret = on.0 + with.len();
    Some(Change { at: on.0..on.1, with, anchor: caret, focus: caret })
}

/// A closing bracket just typed alone on its line goes back under the line of the one it closes.
pub fn close_line(text: &str, caret: usize) -> Option<Change> {
    let line = lines_of(text, (caret, caret));
    let own = &text[line.start..caret];
    if !matches!(own.trim_start_matches([' ', '\t']), "}" | ")" | "]") {
        return None;
    }
    let (open, _) = match_bracket(text, caret).filter(|(_, close)| *close + 1 == caret)?;
    let with = margin(&text[lines_of(text, (open, open))]);
    let at = line.start..caret - 1;
    let caret = line.start + with.len() + 1;
    (text[at.clone()] != *with).then(|| Change { at, with: with.to_owned(), anchor: caret, focus: caret })
}

/// The lines that fold and the last each takes with it: those further in, or what is under a title.
// ponytail: read from the margins, not from the grammar as CodeMirror does; a bracket closed on a line of its own stays
pub fn folds(text: &str, language: Option<&str>) -> Vec<(usize, usize)> {
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let titles = language == Some("markdown");
    let mut fenced = false;
    // how deep each line is, none for an empty one
    let depths: Vec<Option<usize>> = lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                return None;
            }
            if !titles {
                return Some(margin(line).bytes().map(|byte| if byte == b'\t' { 4 } else { 1 }).sum());
            }
            fenced ^= line.trim_start().starts_with("```");
            let level = line.bytes().take_while(|byte| *byte == b'#').count();
            Some(if !fenced && (1..=6).contains(&level) && line[level..].starts_with(' ') { level } else { 7 })
        })
        .collect();
    let mut found = vec![];
    // those still open: their line, and the last written one seen
    let mut open: Vec<(usize, usize)> = vec![];
    let mut last = 0;
    for (at, depth) in depths.iter().enumerate() {
        let Some(depth) = *depth else { continue };
        while let Some(&(from, _)) = open.last().filter(|(_, over)| *over >= depth) {
            open.pop();
            if last > from {
                found.push((from, last));
            }
        }
        open.push((at, depth));
        last = at;
    }
    found.extend(open.into_iter().filter(|(from, _)| last > *from).map(|(from, _)| (from, last)));
    found.sort_unstable();
    found
}

/// The words of the text that go on from the one being written, and where that one starts.
pub fn proposals(text: &str, caret: usize) -> Option<(usize, Vec<String>)> {
    let part = |letter: char| letter.is_alphanumeric() || letter == '_';
    let from = caret - text[..caret].chars().rev().take_while(|letter| part(*letter)).map(char::len_utf8).sum::<usize>();
    let typed = &text[from..caret];
    if typed.chars().next().is_none_or(char::is_numeric) {
        return None;
    }
    let low = typed.to_lowercase();
    let words: BTreeSet<&str> = text
        .split(|letter| !part(letter))
        .filter(|word| word.len() <= 80 && word.chars().next().is_some_and(|first| !first.is_numeric()))
        .filter(|word| *word != typed && word.to_lowercase().starts_with(&low))
        .collect();
    let mut words: Vec<String> = words.into_iter().map(str::to_owned).collect();
    words.sort_by_key(|word| (word.len(), !word.starts_with(typed)));
    words.truncate(PROPOSED);
    (!words.is_empty()).then_some((from, words))
}

/// The language a file is coloured in, from its name: none for a plain text.
pub fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let named = match name {
        "Jenkinsfile" => Some("groovy"),
        "PKGBUILD" => Some("bash"),
        "BUILD" | "BUCK" => Some("python"),
        _ if name.contains("nginx") && name.ends_with(".conf") => Some("nginx"),
        _ => match name.rsplit_once('.').map(|(_, end)| end) {
            Some("feature") => Some("gherkin"),
            Some("ini" | "in" | "properties") => Some("properties"),
            Some("h++" | "ino") => Some("cpp"),
            Some("jsonld" | "map") => Some("json"),
            Some("BUILD" | "pyx" | "pxd" | "pxi") => Some("python"),
            Some("php3" | "php4" | "php5" | "php7") => Some("php"),
            Some("ksh") => Some("bash"),
            Some("mkd") => Some("markdown"),
            Some("pl") => Some("perl"),
            Some("pls") => Some("plsql"),
            Some("pp") => Some("puppet"),
            Some("m") => Some("objc"),
            Some("s") => Some("asm"),
            Some("wast") => Some("wat"),
            Some("cljx") => Some("clojure"),
            Some("cpy") => Some("cobol"),
            Some("nb" | "wls") => Some("wolfram"),
            Some("dtd") => Some("xml"),
            Some("gss") => Some("css"),
            _ => lang_for_path(path),
        },
    };
    named.filter(|language| known(language))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with its selection written `[` `]`, or `|` for a caret; the same out.
    fn on(marked: &str, act: impl Fn(&str, Selection) -> Option<Change>) -> String {
        let (text, from, to) = match marked.find('|') {
            Some(at) => (marked.replacen('|', "", 1), at, at),
            None => (marked.replacen(['[', ']'], "", 2), marked.find('[').unwrap(), marked.find(']').unwrap() - 1),
        };
        let Some(change) = act(&text, (from, to)) else { return "nothing".to_owned() };
        let mut after = text.clone();
        after.replace_range(change.at, &change.with);
        let (from, to) = (change.anchor.min(change.focus), change.anchor.max(change.focus));
        if from == to {
            after.insert(from, '|');
        } else {
            after.insert(to, ']');
            after.insert(from, '[');
        }
        after
    }

    #[test]
    fn lines_move_and_are_copied_with_what_is_selected() {
        let up = |text: &str, on| move_lines(text, on, true);
        let down = |text: &str, on| move_lines(text, on, false);
        assert_eq!(on("a\nb|b\nc", up), "b|b\na\nc");
        assert_eq!(on("a\nb|b\nc", down), "a\nc\nb|b");
        assert_eq!(on("a\n[b\nc]\nd", up), "[b\nc]\na\nd");
        assert_eq!(on("a\n[b\n]c", down), "a\nc\n[b]", "a line only touched at its start stays");
        assert_eq!(on("|a\nb", up), "nothing");
        assert_eq!(on("a\nb|", down), "nothing");
        assert_eq!(on("a|\nb", |text, on| copy_lines(text, on, false)), "a\na|\nb");
        assert_eq!(on("a|\nb", |text, on| copy_lines(text, on, true)), "a|\na\nb");
    }

    #[test]
    fn lines_are_deleted_selected_and_added() {
        assert_eq!(on("a\nb|b\nc", delete_lines), "a\n|c");
        assert_eq!(on("a\nb|", delete_lines), "a|");
        assert_eq!(on("|", delete_lines), "nothing");
        assert_eq!(on("  a|b\nc", blank_line), "  ab\n  |\nc");
        assert_eq!(select_lines("a\nbb\nc", (3, 3)), (2, 5));
        assert_eq!(select_lines("a\nbb", (3, 3)), (2, 4));
    }

    /// A file with Windows line endings keeps them, and only them.
    #[test]
    fn a_crlf_file_stays_one_whatever_the_line_commands_do() {
        let up = |text: &str, on| move_lines(text, on, true);
        let down = |text: &str, on| move_lines(text, on, false);
        assert_eq!(on("a\r\nb|b\r\nc", up), "b|b\r\na\r\nc");
        assert_eq!(on("a\r\nb|b\r\nc", down), "a\r\nc\r\nb|b");
        assert_eq!(on("a\r\nb|", up), "b|\r\na");
        assert_eq!(on("a|\r\nb", |text, on| copy_lines(text, on, false)), "a\r\na|\r\nb");
        assert_eq!(on("a|\r\nb", |text, on| copy_lines(text, on, true)), "a|\r\na\r\nb");
        assert_eq!(on("a\r\nb|b\r\nc", delete_lines), "a\r\n|c");
        assert_eq!(on("a\r\nb|", delete_lines), "a|");
        assert_eq!(on("  a|b\r\nc", blank_line), "  ab\r\n  |\r\nc");
        assert_eq!(on("a|\r\nb", |text, on| enter(text, on, Some("markdown"))), "a\r\n|\r\nb");
        assert_eq!(on("- a|\r\nb", |text, on| enter(text, on, Some("markdown"))), "- a\r\n- |\r\nb");
        assert_eq!(on("x\r\n- |\r\ny", |text, on| enter(text, on, Some("markdown"))), "x\r\n|\r\ny", "an empty item ends the list");
        assert_eq!(on("  a|\r\nb", |text, on| enter(text, on, None)), "  a\r\n  |\r\nb");
    }

    /// Each ending is the one written there: taken as the file's other one, a command cuts into the next line.
    #[test]
    fn a_file_that_mixes_both_endings_loses_nothing() {
        let up = |text: &str, on| move_lines(text, on, true);
        let down = |text: &str, on| move_lines(text, on, false);
        assert_eq!(on("one\r\ntw|o\nthree\nfour", delete_lines), "one\r\n|three\nfour");
        assert_eq!(on("o|ne\r\ntwo\nthree", delete_lines), "|two\nthree");
        assert_eq!(on("one\r\ntwo\nthree\nfo|ur", delete_lines), "one\r\ntwo\nthree|");
        assert_eq!(on("one\ntwo\r\nthr|ee", delete_lines), "one\ntwo|");
        // the endings stay where they are, the lines change places
        assert_eq!(on("one\r\ntw|o\nthree\nfour", down), "one\r\nthree\ntw|o\nfour");
        assert_eq!(on("one\r\ntwo\nthr|ee\nfour", up), "one\r\nthr|ee\ntwo\nfour");
        assert_eq!(on("one\r\ntw|o\né\nz", down), "one\r\né\ntw|o\nz");
        assert_eq!(on("one\r\ntwo\n|é\nz", up), "one\r\n|é\ntwo\nz");
        assert_eq!(on("é\n|a\r\nz", up), "|a\né\r\nz");
        // a selection up to the start of the next line still ends there
        assert_eq!(on("é\n[b\r\n]c", up), "[b\n]é\r\nc");
        assert_eq!(on("[a\n]é\r\nz", down), "é\n[a\r\n]z");
        assert_eq!(on("[a\n]b\r\nc", |text, on| copy_lines(text, on, true)), "[a\r\n]a\nb\r\nc");
    }

    #[test]
    fn a_tab_moves_the_lines_and_not_what_follows_the_caret() {
        let more = |text: &str, on| indent(text, on, true);
        let less = |text: &str, on| indent(text, on, false);
        assert_eq!(on("a|b", more), "  a|b");
        assert_eq!(on("[a\nb]", more), "  [a\n  b]");
        assert_eq!(on("    a|", less), "  a|");
        assert_eq!(on("\ta|", less), "a|");
        assert_eq!(on(" |a", less), "|a");
        assert_eq!(on("a|", less), "nothing");
    }

    #[test]
    fn a_comment_goes_on_and_off() {
        let rust = |text: &str, on| toggle_comment(text, on, Some("rust"));
        assert_eq!(on("  a|", rust), "  // a|");
        assert_eq!(on("  // a|", rust), "  a|");
        assert_eq!(on("[  a\n\n    b]", rust), "[  // a\n\n  //   b]");
        assert_eq!(on("[//a\nb]", rust), "// [//a\n// b]");
        assert_eq!(on("a|", |text, on| toggle_comment(text, on, Some("python"))), "# a|");
        assert_eq!(on("  a: b;|", |text, on| toggle_comment(text, on, Some("css"))), "  /* a: b; */|");
        assert_eq!(on("  /* a: b; */|", |text, on| toggle_comment(text, on, Some("css"))), "  a: b;|");
        assert_eq!(on("a|", |text, on| toggle_comment(text, on, None)), "nothing");
    }

    #[test]
    fn enter_goes_on_with_a_list_and_leaves_an_empty_one() {
        let prose = |text: &str, on| enter(text, on, Some("markdown"));
        assert_eq!(on("- a|", prose), "- a\n- |");
        assert_eq!(on("  9. a|", prose), "  9. a\n  10. |");
        assert_eq!(on("- [x] a|", prose), "- [x] a\n- [ ] |");
        assert_eq!(on("> a|", prose), "> a\n> |");
        assert_eq!(on("a\n- |", prose), "a\n|");
        assert_eq!(on("Note:|", prose), "Note:\n|");
        assert_eq!(on("  Note:|", |text, on| enter(text, on, None)), "  Note:\n  |");
        assert_eq!(on("fn a() {|", |text, on| enter(text, on, Some("rust"))), "nothing", "the editor does it");
    }

    #[test]
    fn a_closing_bracket_goes_back_under_its_line() {
        assert_eq!(on("  if a {\n      }|", |text, on| close_line(text, on.1)), "  if a {\n  }|");
        assert_eq!(on("a { }|", |text, on| close_line(text, on.1)), "nothing");
    }

    #[test]
    fn what_is_further_in_folds_under_its_line() {
        assert_eq!(folds("fn a() {\n  if b {\n    c\n  }\n\n  d\n}\n", Some("rust")), [(0, 5), (1, 2)]);
        assert_eq!(folds("# A\ntext\n## B\nmore\n# C\nend", Some("markdown")), [(0, 3), (2, 3), (4, 5)]);
        assert!(folds("a\nb", None).is_empty());
    }

    #[test]
    fn the_words_of_the_text_are_proposed_from_the_first_letter() {
        let text = "session sessions other Session sess";
        assert_eq!(proposals(text, text.len()), Some((31, vec!["session".into(), "Session".into(), "sessions".into()])));
        assert_eq!(proposals("abc ", 4), None);
        assert_eq!(proposals("abc 12", 6), None);
        assert_eq!(proposals("abc abc", 7), None, "nothing more to write");
    }

    /// The names CodeMirror knows (`@codemirror/language-data`) that stay without colours here.
    const WITHOUT: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "asc", "cfg", "mbox", "sig", "sig", "text"];
    /// Those coloured by what most languages share, without a lexer of their own.
    const ROUGHLY: &[&str] = &[
        "4th",
        "asn",
        "asn1",
        "b",
        "bf",
        "cyp",
        "dyalog",
        "dyl",
        "dylan",
        "e",
        "ecl",
        "factor",
        "forth",
        "fth",
        "fun",
        "intr",
        "ls",
        "mo",
        "mps",
        "mrc",
        "msc",
        "mscgen",
        "mscin",
        "msgenny",
        "nq",
        "nt",
        "nut",
        "oz",
        "pgp",
        "pig",
        "pro",
        "q",
        "sieve",
        "siv",
        "smackspec",
        "sml",
        "spec",
        "textile",
        "ttcn",
        "ttcn3",
        "ttcnpp",
        "vtl",
        "webidl",
        "xq",
        "xqm",
        "xquery",
        "xqy",
        "xu",
        "xy",
        "ys",
        "z80",
    ];

    #[test]
    fn the_languages_the_page_colours_are_coloured_or_listed() {
        let data = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../node_modules/@codemirror/language-data/dist/index.js"));
        // a checkout without the page's libraries
        let Ok(data) = data else { return };
        let (mut without, mut roughly) = (vec![], vec![]);
        for line in data.lines().filter_map(|line| line.trim().strip_prefix("extensions: [")) {
            for end in line.split('"').skip(1).step_by(2) {
                match language(&format!("a/name.{end}")) {
                    None => without.push(end.to_owned()),
                    Some("auto") => roughly.push(end.to_owned()),
                    Some(_) => {}
                }
            }
        }
        for name in ["Dockerfile", "Gemfile", "Rakefile", "Jenkinsfile", "CMakeLists.txt", "PKGBUILD", "BUILD", "nginx.conf"] {
            if language(name).is_none() {
                without.push(name.to_owned());
            }
        }
        without.sort_unstable();
        assert_eq!(without, WITHOUT);
        roughly.sort_unstable();
        assert_eq!(roughly, ROUGHLY);
        assert_eq!(language("notes.txt"), None);
    }
}
