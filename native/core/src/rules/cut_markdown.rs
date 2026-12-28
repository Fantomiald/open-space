//! The fence of a Markdown code block, followed line by line (shared/cut-markdown.ts).

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::js;

/// The fence open after `line`, `open` being the one open before it; empty when none is.
pub fn fence_after<'a>(open: &'a str, line: &'a str) -> &'a str {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| js::regex("^ {0,3}(`{3,}|~{3,})"));
    let mark = FENCE.captures(line).ok().flatten().and_then(|found| found.get(1)).map_or("", |mark| mark.as_str());
    if open.is_empty() {
        mark
    } else if mark.starts_with(open) && js::trim(line) == mark {
        ""
    } else {
        open
    }
}
