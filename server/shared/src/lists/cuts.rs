//! What going back in a thread hides: a `cut` names the events it takes out of view, an `uncut` brings them back
//! (shared/cuts.ts).

use crate::types::{LoggedEvent, OfficeEvent};

/// The thread as it is shown: what the cuts still standing hide is left out, and so are the `uncut` events.
pub fn visible_events(events: &[LoggedEvent]) -> Vec<LoggedEvent> {
    if !events.iter().any(|logged| matches!(logged.ev, OfficeEvent::Cut { .. })) {
        return events.to_vec();
    }
    // (the seq of the cut, what it hides)
    let mut cuts: Vec<(f64, f64, f64)> = Vec::new();
    for LoggedEvent { seq, ev, .. } in events {
        match ev {
            OfficeEvent::Cut { from, to, .. } => cuts.push((seq.0, from.0, to.0)),
            OfficeEvent::Uncut { of } => cuts.retain(|cut| cut.0 != of.0),
            _ => {}
        }
    }
    events
        .iter()
        .filter(|LoggedEvent { seq, ev, .. }| match ev {
            OfficeEvent::Uncut { .. } => false,
            OfficeEvent::Cut { .. } if !cuts.iter().any(|cut| cut.0 == seq.0) => false,
            _ => !cuts.iter().any(|&(_, from, to)| seq.0 >= from && seq.0 <= to),
        })
        .cloned()
        .collect()
}

/// A message the user wrote: what a fork or a rewind can go back before.
pub fn is_ask(logged: &LoggedEvent) -> bool {
    matches!(logged.ev, OfficeEvent::Start { handoff: false, quiet: false, steered: false, .. })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn logged(seq: usize, ev: Value) -> LoggedEvent {
        serde_json::from_value(json!({ "seq": seq, "at": seq, "ev": ev })).unwrap()
    }

    fn log(events: &[Value]) -> Vec<LoggedEvent> {
        events.iter().enumerate().map(|(at, ev)| logged(at + 1, ev.clone())).collect()
    }

    fn ask(text: &str) -> Value {
        json!({ "k": "start", "text": text })
    }

    fn cut(why: &str, from: usize, to: usize) -> Value {
        json!({ "k": "cut", "why": why, "from": from, "to": to })
    }

    fn shown(events: &[LoggedEvent]) -> Vec<String> {
        visible_events(events)
            .iter()
            .map(|logged| match &logged.ev {
                OfficeEvent::Start { text, .. } | OfficeEvent::Say { text, .. } => text.clone(),
                other => serde_json::to_value(other).unwrap()["k"].as_str().unwrap().to_owned(),
            })
            .collect()
    }

    /// hands back the same list when nothing was cut
    #[test]
    fn hands_back_the_same_list_when_nothing_was_cut() {
        let events = log(&[ask("a"), ask("b")]);
        assert_eq!(visible_events(&events), events);
    }

    /// hides what a rewind took out, and shows it again once undone
    #[test]
    fn hides_what_a_rewind_took_out_until_undone() {
        let mut events = log(&[ask("a"), ask("b"), ask("c"), cut("rewind", 2, 3)]);
        assert_eq!(shown(&events), ["a", "cut"]);
        events.push(logged(5, json!({ "k": "uncut", "of": 4 })));
        assert_eq!(shown(&events), ["a", "b", "c"]);
    }

    /// undoes a second rewind without bringing back what the first one hid
    #[test]
    fn undoes_a_second_rewind_alone() {
        let events = log(&[ask("a"), ask("b"), ask("c"), cut("rewind", 3, 3), cut("rewind", 2, 4), json!({ "k": "uncut", "of": 5 })]);
        assert_eq!(shown(&events), ["a", "b", "cut"]);
    }

    /// goes from one version of an answer to the other
    #[test]
    fn goes_from_one_version_of_an_answer_to_the_other() {
        let say = |text: &str| json!({ "k": "say", "who": "chef", "text": text });
        let mut events = log(&[ask("q"), say("one"), cut("retry", 1, 2), ask("q"), say("two")]);
        assert_eq!(shown(&events), ["cut", "q", "two"]);
        events.push(logged(6, cut("version", 4, 5)));
        events.push(logged(7, json!({ "k": "uncut", "of": 3 })));
        assert_eq!(shown(&events), ["q", "one", "cut"]);
    }

    /// what the user wrote, not what Snowkite or a handoff sent
    #[test]
    fn a_message_of_the_user_is_one_to_go_back_before() {
        let events =
            log(&[ask("a"), json!({ "k": "start", "text": "h", "handoff": true }), json!({ "k": "start", "text": "q", "quiet": true }), json!({ "k": "note", "text": "n" })]);
        assert_eq!(events.iter().map(is_ask).collect::<Vec<_>>(), [true, false, false, false]);
    }
}
