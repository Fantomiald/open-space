use serde_json::json;
use shared::types::{Num, TestCount, ToolOutput};

use super::*;
use crate::base::fixture;
use crate::base::json::{Value, parse};

/// The results of actions-turn.jsonl (claude -p 2.1.318: a Bash printing seven lines, a Read of cart.js, a Grep):
/// each call's content and its structured result.
fn results() -> Vec<(Value, Value)> {
    std::fs::read_to_string(fixture("actions-turn.jsonl"))
        .unwrap()
        .lines()
        .filter_map(parse)
        .filter(|event| event["type"] == "user")
        .map(|event| (event["message"]["content"][0]["content"].clone(), event["tool_use_result"].clone()))
        .collect()
}

fn output(lines: &[&str], total: f64) -> ToolOutput {
    ToolOutput { lines: lines.iter().map(|line| (*line).to_owned()).collect(), total: Num(total), read: false, image: None, end: None, tests: None }
}

/// keeps the lines a command wrote, and how many there were
#[test]
fn keeps_the_lines_a_command_wrote() {
    let (content, result) = &results()[0];
    assert_eq!(tool_output("Bash", content, result), Some(output(&["ligne 1", "ligne 2", "ligne 3", "ligne 4", "ligne 5", "ligne 6", "ligne 7"], 7.0)));
}

/// only counts the lines of a file read, as Claude Code says it
#[test]
fn only_counts_the_lines_of_a_file_read() {
    let (content, result) = &results()[1];
    assert_eq!(tool_output("Read", content, result), Some(ToolOutput { read: true, ..output(&[], 8.0) }));
}

/// keeps what a search found
#[test]
fn keeps_what_a_search_found() {
    let (content, result) = &results()[2];
    let found = tool_output("Grep", content, result).unwrap();
    assert_eq!(found.lines[0], "cart.js:1:export function total(items) {");
    assert_eq!(found.total.0, found.lines.len() as f64);
}

/// leaves out what Claude Code adds for the model, and a call without output
#[test]
fn leaves_out_reminders_and_empty_output() {
    let content = json!([{ "type": "text", "text": "done" }, { "type": "text", "text": "<system-reminder>Prefer browser_batch.</system-reminder>" }]);
    assert_eq!(tool_output("mcp__x__y", &content, &json!({})), Some(output(&["done"], 1.0)));
    assert_eq!(tool_output("Bash", &json!(""), &json!({})), None);
    // a tag never closed is text like another
    assert_eq!(tool_output("Bash", &json!("a<system-reminder>b"), &json!({})), Some(output(&["a<system-reminder>b"], 1.0)));
}

/// keeps a long output short, counting all its lines, and says nothing for the calls shown as a diff
#[test]
fn keeps_a_long_output_short() {
    let text = (0..500).map(|at| format!("l{at}")).collect::<Vec<_>>().join("\n");
    let long = tool_output("Bash", &json!(text), &json!({})).unwrap();
    assert_eq!((long.total.0, long.lines.len()), (500.0, MAX_OUTPUT_LINES));
    assert_eq!(tool_output("Edit", &json!("The file was updated."), &json!({})), None);
}

/// a long output keeps its end too, and a test summary is counted, of a command only
#[test]
fn a_long_command_keeps_its_end_and_its_test_count() {
    let lines: Vec<String> = (1..=MAX_OUTPUT_LINES + 1).map(|at| format!("line {at}")).collect();
    let content = json!(format!("{}\n# pass 3\n# fail 1", lines.join("\n")));
    let shown = tool_output("Bash", &content, &json!({})).unwrap();
    let end = shown.end.expect("the end of a long command");
    assert_eq!((end.len(), end[0].as_str(), end[11].as_str()), (12, "line 52", "# fail 1"));
    assert_eq!(shown.tests, Some(TestCount { passed: Num(3.0), failed: Num(1.0) }));
    // another tool keeps its start only, and a short command its lines alone
    let other = tool_output("Grep", &content, &json!({})).unwrap();
    assert_eq!((other.end, other.tests), (None, None));
    assert_eq!(tool_output("Bash", &json!("one"), &json!({})).unwrap().end, None);
}
