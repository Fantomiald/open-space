//! What a session's tool calls gave back, kept short for the thread (`Preferences.detailedActions`): the lines a command
//! wrote, what a search found, how many lines a file read had.

use shared::lists::js;
use shared::types::{Num, ToolOutput};

use super::diffs::DIFF_TOOLS;
use super::test_count::test_count;
use crate::base::json::{Value, as_array, as_number, as_string};

/// The lines an output keeps (the rest is counted: the thread shows the start, the session's log stays small).
pub const MAX_OUTPUT_LINES: usize = 60;

/// The last lines a longer command output keeps besides.
const END_LINES: usize = 12;

const MAX_LINE: usize = 300;

/// What Claude Code adds to a result for the model only ("Prefer browser_batch…"), taken out.
fn without_reminders(text: &str) -> String {
    const OPEN: &str = "<system-reminder>";
    const CLOSE: &str = "</system-reminder>";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(OPEN) {
        let Some(close) = rest[open + OPEN.len()..].find(CLOSE) else { break };
        out.push_str(&rest[..open]);
        rest = &rest[open + OPEN.len() + close + CLOSE.len()..];
    }
    out.push_str(rest);
    out
}

/// The text of a tool result's content: a string, or text blocks.
fn text_of(content: &Value) -> String {
    match content.as_str() {
        Some(text) => text.to_owned(),
        None => as_array(content).iter().filter(|block| block["type"] == "text").map(|block| as_string(&block["text"], "")).collect::<Vec<_>>().join("\n"),
    }
}

/// What a call of `tool` gave back (checked with 2.1.318, fixtures/actions-turn.jsonl): the lines of its result's text, or
/// for a Read only how many lines the file had (`file.numLines`), as Claude Code shows it. None for the calls shown with
/// their diff (Edit, MultiEdit, Write) and for a result without text.
pub fn tool_output(tool: &str, content: &Value, result: &Value) -> Option<ToolOutput> {
    if DIFF_TOOLS.contains(&tool) {
        return None;
    }
    if tool == "Read" {
        let total = as_number(&result["file"]["numLines"], 0.0);
        return (total != 0.0).then(|| ToolOutput { lines: vec![], total: Num(total), read: true, image: None, end: None, tests: None });
    }
    let text = without_reminders(&text_of(content));
    let text = text.trim_end_matches(js::is_space);
    if text.is_empty() {
        return None;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let short = |kept: &[&str]| kept.iter().map(|line| js::head(line, MAX_LINE)).collect::<Vec<_>>();
    let command = tool == "Bash";
    Some(ToolOutput {
        lines: short(&lines[..lines.len().min(MAX_OUTPUT_LINES)]),
        total: Num(lines.len() as f64),
        read: false,
        image: None,
        end: (command && lines.len() > MAX_OUTPUT_LINES).then(|| short(&lines[lines.len() - END_LINES..])),
        tests: command.then(|| test_count(text)).flatten(),
    })
}

#[cfg(test)]
mod tests;
