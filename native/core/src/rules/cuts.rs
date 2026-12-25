//! The events a rewind or another answer took out of a thread, kept in its log (shared/cuts.ts).

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::protocol::{Event, Logged};

/// The log as the thread shows it: without what a cut that still holds hides, its own line kept.
pub fn visible_events(events: &[Logged]) -> Cow<'_, [Logged]> {
    if !events.iter().any(|logged| matches!(logged.ev, Event::Cut { .. })) {
        return Cow::Borrowed(events);
    }
    let mut cuts = BTreeMap::new();
    for logged in events {
        match logged.ev {
            Event::Cut { from, to, .. } => {
                cuts.insert(logged.seq, from..=to);
            }
            Event::Uncut { of } => {
                cuts.remove(&of);
            }
            _ => {}
        }
    }
    let shown = |logged: &&Logged| {
        let cut_line = matches!(logged.ev, Event::Cut { .. });
        !matches!(logged.ev, Event::Uncut { .. }) && (!cut_line || cuts.contains_key(&logged.seq)) && !cuts.values().any(|cut| cut.contains(&logged.seq))
    };
    Cow::Owned(events.iter().filter(shown).cloned().collect())
}

/// Whether the event is something the user asked, not a handoff nor a report.
pub fn is_ask(logged: &Logged) -> bool {
    matches!(logged.ev, Event::Start { handoff: false, quiet: false, .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{CutReason, Event, Logged};

    fn log(events: Vec<Event>) -> Vec<Logged> {
        events.into_iter().enumerate().map(|(at, ev)| Logged { seq: at as u64 + 1, at: at as f64, ev }).collect()
    }

    fn ask(text: &str) -> Event {
        Event::Start { text: text.into(), images: None, files: None, handoff: false, quiet: false }
    }

    fn say(text: &str) -> Event {
        Event::Say { who: "chef".into(), text: text.into(), provider: None, renamed: None, relay: None }
    }

    fn cut(why: CutReason, from: u64, to: u64) -> Event {
        Event::Cut { why, from, to, exchanges: None, files: None }
    }

    fn shown(events: &[Logged]) -> Vec<String> {
        visible_events(events)
            .iter()
            .map(|logged| match &logged.ev {
                Event::Start { text, .. } => text.clone(),
                Event::Cut { .. } => "cut".into(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    fn then(events: &[Logged], more: Vec<Event>) -> Vec<Logged> {
        let from = events.len() as u64;
        events.iter().cloned().chain(more.into_iter().enumerate().map(|(at, ev)| Logged { seq: from + at as u64 + 1, at: 0.0, ev })).collect()
    }

    /// hands back the same list when nothing was cut
    #[test]
    fn hands_back_the_same_list() {
        let events = log(vec![ask("a"), ask("b")]);
        assert!(matches!(visible_events(&events), Cow::Borrowed(same) if std::ptr::eq(same, events.as_slice())));
    }

    /// hides what a rewind took out, and shows it again once undone
    #[test]
    fn hides_what_a_rewind_took_out() {
        let events = log(vec![ask("a"), ask("b"), ask("c"), cut(CutReason::Rewind, 2, 3)]);
        assert_eq!(shown(&events), ["a", "cut"]);
        assert_eq!(shown(&then(&events, vec![Event::Uncut { of: 4 }])), ["a", "b", "c"]);
    }

    /// undoes a second rewind without bringing back what the first one hid
    #[test]
    fn undoes_a_second_rewind_alone() {
        let events = log(vec![ask("a"), ask("b"), ask("c"), cut(CutReason::Rewind, 3, 3), cut(CutReason::Rewind, 2, 4), Event::Uncut { of: 5 }]);
        assert_eq!(shown(&events), ["a", "b", "cut"]);
    }

    /// goes from one version of an answer to the other
    #[test]
    fn goes_from_one_version_to_the_other() {
        let events = log(vec![ask("q"), say("one"), cut(CutReason::Retry, 1, 2), ask("q"), say("two")]);
        let says = |events: &[Logged]| -> Vec<String> {
            visible_events(events).iter().filter_map(|logged| if let Event::Say { text, .. } = &logged.ev { Some(text.clone()) } else { None }).collect()
        };
        assert_eq!(says(&events), ["two"]);
        let first = then(&events, vec![cut(CutReason::Version, 4, 5), Event::Uncut { of: 3 }]);
        assert_eq!(says(&first), ["one"]);
    }

    #[test]
    fn an_ask_is_what_the_user_started() {
        let logged = |ev| Logged { seq: 1, at: 0.0, ev };
        assert!(is_ask(&logged(ask("a"))));
        assert!(!is_ask(&logged(Event::Start { text: "a".into(), images: None, files: None, handoff: true, quiet: false })));
        assert!(!is_ask(&logged(say("a"))));
    }
}
