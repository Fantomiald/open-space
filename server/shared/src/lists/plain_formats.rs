//! shared/plain-formats.ts: a section and a callout as plain text, where Snowkite does not draw them.

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex, RegexBuilder};

use super::js::{self, SPACES};

/// What ends a line for a JavaScript regex, for a class of ours: Rust's knows "\n" alone.
const BREAKS: &str = r"\n\r\u{2028}\u{2029}";

/// Code (kept as it is), a section's opening, its closing, a callout's marker.
static FORMATS: LazyLock<Regex> = LazyLock::new(|| {
    // `^` and `$` of the page: after and before any of these
    let start = format!("(?<![^{BREAKS}])");
    let end = format!(r"(?=[{BREAKS}]|\z)");
    let code = format!(r"{start}[ \t]*(`{{3,}}|~{{3,}})[\s\S]*?(?:{start}[ \t]*\2[^{BREAKS}]*{end}|\z)|`[^`\n]+`");
    let summary = format!(r"<details>[{SPACES}]*<summary>([^\n]*?)</summary>[{SPACES}]*|[{SPACES}]*</details>");
    let callout = format!(r"{start}([ \t]*> ?)\[!(?:note|tip|important|warning|caution)\][ \t]*(?:\n[ \t]*> ?|{end})");
    // a long message is read one character at a time: the default limit would give up on it
    RegexBuilder::new(&format!("(?i)({code})|{summary}|{callout}")).backtrack_limit(usize::MAX).build().expect("a pattern of this code")
});

pub fn without_formats(text: &str) -> String {
    let plain = |found: &Captures<'_, str>| match (found.get(1), found.get(3)) {
        (Some(code), _) => code.as_str().to_owned(),
        (None, Some(title)) => format!("{}\n", js::trim(title.as_str())),
        (None, None) => found.get(4).map_or_else(String::new, |quote| quote.as_str().to_owned()),
    };
    // a text too much for the regex is shown as it was written
    FORMATS.try_replacen(text, 0, plain).map_or_else(|_| text.to_owned(), std::borrow::Cow::into_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a section and a callout read as plain text where Snowkite does not draw them
    #[test]
    fn a_section_and_a_callout_read_as_plain_text() {
        assert_eq!(without_formats("Avant\n\n<details><summary>Le détail</summary>\n\n- un\n\n</details>\n\nAprès"), "Avant\n\nLe détail\n- un\n\nAprès");
        assert_eq!(without_formats("> [!WARNING]\n> Sauvegarde avant.\n> Puis lance."), "> Sauvegarde avant.\n> Puis lance.");
        assert_eq!(without_formats("coupé <details>\n<summary>Titre</summary>\nle dé"), "coupé Titre\nle dé");
    }

    /// code and ordinary text stay as they are
    #[test]
    fn code_and_ordinary_text_stay() {
        for text in [
            "```html\n<details><summary>x</summary>y</details>\n```",
            "```md\n> [!NOTE]\n> x",
            "La balise `</details>` ferme.",
            "> une citation",
            "a [!NOTE] b",
            "```mermaid\ngraph TD\nA-->B\n```",
        ] {
            assert_eq!(without_formats(text), text);
        }
    }

    #[test]
    fn ends_a_line_where_javascript_does() {
        for end in ["\r", "\u{2028}", "\u{2029}"] {
            let code = format!("a{end}```{end}<details><summary>x</summary>");
            assert_eq!(without_formats(&code), code, "a fence opens on any new line");
            assert_eq!(without_formats(&format!("> [!NOTE]{end}> x")), format!("> {end}> x"));
        }
    }

    #[test]
    fn reads_the_lines_of_windows_and_the_longest_messages() {
        assert_eq!(without_formats("> [!NOTE]\r\n> x"), "> \r\n> x", "as the page leaves it");
        let code = format!("```\n{}<details><summary>x</summary>", "a line of code\n".repeat(100_000));
        assert_eq!(without_formats(&code), code);
        let text = format!("{}</details>", "a line of text\n".repeat(100_000));
        assert_eq!(without_formats(&text), text.trim_end_matches("\n</details>"));
    }
}
