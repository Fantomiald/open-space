//! Reading what a tool answered (server/tool-answers.ts): the rows and records however they are wrapped, its own words
//! when it refuses, a text without its markup. The mods' services ask through these.

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use serde_json::Value;

use crate::base::json::{self, Json};

const MAX_DEPTH: usize = 6;

fn inside(each: &Value) -> Vec<&Value> {
    match each {
        Value::Array(items) => items.iter().collect(),
        Value::Object(fields) => fields.values().collect(),
        _ => Vec::new(),
    }
}

/// The rows of the first list that holds some, the nearest first.
pub fn rows_in(answer: &Value, is_row: impl Fn(&Json) -> bool) -> Vec<Json> {
    let mut level = vec![answer];
    for _ in 0..MAX_DEPTH {
        for each in &level {
            if let Value::Array(rows) = each
                && rows.iter().filter_map(Value::as_object).any(&is_row)
            {
                return rows.iter().filter_map(Value::as_object).filter(|row| is_row(row)).cloned().collect();
            }
        }
        level = level.into_iter().flat_map(inside).collect();
    }
    Vec::new()
}

pub fn record_in(answer: &Value, is_record: impl Fn(&Json) -> bool) -> Option<&Json> {
    let mut level = vec![answer];
    for _ in 0..MAX_DEPTH {
        if let Some(found) = level.iter().filter_map(|each| each.as_object()).find(|record| is_record(record)) {
            return Some(found);
        }
        level = level.into_iter().flat_map(inside).collect();
    }
    None
}

/// What a tool says when it refuses: its own words, out of the JSON some wrap them in, and the fields it names.
pub fn refusal_in(text: &str) -> (String, Vec<String>) {
    let raw = text.find('{').and_then(|start| json::parse(&text[start..])).filter(Value::is_object);
    let Some(raw) = raw else { return (text.to_owned(), Vec::new()) };
    let errors = record_in(&raw, |record| record.get("errors").and_then(Value::as_object).is_some_and(|errors| errors.values().any(Value::is_string)));
    let by_field: Vec<(&str, &str)> = errors
        .and_then(|record| record["errors"].as_object())
        .map_or_else(Vec::new, |errors| errors.iter().filter_map(|(field, words)| Some((field.as_str(), words.as_str()?))).collect());
    let listed = record_in(&raw, |record| record.get("errorMessages").and_then(Value::as_array).is_some_and(|listed| !listed.is_empty()));
    let general = listed.and_then(|record| record["errorMessages"].as_array()).into_iter().flatten().filter_map(Value::as_str);
    let mut said = general.chain(by_field.iter().map(|(_, words)| *words)).collect::<Vec<_>>().join(" ");
    if said.is_empty() {
        let message = record_in(&raw, |record| record.get("message").and_then(Value::as_str).is_some_and(|message| !message.is_empty()));
        said = message.and_then(|record| record["message"].as_str()).unwrap_or_default().to_owned();
    }
    if said.is_empty() {
        said = text.to_owned();
    }
    (said, by_field.iter().map(|(field, _)| (*field).to_owned()).collect())
}

fn entity(name: &str) -> &'static str {
    match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "nbsp" => " ",
        _ => "'",
    }
}

/// What a markdown or HTML text says, without its markup.
pub fn plain_text(text: &str) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"\r\n?", "\n"),
            (r"<!--[\s\S]*?-->", ""),
            (r"(?i)<li[^>\n]*>", "- "),
            (r"(?i)<br\s*/?>|</(?:p|div|li|h[1-6]|tr|blockquote|pre)>", "\n"),
            (r"!\[([^\]]*)\]\([^)]*\)", "$1"),
            (r"\[([^\]]+)\]\([^)]*\)", "$1"),
            (r"(?i)</?[a-z][^>\n]*>", ""),
            (r"(?m)^#{1,6}\s+", ""),
            (r"(?m)^```.*$", ""),
            (r"(\*\*|__)(.+?)\1", "$2"),
            (r"`([^`\n]+)`", "$1"),
        ]
        .into_iter()
        .map(|(pattern, with)| (Regex::new(pattern).expect("a pattern"), with))
        .collect()
    });
    static ENTITIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(amp|lt|gt|quot|nbsp|#39);").expect("a pattern"));
    static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n{3,}").expect("a pattern"));
    let plain = RULES.iter().fold(text.to_owned(), |text, (pattern, with)| pattern.replace_all(&text, *with).into_owned());
    let plain = ENTITIES.replace_all(&plain, |found: &Captures<'_, str>| entity(found.get(1).map_or("", |name| name.as_str())));
    BLANKS.replace_all(&plain, "\n\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn finds_the_rows_and_the_record_however_a_tool_wraps_them() {
        let answer = json!({ "data": { "issues": [{ "url": "a" }, "noise", { "name": "b" }] } });
        let rows = rows_in(&answer, |row| row.contains_key("url"));
        assert_eq!(rows, [json!({ "url": "a" }).as_object().unwrap().clone()]);
        assert_eq!(record_in(&answer, |record| record.get("name").is_some()), Some(json!({ "name": "b" }).as_object().unwrap()));
        assert!(rows_in(&json!({ "a": { "b": { "c": { "d": { "e": { "f": [{ "url": 1 }] } } } } } }), |_| true).is_empty(), "six levels at most");
    }

    #[test]
    fn says_why_a_tool_refused_in_its_own_words() {
        let jira = r#"Error: {"errorMessages":["Not allowed."],"errors":{"summary":"Too long."}}"#;
        assert_eq!(refusal_in(jira), ("Not allowed. Too long.".to_owned(), vec!["summary".to_owned()]));
        assert_eq!(refusal_in(r#"{"error":{"message":"No such issue"}}"#).0, "No such issue");
        assert_eq!(refusal_in("plain words").0, "plain words");
    }

    #[test]
    fn keeps_the_words_of_a_markdown_or_html_text() {
        let text = "## Title\r\n<!-- note -->\n<p>One <b>bold</b></p><ul><li>a</li></ul>\n\n\n\n**two** `code` [link](https://x.com) ![img](y) &amp; &#39;";
        assert_eq!(plain_text(text), "Title\n\nOne bold\n- a\n\ntwo code link img & '");
    }
}
