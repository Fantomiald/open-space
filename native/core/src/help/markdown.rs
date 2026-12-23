//! What a message's Markdown may do (`src/lib/markdown.ts`): which addresses are links, and the formats the page adds
//! to Markdown, sections and callouts. The window's toolkit draws the rest, and never runs HTML.

use std::sync::LazyLock;

use fancy_regex::Regex;

pub use super::links::is_safe_url;

/// Past this depth a section stays text: a pile of them must not take the stack.
const MAX_SECTION_DEPTH: usize = 8;

/// A code span that names a color, which gets its square.
pub fn is_color(code: &str) -> bool {
    code.strip_prefix('#').is_some_and(|hex| matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Whether a code block is a diagram to draw: only once it is closed. `raw` is the block with its fences.
pub fn is_diagram(language: &str, raw: &str) -> bool {
    let end = raw.trim_end();
    let start = end.trim_end_matches('`');
    let start = if end.len() - start.len() >= 3 { start } else { end.trim_end_matches('~') };
    language.eq_ignore_ascii_case("mermaid") && end.len() - start.len() >= 3 && start.trim_end_matches([' ', '\t']).ends_with('\n')
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Callout {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

/// A quote that is a callout: its first line is `[!note]` alone. `quote` is the quote's text without its `>`; gives the
/// kind and the Markdown under the mark.
pub fn callout(quote: &str) -> Option<(Callout, &str)> {
    let (mark, rest) = quote.split_once('\n').unwrap_or((quote, ""));
    let kind = mark.trim().strip_prefix("[!")?.strip_suffix(']')?;
    let kind = match kind.to_ascii_lowercase().as_str() {
        "note" => Callout::Note,
        "tip" => Callout::Tip,
        "important" => Callout::Important,
        "warning" => Callout::Warning,
        "caution" => Callout::Caution,
        _ => return None,
    };
    Some((kind, rest))
}

/// A message cut where its sections are.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// Markdown as it is.
    Text(String),
    /// `<details><summary>title</summary>`: closed until opened. The title is Markdown.
    Section { title: String, blocks: Vec<Block> },
}

pub fn blocks(text: &str) -> Vec<Block> {
    split(text, 0)
}

/// The fence a line opens or closes: its marks, and what follows them.
fn fence_of(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start_matches([' ', '\t']);
    let mark = line.chars().next().filter(|&c| c == '`' || c == '~')?;
    let length = line.len() - line.trim_start_matches(mark).len();
    (length >= 3).then(|| line.split_at(length))
}

/// The fence open after this line, "" for none.
fn fence_after<'a>(open: &'a str, line: &'a str) -> &'a str {
    match fence_of(line) {
        Some((ticks, after)) if open.is_empty() && !(ticks.starts_with('`') && after.contains('`')) => ticks,
        Some((ticks, after)) if !open.is_empty() && ticks.starts_with(open) && after.trim().is_empty() => "",
        _ => open,
    }
}

/// The title of the section these lines open, and the length of its opening tags.
fn opening(text: &str) -> Option<(&str, usize)> {
    fn after<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
        text.get(..tag.len())?.eq_ignore_ascii_case(tag).then(|| &text[tag.len()..])
    }
    let indented = text.trim_start_matches(' ');
    if text.len() - indented.len() > 3 {
        return None;
    }
    let inside = after(after(indented, "<details>")?.trim_start(), "<summary>")?;
    let end = inside.to_ascii_lowercase().find("</summary>")?;
    let title = &inside[..end];
    // a blank line ends the paragraph: the tag is not closed
    let lines: Vec<&str> = title.split('\n').collect();
    let blank = lines.len() > 2 && lines[1..lines.len() - 1].iter().any(|line| line.trim().is_empty());
    (!blank).then(|| (title.trim(), text.len() - inside.len() + end + "</summary>".len()))
}

/// A section's content and the length it takes with its closing tag; all of it when never closed. Tags shown as code
/// neither open nor close one.
fn section_body(text: &str) -> (&str, usize) {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^[ \t]*(?:`{3,}|~{3,}).*$|`[^`\n]+`|<details>|</details>").expect("a fixed pattern"));
    let mut depth = 1;
    let mut fence = "";
    for mark in MARKS.find_iter(text).map_while(Result::ok) {
        let found = mark.as_str();
        if fence_of(found).is_some() {
            fence = fence_after(fence, found);
        } else if fence.is_empty() && found.starts_with('<') {
            if found.starts_with("</") {
                depth -= 1;
            } else {
                depth += 1;
            }
            if depth == 0 {
                return (&text[..mark.start()], mark.end());
            }
        }
    }
    (text, text.len())
}

fn split(text: &str, depth: usize) -> Vec<Block> {
    fn keep(blocks: &mut Vec<Block>, part: &str) {
        let part = part.trim_matches('\n');
        if !part.trim().is_empty() {
            blocks.push(Block::Text(part.into()));
        }
    }
    let mut blocks = Vec::new();
    let (mut start, mut at, mut fence) = (0, 0, "");
    while at < text.len() {
        if fence.is_empty()
            && depth < MAX_SECTION_DEPTH
            && let Some((title, length)) = opening(&text[at..])
        {
            let (body, taken) = section_body(&text[at + length..]);
            keep(&mut blocks, &text[start..at]);
            blocks.push(Block::Section { title: title.into(), blocks: split(body.trim(), depth + 1) });
            at += length + taken;
            start = at;
            continue;
        }
        let line_end = text[at..].find('\n').map_or(text.len(), |end| at + end + 1);
        fence = fence_after(fence, text[at..line_end].trim_end_matches(['\r', '\n']));
        at = line_end;
    }
    keep(&mut blocks, &text[start..]);
    blocks
}
