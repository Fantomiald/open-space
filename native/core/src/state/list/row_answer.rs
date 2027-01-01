//! What a session asks, answered from its row in the list (`src/state/row-answer.ts`): only what the row shows whole.

use super::recap::{allowed_here, answered_here};
use crate::protocol::{PermissionPrompt, Question};
use crate::rules::js;

const MAX_COMMAND: usize = 60;
const MAX_CHOICES: usize = 3;
const MAX_LABEL: usize = 24;
const MAX_QUESTION: usize = 120;
const RECOMMENDED: [&str; 3] = ["(recommended)", "(recommandé)", "(conseillé)"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowAnswer<'a> {
    Choices(&'a Question),
    Permission,
    /// answered in the session; `reads`: there is something to read first
    Open {
        reads: bool,
    },
}

/// A choice without the advice after it.
pub fn choice_label(label: &str) -> &str {
    let label = label.trim_end();
    let without = |advice: &str| {
        let at = label.char_indices().rev().nth(advice.chars().count() - 1)?.0;
        (label[at..].to_lowercase() == advice).then(|| label[..at].trim_end())
    };
    RECOMMENDED.into_iter().find_map(without).unwrap_or(label)
}

/// None for keys, which a row never takes.
pub fn row_answer(prompt: &PermissionPrompt) -> Option<RowAnswer<'_>> {
    if prompt.secrets.is_some() || prompt.keys.is_some() {
        return None;
    }
    if prompt.questions.is_some() {
        let short = |question: &&Question| {
            question.hint.as_ref().is_none_or(String::is_empty)
                && js::len(&question.question) <= MAX_QUESTION
                && question.options.len() <= MAX_CHOICES
                && question.options.iter().all(|option| js::len(choice_label(&option.label)) <= MAX_LABEL)
        };
        let only = answered_here(prompt).filter(|_| !prompt.declinable).filter(short);
        return Some(only.map_or(RowAnswer::Open { reads: false }, RowAnswer::Choices));
    }
    let whole = allowed_here(prompt) && prompt.cause.as_ref().is_none_or(String::is_empty) && js::len(&prompt.detail) <= MAX_COMMAND;
    Some(if whole { RowAnswer::Permission } else { RowAnswer::Open { reads: true } })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn with(mut whole: Value, more: &Value) -> Value {
        for (key, value) in more.as_object().expect("an object") {
            whole[key] = value.clone();
        }
        whole
    }

    fn prompt(more: &Value) -> PermissionPrompt {
        let whole = json!({ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": true });
        serde_json::from_value(with(whole, more)).expect("a prompt")
    }

    fn question(more: &Value) -> Value {
        let options = json!([{ "label": "Friendly", "description": "" }, { "label": "Neutral", "description": "" }]);
        with(json!({ "question": "Which tone?", "header": "", "multiSelect": false, "options": options }), more)
    }

    /// allows a command only when all of it is there
    #[test]
    fn a_command_is_allowed_only_when_all_of_it_is_there() {
        assert_eq!(row_answer(&prompt(&json!({}))), Some(RowAnswer::Permission));
        let long = format!("npm test {}", "a".repeat(60));
        for detail in ["npm test\nls dist", &long, "npm test      && ls dist", "npm test…", ""] {
            assert_eq!(row_answer(&prompt(&json!({ "detail": detail }))), Some(RowAnswer::Open { reads: true }), "{detail}");
        }
        assert_eq!(row_answer(&prompt(&json!({ "cause": "Outside of the folder" }))), Some(RowAnswer::Open { reads: true }));
    }

    /// offers the few short choices of a single question, and opens the session for any other
    #[test]
    fn the_few_short_choices_of_one_question_are_offered() {
        assert!(matches!(row_answer(&prompt(&json!({ "questions": [question(&json!({}))] }))), Some(RowAnswer::Choices(_))));
        let options = |labels: &[&str]| json!({ "options": labels.iter().map(|label| json!({ "label": label, "description": "" })).collect::<Vec<_>>() });
        let others = [
            json!([question(&json!({})), question(&json!({}))]),
            json!([question(&json!({ "multiSelect": true }))]),
            json!([question(&options(&[]))]),
            json!([question(&json!({ "hint": "Read this" }))]),
            json!([question(&json!({ "question": "a".repeat(121) }))]),
            json!([question(&options(&["A", "B", "C", "D"]))]),
            json!([question(&options(&["A choice too long for a small button", "B"]))]),
        ];
        for questions in others {
            assert_eq!(row_answer(&prompt(&json!({ "questions": questions }))), Some(RowAnswer::Open { reads: false }), "{questions}");
        }
        let form = json!({ "questions": [question(&json!({}))], "declinable": true });
        assert_eq!(row_answer(&prompt(&form)), Some(RowAnswer::Open { reads: false }));
    }

    #[test]
    fn keys_are_never_answered_in_a_row() {
        assert_eq!(row_answer(&prompt(&json!({ "secrets": ["KEY"] }))), None);
    }

    #[test]
    fn a_button_does_not_say_that_its_choice_is_recommended() {
        assert_eq!(["Neutral (Recommended)", "Neutre (conseillé) ", "Yes"].map(choice_label), ["Neutral", "Neutre", "Yes"]);
    }
}
