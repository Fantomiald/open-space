//! Result cards (the show_result tool): what is asked, and what the session's own commands gave, so that a card shows that
//! instead of what the agent says of them.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::lists::js;
use shared::types::{CheckStatus, Num, OfficeEvent, ResultCheck, ResultInfo, TestCount, ToolOutput};

use crate::base::json::{Value, as_array, as_number, as_string};
use crate::base::text;
use crate::files::guard::attachments::{SHOWN_EXTENSIONS, VIDEO_EXTENSIONS};

pub const MAX_RESULT_ITEMS: usize = 8;
pub const MAX_RESULT_CHECKS: usize = 5;
const MAX_TITLE: i64 = 80;
const MAX_LABEL: i64 = 60;
const COMMANDS_KEPT: usize = 200;
/// The lines of an output a pipeline's room keeps, at its start and at its end.
const ROOM_START: usize = 8;
const ROOM_END: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct ResultItem {
    pub path: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AskedCheck {
    pub command: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResultRequest {
    pub title: String,
    pub items: Vec<ResultItem>,
    pub checks: Vec<AskedCheck>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResultRefusal {
    NoTitle,
    NoItems,
    TooMany,
    NotVisual,
    OneCard,
    NotFound,
    NoProof,
    SameImage,
}

/// One line of at most `max`, its spaces made single.
fn line(value: &Value, max: i64) -> String {
    let words: Vec<&str> = as_string(value, "").split(js::is_space).filter(|word| !word.is_empty()).collect();
    text::slice(&words.join(" "), 0, Some(max))
}

fn is_visual(file: &str) -> bool {
    let extension = Path::new(file).extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    let extension = extension.as_str();
    SHOWN_EXTENSIONS.contains(&extension) || VIDEO_EXTENSIONS.contains(&extension) || ["jpeg", "html", "htm"].contains(&extension)
}

/// The card asked of show_result; why it is none.
pub fn read_result(args: &Value) -> Result<ResultRequest, ResultRefusal> {
    let title = line(&args["title"], MAX_TITLE);
    if title.is_empty() {
        return Err(ResultRefusal::NoTitle);
    }
    let items: Vec<ResultItem> = as_array(&args["items"])
        .iter()
        .map(|item| ResultItem { path: text::trim(as_string(&item["path"], "")).to_owned(), label: line(&item["label"], MAX_LABEL) })
        .filter(|item| !item.path.is_empty())
        .collect();
    if items.len() > MAX_RESULT_ITEMS {
        return Err(ResultRefusal::TooMany);
    }
    if !items.iter().all(|item| is_visual(&item.path)) {
        return Err(ResultRefusal::NotVisual);
    }
    let mut checks: Vec<AskedCheck> = Vec::new();
    for asked in as_array(&args["checks"]) {
        let (command, label) = match asked.as_str() {
            Some(command) => (command, String::new()),
            None => (as_string(&asked["command"], ""), line(&asked["label"], MAX_LABEL)),
        };
        let command = essence(command);
        if !command.is_empty() && checks.len() < MAX_RESULT_CHECKS && !checks.iter().any(|check| check.command == command) {
            checks.push(AskedCheck { command, label });
        }
    }
    if items.is_empty() && checks.is_empty() {
        return Err(ResultRefusal::NoItems);
    }
    Ok(ResultRequest { title, items, checks })
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a valid pattern")
}

/// what ends one command and starts another
static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| pattern(r"&&|;|\n|(?<![&>])&(?![&>])"));

fn split<'a>(command: &'a str, at: &Regex) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut from = 0;
    for found in at.find_iter(command).flatten() {
        parts.push(&command[from..found.start()]);
        from = found.end();
    }
    parts.push(&command[from..]);
    parts
}

fn said(parts: Vec<&str>) -> impl Iterator<Item = &str> {
    parts.into_iter().map(text::trim).filter(|part| !part.is_empty())
}

/// What a command does, the folder and the environment it sets first left out: agents write them or not from one call to
/// the next.
pub fn essence(command: &str) -> String {
    static LEADING_SETUP: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:\s*(?:cd|export|source|nvm use) [^|;&\n]*(?:&&|;|\n))+"));
    let setup = LEADING_SETUP.find(command).ok().flatten().map_or(0, |found| found.end());
    let kept = said(command[setup..].split("&&").collect()).collect::<Vec<_>>().join(" && ");
    if kept.is_empty() { text::trim(command).to_owned() } else { kept }
}

fn ends_with_command(command: &str, check: &str) -> bool {
    split(command, &SEPARATORS).last().is_some_and(|last| text::trim(last) == check)
}

/// Whether a finished command tells how `check` (an essence) ended: it is the same, or its last part, or a link of a chain
/// of `&&` alone. Never behind a pipe or `||`, which hide its exit code.
fn runs(command: &str, check: &str) -> bool {
    static HIDES: LazyLock<Regex> = LazyLock::new(|| pattern(r";|\|\||\n|(?<![&>])&(?![&>])"));
    if essence(command) == check || ends_with_command(command, check) {
        return true;
    }
    !HIDES.is_match(command).unwrap_or(true) && said(command.split("&&").collect()).any(|part| part == check)
}

/// Whether `check` is all a command does: only then is its failure the check's own.
fn is_alone(command: &str, check: &str) -> bool {
    static SETUP: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(?:cd|export|source|nvm use) [^|]*$"));
    essence(command) == check || (ends_with_command(command, check) && said(split(command, &SEPARATORS)).all(|part| part == check || SETUP.is_match(part).unwrap_or(false)))
}

struct Done {
    command: String,
    ok: bool,
    edits: u64,
    output: Option<ToolOutput>,
}

/// What the session's commands gave, read from its events.
#[derive(Default)]
pub struct CommandLog {
    running: HashMap<String, String>,
    done: VecDeque<Done>,
    edits: u64,
}

impl CommandLog {
    pub fn note(&mut self, ev: &OfficeEvent) {
        match ev {
            OfficeEvent::Act { id, tool, detail, .. } if tool == "Bash" => {
                self.running.insert(id.clone(), text::trim(detail).to_owned());
            }
            OfficeEvent::Diff { .. } => self.edits += 1,
            OfficeEvent::ActDone { id, ok, output, .. } => {
                let Some(command) = self.running.remove(id) else { return };
                // its end is not known: it goes on
                let left = |line: &String| line.starts_with("Command was manually backgrounded") || line.starts_with("Command running in background");
                if output.as_ref().is_some_and(|output| output.lines.iter().any(left)) {
                    return;
                }
                self.done.push_back(Done { command, ok: *ok, edits: self.edits, output: output.clone() });
                if self.done.len() > COMMANDS_KEPT {
                    self.done.pop_front();
                }
            }
            _ => {}
        }
    }

    pub fn check(&self, command: &str) -> ResultCheck {
        let check = |status, output, fixed| ResultCheck { command: command.to_owned(), label: None, status, output, fixed };
        let Some(last) = self.done.iter().rev().find(|each| runs(&each.command, command)) else { return check(CheckStatus::Unseen, None, false) };
        if !last.ok {
            return check(CheckStatus::Failed, last.output.clone(), false);
        }
        let failed_before = self.done.iter().any(|each| !each.ok && is_alone(&each.command, command));
        check(if last.edits < self.edits { CheckStatus::Stale } else { CheckStatus::Passed }, last.output.clone(), failed_before)
    }
}

/// A card as a pipeline's room keeps it: the outputs cut to their start and their end, the whole ones stay in the agent's
/// session.
pub fn short_result(result: &ResultInfo) -> ResultInfo {
    let mut result = result.clone();
    for output in result.checks.iter_mut().filter_map(|check| check.output.as_mut()).filter(|output| output.lines.len() > ROOM_START + ROOM_END) {
        let end = output.end.take().unwrap_or_else(|| output.lines.clone());
        output.end = Some(end[end.len().saturating_sub(ROOM_END)..].to_vec());
        output.lines.truncate(ROOM_START);
    }
    result
}

fn texts(value: &Value) -> Vec<String> {
    as_array(value).iter().filter_map(|each| each.as_str().map(str::to_owned)).collect()
}

fn stored_output(output: &Value) -> Option<ToolOutput> {
    let (lines, end) = (texts(&output["lines"]), texts(&output["end"]));
    if lines.is_empty() {
        return None;
    }
    let total = Some(as_number(&output["total"], 0.0)).filter(|total| *total != 0.0).unwrap_or(lines.len() as f64);
    let tests = &output["tests"];
    let tests = tests["passed"].as_f64().map(|passed| TestCount { passed: Num(passed), failed: Num(as_number(&tests["failed"], 0.0)) });
    Some(ToolOutput { lines, total: Num(total), read: false, image: None, end: (!end.is_empty()).then_some(end), tests })
}

/// A card read back from a file; None when it is not one.
pub fn stored_result(value: &Value) -> Option<ResultInfo> {
    let title = as_string(&value["title"], "");
    if title.is_empty() {
        return None;
    }
    let checks = as_array(&value["checks"]).iter().filter_map(|check| {
        let status = match as_string(&check["status"], "") {
            "passed" => CheckStatus::Passed,
            "failed" => CheckStatus::Failed,
            "stale" => CheckStatus::Stale,
            "unseen" => CheckStatus::Unseen,
            _ => return None,
        };
        let command = as_string(&check["command"], "");
        (!command.is_empty()).then(|| ResultCheck {
            command: command.to_owned(),
            label: Some(as_string(&check["label"], "").to_owned()).filter(|label| !label.is_empty()),
            status,
            output: stored_output(&check["output"]),
            fixed: check["fixed"] == true,
        })
    });
    Some(ResultInfo { title: title.to_owned(), labels: texts(&value["labels"]), checks: checks.collect() })
}

#[cfg(test)]
mod tests;
