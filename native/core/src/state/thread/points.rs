//! Where a conversation can go back to or be forked from (`src/state/message-points.ts`), and the models an answer can
//! be asked again with (`src/state/retry-models.ts`).

use super::{Item, Kind};
use crate::protocol::ModelChoice;
use crate::words::t;

/// By the message of the user (its `seq`) before which the session goes back, or is forked; none where it cannot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MessagePoint {
    pub fork: Option<u64>,
    pub rewind: Option<u64>,
}

/// Before a message of the user's; after an answer, before the next message.
pub fn point_of(items: &[Item], id: u64) -> MessagePoint {
    let mine = |item: &&Item| matches!(item.kind, Kind::User { steered: false, .. });
    let from = items.iter().position(|item| item.id == id).unwrap_or_default();
    let rest = items.get(from..).unwrap_or_default();
    let before = rest.iter().find(mine).map(|item| item.id);
    MessagePoint { fork: before, rewind: before }
}

/// What the session said last in the turn that ends with `turn`.
pub fn answer_of(items: &[Item], turn: u64) -> Option<&Item> {
    let end = items.iter().position(|item| item.id == turn)?;
    let said = items[..end].iter().rev().take_while(|item| !matches!(item.kind, Kind::Turn { .. }));
    said.into_iter().find(|item| matches!(item.kind, Kind::Assistant { agent: None, .. }))
}

/// "Opus 5.6" for "Opus 5.6 (best)".
pub fn model_name(model: &ModelChoice) -> &str {
    if model.value == "default" {
        return t().session.models.default;
    }
    let named = model.label.strip_suffix(')').and_then(|label| label.split_once('(')).map(|(name, _)| name.trim_end());
    named.unwrap_or(&model.label)
}

/// The latest of each family, without the one in use (`current`).
pub fn retry_models<'a>(models: &'a [ModelChoice], current: &str) -> Vec<&'a ModelChoice> {
    let family = |model: &'a ModelChoice| model_name(model).trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c.is_whitespace());
    let now = models.iter().find(|model| model.value == current).map(model_name);
    let mut seen = vec![];
    models
        .iter()
        .filter(|model| {
            if model.value == "default" || seen.contains(&family(model)) {
                return false;
            }
            seen.push(family(model));
            model.value != current && now != Some(model_name(model))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::protocol;
    use crate::state::State;
    use crate::state::thread::feed::last_turn_of;

    /// The items of a session whose log holds these events.
    fn items(events: &[Value]) -> State {
        let events: Vec<Value> = events.iter().enumerate().map(|(at, ev)| json!({ "seq": at + 1, "ev": ev })).collect();
        let mut state = State::default();
        for message in [json!({ "t": "hello", "sessions": [{ "id": "a", "name": "a", "state": "wait" }] }), json!({ "t": "log", "sessionId": "a", "events": events })] {
            state.hear(&protocol::parse(&message.to_string()).expect("a message"));
        }
        state
    }

    fn start(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn say(text: &str) -> Value {
        json!({ "k": "say", "who": "chef", "text": text })
    }

    fn two_turns() -> State {
        let end = json!({ "k": "end", "ok": true, "text": "", "ms": 1 });
        items(&[start("a"), say("one"), say("two"), end.clone(), start("b"), say("three"), end])
    }

    fn both(before: u64) -> MessagePoint {
        MessagePoint { fork: Some(before), rewind: Some(before) }
    }

    /// goes back before a message of the user, and after an answer: before the next message
    #[test]
    fn a_message_is_gone_back_before_and_an_answer_after() {
        let state = two_turns();
        assert_eq!(point_of(state.items("a"), 5), both(5));
        assert_eq!(point_of(state.items("a"), 2), both(5));
        assert_eq!(point_of(state.items("a"), 6), MessagePoint::default(), "the last answer: forked from now, nothing to go back to");
    }

    /// finds the answer a turn ended with, and the last turn
    #[test]
    fn a_turn_ends_with_its_last_answer() {
        let state = two_turns();
        let said = |turn| match answer_of(state.items("a"), turn).map(|item| &item.kind) {
            Some(Kind::Assistant { text, .. }) => Some(text.as_str()),
            _ => None,
        };
        assert_eq!((said(4), said(7)), (Some("two"), Some("three")));
        let items = state.items("a");
        assert_eq!((last_turn_of(items), last_turn_of(&items[..items.len() - 1])), (Some(7), None));
    }

    /// hides what a rewind took out, and says how to undo it
    #[test]
    fn a_rewind_leaves_one_line() {
        let state = items(&[start("a"), say("one"), start("b"), json!({ "k": "cut", "why": "rewind", "from": 3, "to": 3, "exchanges": 1, "files": 2 })]);
        assert!(matches!(state.items("a"), [Item { kind: Kind::User { .. }, .. }, Item { kind: Kind::Assistant { .. }, .. }, Item { kind: Kind::Rewound { .. }, .. }]));
    }

    /// offers the latest of each family, without the one in use
    #[test]
    fn a_retry_offers_the_latest_of_each_family() {
        let models = [
            ("default", "Default"),
            ("opus", "Opus 5.6 (1M context)"),
            ("fable", "Fable 5.2"),
            ("haiku", "Haiku 5.5"),
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-haiku-4-5", "Haiku 4.5"),
        ];
        let models = models.map(|(value, label)| ModelChoice { value: value.to_owned(), label: label.to_owned(), ..ModelChoice::default() });
        let offered = |current| retry_models(&models, current).iter().map(|model| model.value.as_str()).collect::<Vec<_>>();
        assert_eq!(offered("haiku"), ["opus", "fable"]);
        assert_eq!(offered("default"), ["opus", "fable", "haiku"]);
        assert_eq!(offered("claude-opus-5-5"), ["opus", "fable", "haiku"]);
    }
}
