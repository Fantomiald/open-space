//! A text as Telegram takes it: its links, its pieces, its commands.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde::Serialize;
use shared::lists::js::{SPACES, byte_at, len, trim};
use unicode_segmentation::UnicodeSegmentation;

use super::{MAX_TEXT, PIECE};

/// A tappable part of a message: a label with its address, or a bare address. Offsets count UTF-16 units, as in JavaScript.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entity {
    TextLink { offset: usize, length: usize, url: String },
    Url { offset: usize, length: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Formatted {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entities: Option<Vec<Entity>>,
}

/// The source of a pattern for `[label](https://…)`, its label and its address captured.
pub fn link_pattern() -> String {
    format!(r"\[([^\]\n]+)\]\((https?://[^{SPACES})]+)\)")
}

/// The source of a pattern for a bare address: the punctuation that ends a sentence is not part of the address before it.
pub fn address_pattern() -> String {
    format!(r#"https?://[^{SPACES}<>]*[^{SPACES}<>.,;:!?)\]'"]"#)
}

static MARKDOWN_LINK: LazyLock<Regex> = LazyLock::new(|| pattern(&link_pattern()));
static BARE_URL: LazyLock<Regex> = LazyLock::new(|| pattern(&address_pattern()));
static COMMAND: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"^/([A-Za-z_]+)(?:@[A-Za-z0-9_]+)?(?:[{SPACES}]+((?s:.*)))?$")));

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of ours")
}

/// A text as sendMessage takes it: each Markdown link `[label](https://…)` becomes its label, tappable. The agents write
/// links that way; without entities Telegram shows the brackets and the address. A text without links goes as it is
/// (Telegram finds its bare addresses); with links, its bare addresses are marked too, so they stay tappable whatever
/// Telegram does with a message that brings its own entities. Never cut: a long text is sent in pieces.
pub fn formatted(source: &str) -> Formatted {
    let (mut text, mut units, mut from) = (String::new(), 0, 0);
    let mut links = Vec::new();
    for found in MARKDOWN_LINK.captures_iter(source).map_while(Result::ok) {
        let (Some(whole), Some(label), Some(url)) = (found.get(0), found.get(1), found.get(2)) else { continue };
        let before = &source[from..whole.start()];
        units += len(before);
        text.push_str(before);
        let length = len(label.as_str());
        links.push((units..units + length, url.as_str().to_owned()));
        units += length;
        text.push_str(label.as_str());
        from = whole.end();
    }
    if links.is_empty() {
        return Formatted { text: source.to_owned(), entities: None };
    }
    text.push_str(&source[from..]);
    let bare: Vec<(usize, Entity)> = BARE_URL
        .find_iter(&text)
        .map_while(Result::ok)
        .map(|found| (len(&text[..found.start()]), found))
        .filter(|(offset, _)| !links.iter().any(|(label, _)| label.contains(offset)))
        .map(|(offset, found)| (offset, Entity::Url { offset, length: len(found.as_str()) }))
        .collect();
    let mut entities: Vec<(usize, Entity)> =
        links.into_iter().map(|(label, url)| (label.start, Entity::TextLink { offset: label.start, length: label.len(), url })).chain(bare).collect();
    entities.sort_by_key(|(offset, _)| *offset);
    Formatted { text, entities: Some(entities.into_iter().map(|(_, entity)| entity).collect()) }
}

/// Where to cut a text longer than `max` when no line nor space allows it: between two characters as they are seen.
fn cut_in_word(text: &str, max: usize) -> usize {
    let limit = byte_at(text, max);
    let at = text.grapheme_indices(true).map(|(at, _)| at).take_while(|&at| at <= limit).last().unwrap_or(0);
    match (at, limit) {
        // a limit under the first character, which cannot be cut in two: it goes whole
        (0, 0) => text.chars().next().map_or(0, char::len_utf8),
        // one character longer than a message: cut inside it
        (0, _) => limit,
        _ => at,
    }
}

/// Where the first piece of a text longer than `max` ends: after a paragraph, a line or a word, never inside a link.
fn cut_at(text: &str, max: usize) -> usize {
    let head = &text[..byte_at(text, max)];
    let past_half = |at: &usize| len(&head[..*at]) * 2 > max;
    let line = head.rfind('\n');
    let at = if let Some(paragraph) = head.rfind("\n\n").filter(past_half) {
        paragraph + 2
    } else if let Some(line) = line.filter(past_half) {
        line + 1
    } else if let Some(space) = head.rfind(' ').max(line) {
        space + 1
    } else {
        cut_in_word(text, max)
    };
    MARKDOWN_LINK.find_iter(text).map_while(Result::ok).take_while(|link| link.start() < at).find(|link| link.start() > 0 && link.end() > at).map_or(at, |link| link.start())
}

/// A text in pieces of at most `max` UTF-16 units that, put together, are the text to the character.
pub fn split(source: &str, max: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = source;
    while byte_at(rest, max) < rest.len() {
        let (part, after) = rest.split_at(cut_at(rest, max));
        parts.push(part.to_owned());
        rest = after;
    }
    if !rest.is_empty() {
        parts.push(rest.to_owned());
    }
    parts
}

/// The messages a text takes: itself when Telegram takes it whole, else numbered ones.
pub fn pieces(text: &str) -> Vec<String> {
    if len(text) <= MAX_TEXT {
        return vec![text.to_owned()];
    }
    numbered(text, PIECE)
}

/// The room of a number, "999/999" and its line break.
pub const HEADER: usize = 8;

/// A text in numbered messages of at most `piece`. The number comes first: Telegram trims the start of a message.
pub fn numbered(text: &str, piece: usize) -> Vec<String> {
    let parts = split(text, piece - HEADER);
    let count = parts.len();
    parts.into_iter().enumerate().map(|(index, part)| format!("{}/{count}\n{part}", index + 1)).collect()
}

/// A command and what follows it: "/run ticket PROJ-12" gives ("run", "ticket PROJ-12"); None for plain words.
pub fn parse_command(text: &str) -> Option<(String, String)> {
    let found = COMMAND.captures(trim(text)).ok().flatten()?;
    Some((found.get(1)?.as_str().to_ascii_lowercase(), trim(found.get(2).map_or("", |rest| rest.as_str())).to_owned()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::messengers::telegram::GAP_MS;

    fn link(offset: usize, length: usize, url: &str) -> Entity {
        Entity::TextLink { offset, length, url: url.to_owned() }
    }

    /// turns a Markdown link into a tappable label and leaves the rest as it is
    #[test]
    fn turns_a_markdown_link_into_a_tappable_label() {
        let said = formatted("Merged [app #12](https://github.com/acme/app/pull/12), see [PROJ-3](https://acme.atlassian.net/browse/PROJ-3).");
        assert_eq!(said.text, "Merged app #12, see PROJ-3.");
        assert_eq!(said.entities, Some(vec![link(7, 7, "https://github.com/acme/app/pull/12"), link(20, 6, "https://acme.atlassian.net/browse/PROJ-3")]));
        assert_eq!(
            serde_json::to_value(formatted("[a](https://x.net) https://y.net")).unwrap(),
            json!({ "text": "a https://y.net", "entities": [{ "type": "text_link", "offset": 0, "length": 1, "url": "https://x.net" }, { "type": "url", "offset": 2, "length": 13 }] })
        );
    }

    /// sends a text without links unchanged, so Telegram finds its bare addresses itself
    #[test]
    fn sends_a_text_without_links_unchanged() {
        let source = "Done. https://example.com/a [not a link] (nor this)";
        assert_eq!(serde_json::to_value(formatted(source)).unwrap(), json!({ "text": source }));
    }

    /// keeps bare addresses tappable next to links, without the punctuation that ends a sentence
    #[test]
    fn keeps_bare_addresses_tappable_next_to_links() {
        let said = formatted("[PR](https://g.com/p/1) and https://env.example.com/changes/42.");
        assert_eq!(said.text, "PR and https://env.example.com/changes/42.");
        assert_eq!(said.entities.unwrap()[1], Entity::Url { offset: 7, length: 34 });
    }

    /// counts offsets in UTF-16 units, as Telegram does
    #[test]
    fn counts_offsets_in_utf16_units() {
        assert_eq!(formatted("Prévu 🚀 [É-1](https://x.net/É-1)").entities, Some(vec![link(9, 3, "https://x.net/É-1")]));
    }

    /// never cuts a text: a longer one is for the caller to send in pieces
    #[test]
    fn never_cuts_a_text() {
        let said = formatted(&format!("{} [tail](https://x.net/t)", "a".repeat(5000)));
        assert_eq!(said.text, format!("{} tail", "a".repeat(5000)));
        assert_eq!(said.entities, Some(vec![link(5001, 4, "https://x.net/t")]));
        assert_eq!(len(&formatted(&"b".repeat(5000)).text), 5000);
    }

    fn whole(parts: &[String], source: &str, max: usize) {
        assert_eq!(parts.concat(), source);
        assert!(parts.iter().all(|part| !part.is_empty() && len(part) <= max), "{:?}", parts.iter().map(|part| len(part)).collect::<Vec<_>>());
    }

    /// leaves a short text whole, spaces around it included, and gives nothing for an empty one
    #[test]
    fn leaves_a_short_text_whole() {
        assert_eq!(split("  Done.\n", MAX_TEXT), ["  Done.\n"]);
        assert!(split("", MAX_TEXT).is_empty());
    }

    /// cuts after a paragraph, else a line, else a word, and keeps the separator before the cut
    #[test]
    fn cuts_after_a_paragraph_a_line_or_a_word() {
        let (a, b, c) = ("a".repeat(50), "b".repeat(10), "c".repeat(30));
        assert_eq!(split(&format!("{a}\n\n{b}\n{c}"), 80), [format!("{a}\n\n"), format!("{b}\n{c}")]);
        let b = "b".repeat(20);
        assert_eq!(split(&format!("{a}\n{b} {c}"), 80), [format!("{a}\n"), format!("{b} {c}")]);
        let b = "b".repeat(40);
        assert_eq!(split(&format!("{a} {b}"), 80), [format!("{a} "), b]);
    }

    /// does not cut a word that fits in a message, even when the only space is near the start
    #[test]
    fn does_not_cut_a_word_that_fits() {
        let word = "c".repeat(18);
        assert_eq!(split(&format!("ab {word}"), 20), ["ab ", &word]);
        assert_eq!(split(&format!("ab\ncd {word}"), 20), ["ab\ncd ", &word]);
    }

    /// gives back every character of words, lines and indentation
    #[test]
    fn gives_back_every_character() {
        let words = (0..300).map(|index| format!("word{index}")).collect::<Vec<_>>().join(" ");
        let parts = split(&words, 100);
        whole(&parts, &words, 100);
        assert!(parts[..parts.len() - 1].iter().all(|part| part.ends_with(' ')));
        let numbered = (0..200).map(|index| format!("  line {index}")).collect::<Vec<_>>().join("\n");
        let lines = format!("\n  {numbered}\n\n\n  end  \n");
        whole(&split(&lines, 90), &lines, 90);
    }

    /// keeps a Markdown link in one piece
    #[test]
    fn keeps_a_markdown_link_in_one_piece() {
        let link = "[the pull request](https://github.com/acme/app/pull/12)";
        let text = format!("{} see {link} now", "a".repeat(40));
        let parts = split(&text, 60);
        assert!(parts.iter().any(|part| part.contains(link)), "{parts:?}");
        whole(&parts, &text, 60);
    }

    /// cuts a link longer than a message rather than looping on it
    #[test]
    fn cuts_a_link_longer_than_a_message() {
        let text = format!("[long](https://example.com/{}) end", "a".repeat(100));
        let parts = split(&text, 30);
        assert_eq!(parts[0], text[..30]);
        whole(&parts, &text, 30);
    }

    /// cuts a text without spaces at the limit, never inside a character
    #[test]
    fn cuts_at_the_limit_never_inside_a_character() {
        assert_eq!(split(&format!("{}🚀{}", "a".repeat(9), "b".repeat(10)), 10), ["a".repeat(9), format!("🚀{}", "b".repeat(8)), "bb".to_owned()]);
        for character in ["👨‍👩‍👧‍👦", "🇫🇷", "é", "x"] {
            let text = format!("a{}", character.repeat(100));
            let boundaries: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
            let parts = split(&text, 30);
            whole(&parts, &text, 30);
            let mut at = 0;
            for part in parts {
                assert!(boundaries.contains(&at), "{character} cut at {at}");
                at += part.len();
            }
        }
    }

    /// cuts a character bigger than a message, but not inside a surrogate pair, and always moves on
    #[test]
    fn cuts_a_character_bigger_than_a_message() {
        let giant = format!("e{}", "\u{301}".repeat(50));
        whole(&split(&giant, 10), &giant, 10);
        let joined = ["👩"; 10].join("\u{200d}");
        whole(&split(&joined, 10), &joined, 10);
        // a limit under one emoji: it goes whole, a String cannot hold half of it
        assert_eq!(split("🚀🚀", 1), ["🚀", "🚀"]);
        assert_eq!(split("ab🚀", 1), ["a", "b", "🚀"]);
    }

    fn body(piece: &str) -> &str {
        &piece[piece.find('\n').unwrap() + 1..]
    }

    /// goes as it is when Telegram takes it whole
    #[test]
    fn goes_as_it_is_when_telegram_takes_it_whole() {
        let text = "a".repeat(MAX_TEXT);
        assert_eq!(pieces(&text), std::slice::from_ref(&text));
    }

    /// goes as numbered messages, the header first, when it is one character too long
    #[test]
    fn goes_as_numbered_messages_when_one_too_long() {
        let parts = pieces(&"a".repeat(MAX_TEXT + 1));
        assert_eq!(parts.iter().map(|part| part.split('\n').next().unwrap()).collect::<Vec<_>>(), ["1/2", "2/2"]);
        assert_eq!(parts.iter().map(|part| body(part)).collect::<String>(), "a".repeat(MAX_TEXT + 1));
    }

    /// gives six messages for 20,000 characters, each with room left on it
    #[test]
    fn gives_six_messages_for_twenty_thousand_characters() {
        let text = "word ".repeat(4000);
        let parts = pieces(&text);
        assert_eq!(parts.len(), 6);
        assert!(parts.iter().all(|part| len(part) <= PIECE));
        assert_eq!(parts.iter().map(|part| body(part)).collect::<String>(), text);
    }

    /// leaves a second between two messages to the same chat
    #[test]
    fn leaves_a_second_between_two_messages() {
        assert_eq!(GAP_MS, 1000);
    }

    #[test]
    fn reads_a_command_and_what_follows_it() {
        // printed by node 24
        let command = |name: &str, rest: &str| Some((name.to_owned(), rest.to_owned()));
        assert_eq!(parse_command(" /Run@office_bot  ticket PROJ-12\nmore \u{feff}"), command("run", "ticket PROJ-12\nmore"));
        assert_eq!(parse_command("/sessions"), command("sessions", ""));
        assert_eq!(parse_command("/new\u{a0}x"), command("new", "x"));
        for plain in ["hello /run", "/run-now", "/", "/é", "/\u{17f}top", "/run\u{85}x"] {
            assert_eq!(parse_command(plain), None, "{plain:?}");
        }
    }
}
