//! The diffs of the files a session changes, from what Claude Code says of its own Edit, MultiEdit and Write calls.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::sessions::activity::permission_detail;
use shared::lists::js;
use shared::types::{DiffHunk, FileDiff, Num};

use crate::base::config::resolve;
use crate::base::json::{Value, as_array, as_json, as_number, as_string, stringify_pretty};
use crate::base::text;
use crate::files::guard::paths::is_within;

/// The tools whose result carries a diff of their file.
pub const DIFF_TOOLS: [&str; 3] = ["Edit", "MultiEdit", "Write"];
/// The lines a diff keeps (the rest is counted, not kept: the thread shows a change, the session's log stays small).
pub const MAX_DIFF_LINES: usize = 400;

/// A request's whole text; `whole` false when something of what it asks for is not in it.
#[derive(Debug, Clone, PartialEq)]
pub struct WholeRequest {
    pub text: String,
    pub whole: bool,
}

const MAX_LINE: usize = 400;
const CONTEXT: usize = 3;
const MAX_READ: u64 = 2_000_000;

/// The file's path from the session's folder when it is inside it, else whole.
fn shown_path(file: &str, cwd: Option<&str>) -> String {
    let Some(cwd) = cwd.filter(|cwd| !cwd.is_empty()) else { return file.to_owned() };
    let (from, to) = (resolve(cwd), resolve(file));
    if !is_within(&from, &to) {
        return file.to_owned();
    }
    let relative: PathBuf = to.components().skip(from.components().count()).collect();
    match relative.to_str() {
        Some(relative) if !relative.is_empty() && !relative.starts_with("..") => relative.to_owned(),
        _ => file.to_owned(),
    }
}

/// The diff of an Edit, MultiEdit or Write call from its result (checked with 2.1.318, fixtures/edit-turn.jsonl):
/// `structuredPatch` holds Claude Code's hunks; a Write that creates a file has an empty one, `type: "create"` and the
/// file's `content`. None for another tool, or a result without a change.
pub fn file_diff(tool: &str, result: &Value, cwd: Option<&str>) -> Option<FileDiff> {
    let file = as_string(&result["filePath"], "");
    if !DIFF_TOOLS.contains(&tool) || file.is_empty() {
        return None;
    }
    let created = result["type"] == "create";
    let hunks = if created {
        let content = as_string(&result["content"], "");
        let content = content.strip_suffix('\n').unwrap_or(content);
        let lines = if content.is_empty() { vec![] } else { content.split('\n').map(|line| format!("+{line}")).collect() };
        vec![DiffHunk { old_start: Num(0.0), new_start: Num(1.0), lines }]
    } else {
        as_array(&result["structuredPatch"])
            .iter()
            .map(|hunk| DiffHunk {
                old_start: Num(as_number(&hunk["oldStart"], 0.0)),
                new_start: Num(as_number(&hunk["newStart"], 0.0)),
                lines: as_array(&hunk["lines"]).iter().map(|line| as_string(line, "").to_owned()).collect(),
            })
            .collect()
    };
    to_file_diff(file, created, hunks, cwd, false)
}

/// `whole`: every line, however long, for what is asked rather than kept in the session's log.
fn to_file_diff(file: &str, created: bool, hunks: Vec<DiffHunk>, cwd: Option<&str>, whole: bool) -> Option<FileDiff> {
    let count = |sign: char| hunks.iter().flat_map(|hunk| &hunk.lines).filter(|line| line.starts_with(sign)).count();
    let (added, removed) = (count('+'), count('-'));
    if added == 0 && removed == 0 {
        return None;
    }
    let total: usize = hunks.iter().map(|hunk| hunk.lines.len()).sum();
    let (most, width) = if whole { (usize::MAX, usize::MAX) } else { (MAX_DIFF_LINES, MAX_LINE) };
    let mut room = most;
    let mut kept = vec![];
    for hunk in hunks {
        if room == 0 {
            break;
        }
        let lines: Vec<String> = hunk.lines.iter().take(room).map(|line| js::head(line, width)).collect();
        room -= lines.len();
        kept.push(DiffHunk { lines, ..hunk });
    }
    Some(FileDiff { path: shown_path(file, cwd), created, added: Num(added as f64), removed: Num(removed as f64), hunks: kept, truncated: total > most })
}

/// The file as it is now, or "" when it does not exist; None when it cannot be read or is too big to compare.
fn current_text(file: &Path) -> Option<String> {
    let missing = |error: std::io::Error| (error.kind() == ErrorKind::NotFound).then(String::new);
    match fs::metadata(file) {
        // a pipe or a device would hold the server's only thread for as long as nobody writes to it
        Ok(found) if !found.is_file() || found.len() > MAX_READ => None,
        Ok(_) => fs::read(file).map_or_else(missing, |bytes| Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) => missing(error),
    }
}

fn text_lines(text: &str) -> Vec<&str> {
    text.strip_suffix('\n').unwrap_or(text).split('\n').collect()
}

/// The line where `part` starts in `text`, from 1; 1 when it is not found.
fn line_of(text: &str, part: &str) -> usize {
    let at = if part.is_empty() { None } else { text.find(part) };
    at.map_or(1, |at| text[..at].matches('\n').count() + 1)
}

/// `before` replaced by `after` from line `at`, their common first and last lines kept as a few lines of context.
pub fn change_hunk(before: &[&str], after: &[&str], at: usize) -> DiffHunk {
    let start = before.iter().zip(after).take_while(|(one, other)| one == other).count();
    let end = before[start..].iter().rev().zip(after[start..].iter().rev()).take_while(|(one, other)| one == other).count();
    let lead = start.saturating_sub(CONTEXT);
    let marked = |sign: char, lines: &[&str]| lines.iter().map(|line| format!("{sign}{line}")).collect::<Vec<_>>();
    let tail = before.len() - end;
    let lines = [
        marked(' ', &before[lead..start]),
        marked('-', &before[start..tail]),
        marked('+', &after[start..after.len() - end]),
        marked(' ', &before[tail..(tail + CONTEXT).min(before.len())]),
    ]
    .concat();
    let first = Num((at + lead) as f64);
    DiffHunk { old_start: first, new_start: first, lines }
}

/// The edits of a call: each of a MultiEdit's, else its input itself.
fn edits_of<'a>(tool: &str, input: &'a Value) -> &'a [Value] {
    if tool == "MultiEdit" { as_array(&input["edits"]) } else { std::slice::from_ref(input) }
}

/// What an Edit, MultiEdit or Write call asking for permission would change, from its input and the file as it is: shown in
/// the permission prompt, before the call runs. None for another tool, a change that changes nothing, or a file too big to
/// read.
pub fn request_diff(tool: &str, input: &Value, cwd: Option<&str>, whole: bool) -> Option<FileDiff> {
    let file = as_string(&input["file_path"], "");
    if !DIFF_TOOLS.contains(&tool) || file.is_empty() {
        return None;
    }
    let current = current_text(Path::new(file))?;
    if tool == "Write" {
        let after = text_lines(as_string(&input["content"], ""));
        if current.is_empty() {
            let lines = after.iter().map(|line| format!("+{line}")).collect();
            return to_file_diff(file, true, vec![DiffHunk { old_start: Num(0.0), new_start: Num(1.0), lines }], cwd, whole);
        }
        return to_file_diff(file, false, vec![change_hunk(&text_lines(&current), &after, 1)], cwd, whole);
    }
    let hunks = edits_of(tool, input)
        .iter()
        .map(|edit| {
            let before = as_string(&edit["old_string"], "");
            let after: Vec<&str> = as_string(&edit["new_string"], "").split('\n').collect();
            change_hunk(&before.split('\n').collect::<Vec<_>>(), &after, line_of(&current, before))
        })
        .collect();
    to_file_diff(file, false, hunks, cwd, whole)
}

/// One file's change as text: its path, then every line of its diff, or else the rest of its input.
fn change_text(tool: &str, input: &Value, cwd: &str) -> WholeRequest {
    let file = permission_detail(tool, input, cwd, false);
    let mut rest = as_json(input).clone();
    rest.retain(|key, _| key != "file_path" && key != "notebook_path");
    let diff = request_diff(tool, input, Some(cwd), true);
    if diff.is_none() && rest.is_empty() {
        return WholeRequest { text: file, whole: false };
    }
    let edits = edits_of(tool, input);
    let body = match diff {
        Some(diff) => {
            let mut lines = vec![];
            for (index, hunk) in diff.hunks.into_iter().enumerate() {
                if index > 0 {
                    lines.push(format!("@@ line {} @@", text::number(hunk.new_start.0)));
                }
                if edits.get(index).is_some_and(|edit| edit["replace_all"] == true) {
                    lines.push("replace_all: true".to_owned());
                }
                lines.extend(hunk.lines);
            }
            lines.join("\n")
        }
        None => stringify_pretty(&rest),
    };
    let text = [file, body].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
    WholeRequest { text, whole: true }
}

/// All that a request to change files asks for, for an answer given without the page: nothing cut. An external agent's call
/// may change several files, those after the first in `others` (acp-lines.ts).
pub fn whole_change(tool: &str, input: &Value, cwd: &str) -> WholeRequest {
    let mut first = as_json(input).clone();
    let others = first.shift_remove("others").unwrap_or_default();
    let mut changes = vec![change_text(tool, &Value::Object(first), cwd)];
    changes.extend(as_array(&others).iter().map(|other| change_text(if as_json(other).contains_key("content") { "Write" } else { "Edit" }, other, cwd)));
    let whole = changes.iter().all(|change| change.whole);
    WholeRequest { text: changes.into_iter().map(|change| change.text).collect::<Vec<_>>().join("\n\n"), whole }
}

#[cfg(test)]
mod tests;
