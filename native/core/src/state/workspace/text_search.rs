//! `src/state/text-search.ts`: the places of a session's files that hold a text. Only the answer to the latest search is
//! kept.

use super::super::Effects;
use super::Change;
use crate::protocol::{ClientMessage, Message, TextPlace};
use crate::state::store::Store;

#[derive(Debug, Clone, PartialEq)]
pub struct Results {
    pub session: String,
    pub query: String,
    pub matches: Vec<TextPlace>,
    pub more: bool,
}

#[derive(Debug, Default)]
pub struct TextSearch {
    asked: u64,
    latest: Option<Results>,
}

impl TextSearch {
    pub fn latest(&self) -> Option<&Results> {
        self.latest.as_ref()
    }

    pub fn ask(&mut self, session: &str, query: &str, store: &Store, effects: &mut Effects) {
        self.asked += 1;
        super::send(&ClientMessage::SearchText { id: self.asked, query: query.to_owned(), session_id: session.to_owned() }, store, effects);
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::TextFound { id, session_id, query, matches, more } = message
            && *id == self.asked
        {
            self.latest = Some(Results { session: session_id.clone(), query: query.clone(), matches: matches.clone(), more: *more });
            effects.changed(Change::TextFound);
        }
    }
}

/// How many files these places are in, given in the order of the files.
pub fn files_of(matches: &[TextPlace]) -> usize {
    matches.chunk_by(|a, b| a.path == b.path).count()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::files_of;
    use crate::protocol::{TextPlace, parse};
    use crate::state::State;

    #[test]
    fn only_the_answer_to_the_latest_search_is_kept() {
        let mut state = State::default();
        for query in ["tot", "total"] {
            state.edit(|state, effects| state.workspace.text.ask("s1", query, &state.store, effects));
        }
        let mut answer = |id: u64, query: &str| {
            let said = json!({ "t": "textFound", "id": id, "sessionId": "s1", "query": query, "matches": [{ "path": "a.ts", "line": 3, "text": "total", "start": 0, "length": 5 }], "more": false });
            state.hear_all(&[parse(&said.to_string()).unwrap()]);
            state.workspace.text.latest().map(|found| found.query.clone())
        };
        assert_eq!(answer(1, "tot"), None);
        assert_eq!(answer(2, "total").as_deref(), Some("total"));
    }

    #[test]
    fn places_are_counted_by_file() {
        let place = |path: &str, line| TextPlace { path: path.into(), line, ..TextPlace::default() };
        assert_eq!(files_of(&[place("a", 1), place("a", 2), place("b", 1)]), 2);
        assert_eq!(files_of(&[]), 0);
    }
}
