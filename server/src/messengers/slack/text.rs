//! A text as Slack takes it: `rich_text` blocks, never its own markup, which a text could forge.

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use serde_json::{Value, json};

use crate::{
    base::text,
    messengers::telegram::{address_pattern, link_pattern},
};

static INLINE: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"{}|\*\*([^*\n]+)\*\*|`([^`\n]+)`|({})", link_pattern(), address_pattern())));
static FENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^```[^\n]*\n((?s:.*?))\n?^```[ \t]*$"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^#{1,6} +(.+?)\**$"));
static BULLET: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^([ \t]*)[-*] +"));
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| pattern(r"<((?:https?|mailto):[^|>]+)(?:\|[^>]*)?>"));

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of ours")
}

fn words(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

fn styled(text: &str, style: &str) -> Value {
    json!({ "type": "text", "text": text, "style": { style: true } })
}

/// The links, bold and code of a text; a heading is a bold line.
fn inline(source: &str) -> Vec<Value> {
    let source = HEADING.replace_all(source, |found: &Captures<'_, str>| format!("**{}**", found[1].replace("**", ""))).into_owned();
    let source = BULLET.replace_all(&source, "${1}• ").into_owned();
    let mut found = Vec::new();
    let mut from = 0;
    for part in INLINE.captures_iter(source.as_str()).map_while(Result::ok) {
        let whole = part.get(0).expect("a match has its whole");
        found.extend((whole.start() > from).then(|| words(&source[from..whole.start()])));
        let at = |group: usize| part.get(group).map(|part| part.as_str());
        found.push(match (at(2), at(3), at(4)) {
            (Some(address), ..) => json!({ "type": "link", "url": address, "text": at(1) }),
            (_, Some(bold), _) => styled(bold, "bold"),
            (_, _, Some(code)) => styled(code, "code"),
            _ => json!({ "type": "link", "url": whole.as_str() }),
        });
        from = whole.end();
    }
    found.extend((from < source.len()).then(|| words(&source[from..])));
    found
}

fn section(elements: Vec<Value>) -> Option<Value> {
    (!elements.is_empty()).then(|| json!({ "type": "rich_text_section", "elements": elements }))
}

fn block(source: &str) -> Option<Value> {
    (!text::trim(source).is_empty()).then(|| json!({ "type": "rich_text_preformatted", "elements": [words(source)] }))
}

/// The Markdown of the agents.
pub fn rich_text(source: &str) -> Value {
    let mut elements = Vec::new();
    let mut from = 0;
    for fence in FENCE.captures_iter(source).map_while(Result::ok) {
        let whole = fence.get(0).expect("a match has its whole");
        let before = &source[from..whole.start()];
        elements.extend(section(inline(before.strip_suffix('\n').unwrap_or(before))));
        elements.extend(block(&fence[1]));
        from = whole.end();
        from += usize::from(source[from..].starts_with('\n'));
    }
    elements.extend(section(inline(&source[from..])));
    json!({ "type": "rich_text", "elements": elements })
}

/// A text as written: its title in bold, the rest in a block, and what is noted under it.
pub fn raw_text(source: &str, note: Option<&str>) -> Value {
    let (title, rest) = source.split_once('\n').unwrap_or((source, ""));
    let title = (!title.is_empty()).then(|| styled(title, "bold")).into_iter().collect();
    let elements: Vec<Value> = [section(title), block(rest), section(note.map(words).into_iter().collect())].into_iter().flatten().collect();
    json!({ "type": "rich_text", "elements": elements })
}

/// A text where Slack would read its markup: nothing of it is.
pub fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// What the user wrote, as they wrote it.
pub fn unescaped(text: &str) -> String {
    ADDRESS.replace_all(text, "${1}").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_markdown_of_an_agent() {
        let said = rich_text("# Done\nSee [the PR](https://x.net/1), **now**, `npm test` or https://y.net.\n- one\n```sh\nls <a>\n```\nend");
        let elements = said["elements"].as_array().unwrap();
        assert_eq!(
            elements[0]["elements"],
            json!([
                { "type": "text", "text": "Done", "style": { "bold": true } },
                { "type": "text", "text": "\nSee " },
                { "type": "link", "url": "https://x.net/1", "text": "the PR" },
                { "type": "text", "text": ", " },
                { "type": "text", "text": "now", "style": { "bold": true } },
                { "type": "text", "text": ", " },
                { "type": "text", "text": "npm test", "style": { "code": true } },
                { "type": "text", "text": " or " },
                { "type": "link", "url": "https://y.net" },
                { "type": "text", "text": ".\n• one" },
            ])
        );
        assert_eq!(elements[1], json!({ "type": "rich_text_preformatted", "elements": [{ "type": "text", "text": "ls <a>" }] }));
        assert_eq!(elements[2]["elements"], json!([{ "type": "text", "text": "end" }]));
    }

    #[test]
    fn writes_a_request_as_it_is() {
        let said = raw_text("Sova asks: Bash\nrm **x** <!channel>", Some("Allowed."));
        assert_eq!(said["elements"][0]["elements"][0], json!({ "type": "text", "text": "Sova asks: Bash", "style": { "bold": true } }));
        assert_eq!(said["elements"][1]["elements"][0]["text"], "rm **x** <!channel>");
        assert_eq!(said["elements"][2]["elements"][0]["text"], "Allowed.");
    }

    #[test]
    fn reads_what_the_user_wrote() {
        assert_eq!(unescaped("see <https://x.net/a?b=1&amp;c|x.net> &lt;b&gt; &amp;amp;"), "see https://x.net/a?b=1&c <b> &amp;");
        assert_eq!(escaped("<!channel> & co"), "&lt;!channel&gt; &amp; co");
    }
}
