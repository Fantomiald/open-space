//! What Claude Code asks the user: a tool call waiting for a yes or no, its questions (AskUserQuestion), and an MCP
//! server's elicitation, in the words shown.

use std::sync::LazyLock;

use crate::sessions::activity::{cut, permission_detail};
use fancy_regex::Regex;
use serde::Serialize;
use shared::automation::triggers::ALWAYS_ASKED_TOOLS;
use shared::lists::js;
use shared::types::{OfficeEvent, PermissionPrompt, Question, QuestionOption};

use super::diffs::request_diff;
use crate::base::json::{Json, Value, as_array, as_json, as_string};
use crate::i18n::st;

/// A can_use_tool control request: a tool call (or an AskUserQuestion call) waiting for the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRequest {
    pub request_id: String,
    pub who: String,
    pub tool: String,
    pub input: Json,
    pub suggestions: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// the tool call the request is about (its tool_use_id), when Claude Code or the agent names it
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Boolean,
    Choice,
    Number,
    Integer,
    Text,
}

/// One value an MCP server asks for, from a property of its requested schema: `kind` says how its answer is sent back.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElicitationField {
    pub name: String,
    pub label: String,
    pub description: String,
    pub kind: FieldKind,
    pub options: Vec<String>,
}

/// An elicitation control request: an MCP server asking the user to confirm, fill in `fields`, or open `url` (mode
/// "url"). `server` is the name the MCP server is configured under, the only origin shown; `title` is what the server
/// calls the request (empty when it gives none), shown as text only, so a server cannot pass for another tool.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElicitationRequest {
    pub request_id: String,
    pub server: String,
    pub title: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub fields: Vec<ElicitationField>,
}

fn string(value: &Value) -> String {
    as_string(value, "").to_owned()
}

/// The questions of an AskUserQuestion call, or None when the input does not have the expected shape.
pub fn parse_questions(input: &Json) -> Option<Vec<Question>> {
    let option = |option: &Value| QuestionOption { label: string(&option["label"]), description: string(&option["description"]) };
    let questions: Vec<Question> = as_array(input.get("questions")?)
        .iter()
        .map(|question| Question {
            question: string(&question["question"]),
            header: string(&question["header"]),
            multi_select: question["multiSelect"] == true,
            options: as_array(&question["options"]).iter().map(option).filter(|option| !option.label.is_empty()).collect(),
            hint: None,
        })
        .filter(|question| !question.question.is_empty() && !question.options.is_empty())
        .collect();
    (!questions.is_empty()).then_some(questions)
}

fn elicitation_field(name: &str, schema: &Value) -> ElicitationField {
    let title = as_string(&schema["title"], "");
    let texts = |values: &mut dyn Iterator<Item = &Value>| values.map(string).filter(|text| !text.is_empty()).collect::<Vec<_>>();
    let choices = texts(&mut as_array(&schema["enum"]).iter());
    let titled = texts(&mut as_array(&schema["oneOf"]).iter().map(|choice| &choice["const"]));
    let (kind, options) = if !choices.is_empty() {
        (FieldKind::Choice, choices)
    } else if !titled.is_empty() {
        (FieldKind::Choice, titled)
    } else {
        match as_string(&schema["type"], "") {
            "boolean" => (FieldKind::Boolean, vec![st().normalizer.yes.to_owned(), st().normalizer.no.to_owned()]),
            "number" => (FieldKind::Number, vec![]),
            "integer" => (FieldKind::Integer, vec![]),
            _ => (FieldKind::Text, vec![]),
        }
    };
    let label = if title.is_empty() { name } else { title };
    ElicitationField { name: name.to_owned(), label: label.to_owned(), description: string(&schema["description"]), kind, options }
}

/// An elicitation request as Claude Code sends it: its fields in the order the server listed them (`property_order`).
pub fn parse_elicitation(request_id: &str, request: &Value) -> ElicitationRequest {
    let properties = as_json(&request["requested_schema"]["properties"]);
    let listed: Vec<&str> = as_array(&request["property_order"]).iter().map(|name| as_string(name, "")).filter(|name| properties.contains_key(*name)).collect();
    let others = properties.keys().map(String::as_str).filter(|name| !listed.contains(name));
    let fields = listed.iter().copied().chain(others).map(|name| elicitation_field(name, &properties[name])).collect();
    let title = as_string(&request["title"], "");
    let title = if title.is_empty() { as_string(&request["display_name"], "") } else { title };
    let url = if request["mode"] == "url" { as_string(&request["url"], "") } else { "" };
    ElicitationRequest {
        request_id: request_id.to_owned(),
        server: string(&request["mcp_server_name"]),
        title: title.to_owned(),
        message: string(&request["message"]),
        url: (!url.is_empty()).then(|| url.to_owned()),
        fields,
    }
}

/// `Number(text)` for a text already trimmed, NaN for what is no number.
fn number_of(text: &str) -> f64 {
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if text.get(..2).is_some_and(|start| start.eq_ignore_ascii_case(prefix)) {
            let digits = &text[2..];
            let number = (!digits.starts_with('+')).then(|| u64::from_str_radix(digits, radix).ok()).flatten();
            return number.map_or(f64::NAN, |number| number as f64);
        }
    }
    // Rust also reads "inf" and "nan", which JavaScript does not
    if text.bytes().all(|byte| byte.is_ascii_digit() || b".eE+-".contains(&byte)) { text.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// The values an MCP server receives for the user's answers, by field name: `answers` are keyed by the text of the question
/// each field was shown as (`questions`, in the order of `fields`). Fields left unanswered are left out.
pub fn elicitation_content(fields: &[ElicitationField], questions: &[Question], answers: &Json) -> Result<Json, String> {
    let mut content = Json::new();
    for (index, field) in fields.iter().enumerate() {
        let question = questions.get(index).map_or("", |question| question.question.as_str());
        let answer = js::trim(answers.get(question).and_then(Value::as_str).unwrap_or_default());
        if answer.is_empty() {
            continue;
        }
        let value = match field.kind {
            FieldKind::Boolean => Value::from(answer == st().normalizer.yes),
            FieldKind::Number | FieldKind::Integer => {
                let number = number_of(&answer.replacen(',', ".", 1));
                let whole = number.fract() == 0.0;
                if !number.is_finite() || (field.kind == FieldKind::Integer && !whole) {
                    return Err((st().sessions.not_anumber)(&field.label));
                }
                // a whole number is sent without ".0"
                if whole && number.abs() <= 9_007_199_254_740_992.0 { Value::from(number as i64) } else { Value::from(number) }
            }
            _ => Value::from(answer),
        };
        content.insert(field.name.clone(), value);
    }
    Ok(content)
}

/// What one rule suggested by Claude Code allows, in words. Bash rules ending in ":*" cover every command starting with
/// what comes before; a rule without content covers the whole tool.
pub fn rule_text(rule: &Value) -> String {
    let words = &st().normalizer;
    let tool = as_string(&rule["toolName"], "");
    let tool = if tool.is_empty() { words.this_tool } else { tool };
    let content = as_string(&rule["ruleContent"], "");
    if content.is_empty() {
        return (words.rule_whole_tool)(tool);
    }
    if tool != "Bash" {
        return (words.rule_tool_on)(tool, content);
    }
    match content.strip_suffix(":*") {
        Some(start) => (words.rule_commands_starting_with)(js::trim(start)),
        None => (words.rule_command)(content),
    }
}

/// The last part of a path, as `path.basename` gives it.
fn basename(path: &str) -> &str {
    let separator = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    path.trim_end_matches(separator).rsplit(separator).next().unwrap_or_default()
}

/// Why Claude Code asks, in words: its own reason when it gives one, else what the request says of itself.
pub fn permission_cause(request: &Value) -> String {
    static PROTECTED_FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"requested permissions to (?:edit|write to) ([^\n\r\x{2028}\x{2029}]+?),? (?:which|but it) is a sensitive file").expect("a fixed pattern"));
    let words = &st().normalizer.cause;
    let given = js::trim(as_string(&request["decision_reason"], ""));
    if let Some(file) = PROTECTED_FILE.captures(given).ok().flatten().and_then(|found| found.get(1)) {
        return (words.protected_file)(basename(file.as_str()));
    }
    if !given.is_empty() {
        return (words.given)(&cut(given, usize::MAX));
    }
    if request["decision_reason_type"] == "rule" {
        return words.ask_rule.to_owned();
    }
    let blocked = as_string(&request["blocked_path"], "");
    if blocked.is_empty() { words.unknown.to_owned() } else { (words.path)(blocked) }
}

/// The `ask` event shown for a request. An AskUserQuestion call with readable questions becomes a question, anything else a
/// yes/no.
pub fn describe_request(request: &ToolRequest, folder: &str) -> OfficeEvent {
    let ToolRequest { request_id, who, tool, input, suggestions, cause, call_id } = request;
    let mut prompt = PermissionPrompt {
        request_id: request_id.clone(),
        who: who.clone(),
        tool: tool.clone(),
        detail: String::new(),
        can_always: false,
        always: None,
        questions: None,
        secrets: None,
        keys: None,
        declinable: None,
        diff: None,
        reason: None,
        cause: None,
    };
    let call_id = call_id.clone().filter(|id| !id.is_empty());
    if tool == "AskUserQuestion"
        && let Some(questions) = parse_questions(input)
    {
        prompt.detail = questions.iter().map(|question| question.question.as_str()).collect::<Vec<_>>().join("\n");
        prompt.questions = Some(questions);
        return OfficeEvent::Ask { prompt, call_id };
    }
    let input = Value::Object(input.clone());
    prompt.detail = permission_detail(tool, &input, folder, false);
    prompt.cause = cause.clone().filter(|cause| !cause.is_empty());
    // "always" would add an allow rule, which the ask rule on switch_browser or keep_signed_in outweighs: it would ask
    // again anyway
    if !ALWAYS_ASKED_TOOLS.contains(&tool.as_str()) {
        let always: Vec<String> = suggestions.iter().flat_map(|suggestion| as_array(&suggestion["rules"])).map(rule_text).collect();
        let description = js::trim(as_string(&input["description"], ""));
        prompt.can_always = !suggestions.is_empty();
        prompt.always = (!always.is_empty()).then_some(always);
        prompt.diff = request_diff(tool, &input, Some(folder), false);
        prompt.reason = (!description.is_empty()).then(|| description.to_owned());
    }
    OfficeEvent::Ask { prompt, call_id }
}
