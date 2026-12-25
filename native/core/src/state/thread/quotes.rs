//! The passages quoted in the message being written, by field: a session's id, or a pipeline's draft
//! (`src/state/quotes.ts`).

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::Message;
use crate::state::Effects;

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub id: u64,
    pub text: String,
    /// who said it, when it is not of that conversation
    pub from: Option<String>,
}

#[derive(Default)]
pub struct Quotes {
    all: BTreeMap<String, Vec<Quote>>,
    last: u64,
}

impl Quotes {
    pub fn of(&self, field: &str) -> &[Quote] {
        self.all.get(field).map_or(&[], Vec::as_slice)
    }

    pub fn quote(&mut self, field: &str, text: &str, from: Option<&str>, effects: &mut Effects) {
        self.last += 1;
        self.all.entry(field.to_owned()).or_default().push(Quote { id: self.last, text: text.to_owned(), from: from.map(str::to_owned) });
        effects.changed(Change::Quotes(field.to_owned()));
    }

    pub fn unquote(&mut self, field: &str, id: u64, effects: &mut Effects) {
        if let Some(quotes) = self.all.get_mut(field) {
            quotes.retain(|quote| quote.id != id);
            effects.changed(Change::Quotes(field.to_owned()));
        }
    }

    /// The message left with them.
    pub fn clear(&mut self, field: &str, effects: &mut Effects) {
        if self.all.remove(field).is_some() {
            effects.changed(Change::Quotes(field.to_owned()));
        }
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::Forgotten { session_id } = message {
            self.clear(session_id, effects);
        }
    }
}
