//! How a file of a conversation opens, from its name, and a code or a table written in Markdown for [`Prose`](super::Prose) to draw.

use rune_kit::syntax::lang_for_path;
use snowkite_core::state::workspace::files::{Preview, preview_of};

use super::Kind;
use crate::desktop::preview::DOCUMENTS;

/// A text bigger than this is only offered for download: the viewer would choke on it.
const MAX_READ_BYTES: u64 = 5_000_000;
/// A document bigger than this is not handed to the system.
pub(super) const MAX_DOCUMENT_BYTES: u64 = 64 << 20;
/// Past these, a code is shown without its colours and a table as it is written.
const MAX_COLOURED: usize = 300_000;
const MAX_ROWS: usize = 500;
const MAX_COLUMNS: usize = 30;
const PLAIN: [&str; 2] = ["txt", "log"];
// kept as in src/state/reading.ts
const CODE: [&str; 54] = [
    "json", "yaml", "yml", "toml", "ts", "tsx", "js", "jsx", "mjs", "cjs", "css", "scss", "less", "vue", "svelte", "astro", "php", "py", "rb", "rs", "go", "java", "kt", "kts",
    "swift", "c", "h", "cpp", "hpp", "cc", "m", "mm", "cs", "sh", "bash", "zsh", "fish", "ps1", "sql", "graphql", "gql", "xml", "ini", "conf", "diff", "patch", "lua", "r", "dart",
    "ex", "exs", "proto", "tf", "gradle",
];
const DOCUMENT: [&str; 15] = ["doc", "docx", "xls", "xlsx", "ppt", "pptx", "pages", "numbers", "key", "rtf", "odt", "heic", "heif", "tif", "tiff"];

pub fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

/// None for what is only offered for download. A sound opens as a video does, where it has no player of its own.
pub fn reading(name: &str, size: u64) -> Option<Kind> {
    match preview_of(name) {
        Some(Preview::Pdf) => return Some(Kind::Pdf),
        Some(Preview::Video | Preview::Audio) => return Some(Kind::Video),
        Some(Preview::Image) => return Some(Kind::Picture),
        None => {}
    }
    let end = extension(name);
    let end = end.as_str();
    if DOCUMENT.contains(&end) {
        return (DOCUMENTS && size <= MAX_DOCUMENT_BYTES).then_some(Kind::Document);
    }
    let kind = match end {
        "html" | "htm" => Kind::Page,
        "md" | "markdown" => Kind::Markdown,
        "csv" | "tsv" => Kind::Table,
        _ if PLAIN.contains(&end) => Kind::Text,
        _ if CODE.contains(&end) => Kind::Code,
        _ => return None,
    };
    (size <= MAX_READ_BYTES).then_some(kind)
}

/// The code of `name` as a block of its language; None when it is too long to be coloured.
pub(super) fn code(name: &str, text: &str) -> Option<String> {
    if text.len() > MAX_COLOURED {
        return None;
    }
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    let end = if text.ends_with('\n') { "" } else { "\n" };
    Some(format!("{fence}{}\n{text}{end}{fence}", lang_for_path(name).unwrap_or_default()))
}

/// The rows of a CSV, whichever of "," ";" and a tab its first line uses most.
fn rows(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or_default();
    let between = [',', ';', '\t'].into_iter().rev().max_by_key(|mark| first.matches(*mark).count()).unwrap_or(',');
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => cell.extend(chars.next()),
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted && chars.peek() == Some(&'\n') => {}
            c if c == between && !quoted => row.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    rows
}

/// A CSV as a table; None when it is no table, or one too large to be drawn whole.
pub(super) fn table(text: &str) -> Option<String> {
    if text.len() > MAX_COLOURED {
        return None;
    }
    let rows = rows(text);
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
    if !(2..=MAX_COLUMNS).contains(&columns) || !(2..=MAX_ROWS).contains(&rows.len()) {
        return None;
    }
    let cell = |text: &str| {
        let mut out = String::new();
        for c in text.trim().chars() {
            if c == '\n' || c == '\r' {
                out.push(' ');
                continue;
            }
            if c.is_ascii_punctuation() && !matches!(c, '.' | ',' | ' ' | '/' | '%' | '\'' | '"' | '@') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let line = |row: &[String]| format!("| {} |\n", (0..columns).map(|at| row.get(at).map(|text| cell(text)).unwrap_or_default()).collect::<Vec<_>>().join(" | "));
    Some(format!("{}|{}\n{}", line(&rows[0]), "---|".repeat(columns), rows[1..].iter().map(|row| line(row)).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::{Kind, code, reading, rows, table};

    #[test]
    fn a_file_opens_as_what_its_name_says() {
        for (name, kind) in [
            ("a.PDF", Some(Kind::Pdf)),
            ("a.svg", Some(Kind::Picture)),
            ("a.mov", Some(Kind::Video)),
            ("a.html", Some(Kind::Page)),
            ("a.md", Some(Kind::Markdown)),
            ("a.csv", Some(Kind::Table)),
            ("a.log", Some(Kind::Text)),
            ("a.ts", Some(Kind::Code)),
            ("a.docx", cfg!(target_os = "macos").then_some(Kind::Document)),
            ("a.zip", None),
            ("a.mkv", None),
            ("a", None),
        ] {
            assert_eq!(reading(name, 9), kind, "{name}");
        }
        assert_eq!(reading("a.ts", 6_000_000), None, "too big to be read here");
    }

    #[test]
    fn a_code_cannot_leave_its_block() {
        assert_eq!(code("a.ts", "let a = 1;\n").unwrap(), "```typescript\nlet a = 1;\n```".replace("typescript", super::lang_for_path("a.ts").unwrap()));
        let inside = code("a.sh", "echo\n````\n# out").unwrap();
        assert!(inside.starts_with("`````") && inside.ends_with("\n`````"), "{inside}");
        assert!(code("a.ts", &"a".repeat(400_000)).is_none());
    }

    #[test]
    fn a_csv_is_read_with_its_quotes_and_its_own_separator() {
        assert_eq!(rows("a;b\r\n\"x;1\";\"say \"\"hi\"\"\"\n\n"), [["a", "b"], ["x;1", "say \"hi\""]]);
        assert_eq!(table("name,note\na|b,*c*\nd").unwrap(), "| name | note |\n|---|---|\n| a\\|b | \\*c\\* |\n| d |  |\n");
        assert_eq!(table("only words here"), None);
        assert_eq!(table(&"a,b\n".repeat(600)), None, "never cut without a word: shown as it is written");
    }
}
