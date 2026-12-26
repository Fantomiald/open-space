//! The passages quoted in the message being written, by field: a session's id, or a pipeline's draft
//! (`src/state/quotes.ts`).

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::Message;
use crate::state::Effects;
use crate::words::t;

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

fn block(quote: &Quote) -> String {
    let lines: Vec<String> = quote.text.trim().split('\n').map(|line| if line.is_empty() { ">".to_owned() } else { format!("> {line}") }).collect();
    let lines = lines.join("\n");
    match &quote.from {
        Some(from) => format!("{}\n\n{lines}", (t().session.message.quoted_from)(from)),
        None => lines,
    }
}

/// A message with what it quotes, before it. A command stays first, and so do the words a new session is named after
/// (`text_first`).
pub fn with_quotes(text: &str, quotes: &[Quote], text_first: bool) -> String {
    let quoted = quotes.iter().map(block).collect::<Vec<_>>().join("\n\n");
    let parts = if text_first || text.starts_with('/') { [text, &quoted] } else { [&quoted, text] };
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(text: &str, from: Option<&str>) -> [Quote; 1] {
        [Quote { id: 1, text: text.to_owned(), from: from.map(str::to_owned) }]
    }

    /// puts what was quoted before the message, line by line
    #[test]
    fn a_quote_comes_before_the_message() {
        assert_eq!(with_quotes("why?", &quoted("one\n\ntwo", None), false), "> one\n>\n> two\n\nwhy?");
        assert_eq!(with_quotes("why?", &[], false), "why?");
    }

    /// says which session a message comes from
    #[test]
    fn a_message_of_another_session_names_it() {
        assert_eq!(with_quotes("", &quoted("done", Some("Paiement")), false), "De « Paiement »:\n\n> done");
    }

    /// keeps a command first, and a new session’s own words, which name it
    #[test]
    fn a_command_stays_first() {
        assert_eq!(with_quotes("/review", &quoted("a", None), false), "/review\n\n> a");
        assert_eq!(with_quotes("go", &quoted("a", None), true), "go\n\n> a");
    }
}
