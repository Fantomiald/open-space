//! `src/state/questions.ts`: the answers to an AskUserQuestion call, as Claude Code expects them.

use std::collections::BTreeMap;

use crate::protocol::Question;
use crate::rules::js;

/// Question text to answer, `chosen` and `other` being by question text. Several labels are joined with ", " (the
/// format of multiSelect). The user's own text ("Other") replaces the choice of a single-choice question and is added
/// to a multiple-choice one. Unanswered questions are left out.
pub fn question_answers(questions: &[Question], chosen: &BTreeMap<String, Vec<String>>, other: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut answers = BTreeMap::new();
    for Question { question, multi_select, .. } in questions {
        let own = other.get(question).map_or("", |own| js::trim(own));
        let labels = chosen.get(question).into_iter().flatten().map(String::as_str);
        let own = (!own.is_empty()).then_some(own);
        let parts: Vec<&str> = if *multi_select { labels.chain(own).collect() } else { own.or_else(|| chosen.get(question)?.first().map(String::as_str)).into_iter().collect() };
        if !parts.is_empty() {
            answers.insert(question.clone(), parts.join(", "));
        }
    }
    answers
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::question_answers;
    use crate::protocol::Question;

    fn questions() -> [Question; 2] {
        let of = |raw: Value| serde_json::from_value(raw).expect("a question");
        [
            of(json!({ "question": "Colour?", "header": "Colour", "options": [{ "label": "Red" }, { "label": "Blue" }], "multiSelect": false })),
            of(json!({ "question": "Sizes?", "header": "Sizes", "options": [{ "label": "S" }, { "label": "M" }], "multiSelect": true })),
        ]
    }

    fn answered(chosen: &[(&str, &[&str])], other: &[(&str, &str)]) -> Vec<(String, String)> {
        let chosen: BTreeMap<String, Vec<String>> = chosen.iter().map(|(of, labels)| ((*of).into(), labels.iter().map(|&label| label.into()).collect())).collect();
        let other: BTreeMap<String, String> = other.iter().map(|&(of, own)| (of.into(), own.into())).collect();
        question_answers(&questions(), &chosen, &other).into_iter().collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|&(a, b)| (a.into(), b.into())).collect()
    }

    /// maps each question text to the chosen label, labels joined for multiSelect
    #[test]
    fn each_question_has_its_chosen_labels() {
        assert_eq!(answered(&[("Colour?", &["Blue"]), ("Sizes?", &["S", "M"])], &[]), pairs(&[("Colour?", "Blue"), ("Sizes?", "S, M")]));
    }

    /// uses the user's own text: instead of the choice for one answer, in addition for several
    #[test]
    fn the_users_own_text_replaces_one_choice_and_adds_to_several() {
        assert_eq!(answered(&[("Colour?", &["Red"]), ("Sizes?", &["S"])], &[("Colour?", " Green "), ("Sizes?", "XL")]), pairs(&[("Colour?", "Green"), ("Sizes?", "S, XL")]));
    }

    /// leaves unanswered questions out
    #[test]
    fn unanswered_questions_are_left_out() {
        assert_eq!(answered(&[], &[("Sizes?", "  ")]), []);
    }
}
