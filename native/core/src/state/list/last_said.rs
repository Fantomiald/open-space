//! What a session said last (src/state/last-said.ts), for the card of its row.

use crate::protocol::{Event, Logged};
use crate::rules::js;

/// Of the last turn: the last words of the session, and its last result card.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LastSaid<'a> {
    pub text: Option<&'a str>,
    /// an [`Event::Files`] with a result
    pub card: Option<&'a Event>,
}

pub fn last_said(log: &[Logged]) -> LastSaid<'_> {
    let turn = log.iter().rposition(|logged| matches!(logged.ev, Event::Start { .. })).map_or(log, |start| &log[start + 1..]);
    let mut said = turn.iter().rev().map(|logged| &logged.ev);
    let text = said.clone().find_map(|event| match event {
        Event::Say { who, text, .. } if who == "chef" && !js::trim(text).is_empty() => Some(text.as_str()),
        _ => None,
    });
    LastSaid { text, card: said.find(|event| matches!(event, Event::Files { result: Some(_), .. })) }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn log(events: &[Value]) -> Vec<Logged> {
        events.iter().enumerate().map(|(at, ev)| serde_json::from_value(json!({ "seq": at + 1, "at": 0, "ev": ev })).expect("an event")).collect()
    }

    fn start(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn say(text: &str, who: &str) -> Value {
        json!({ "k": "say", "who": who, "text": text })
    }

    fn card() -> Value {
        json!({ "k": "files", "who": "chef", "files": [], "result": { "title": "Fixed", "labels": [], "checks": [] } })
    }

    fn title(said: LastSaid) -> Option<String> {
        match said.card? {
            Event::Files { result, .. } => result.as_ref().map(|result| result.title.clone()),
            _ => None,
        }
    }

    /// the last words of the turn, whole, never those of a sub-agent
    #[test]
    fn the_last_words_of_the_turn_whole_never_those_of_a_sub_agent() {
        let log = log(&[start("Go"), say("First.", "chef"), say("Done, in full.", "chef"), say("Mine", "agent-1"), say(" \n", "chef")]);
        assert_eq!(last_said(&log).text, Some("Done, in full."));
    }

    /// the result card of the turn, not one of a turn before
    #[test]
    fn the_result_card_of_the_turn_not_one_of_a_turn_before() {
        assert_eq!(title(last_said(&log(&[start("a"), card(), say("Ok", "chef")]))).as_deref(), Some("Fixed"));
        let two = log(&[start("a"), say("Before", "chef"), card(), start("b")]);
        assert_eq!(last_said(&two), LastSaid::default());
    }

    /// nothing while the conversation is not read
    #[test]
    fn nothing_while_the_conversation_is_not_read() {
        assert_eq!(last_said(&[]), LastSaid::default());
    }
}
