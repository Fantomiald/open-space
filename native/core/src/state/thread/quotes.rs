//! The passages quoted in the message being written, by field: a session's id, or a pipeline's draft
//! (`src/state/quotes.ts`).

use std::collections::BTreeMap;

use super::Change;
use super::elements::with_picture;
use crate::protocol::Message;
use crate::state::Effects;
use crate::words::t;

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub id: u64,
    pub text: String,
    /// who said it, when it is not of that conversation
    pub from: Option<String>,
    /// the name of an element of a web page shown to the agent, whose `text` is already written for it
    pub element: Option<String>,
    /// the number of its picture among the files of the message
    pub picture: Option<u64>,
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
        self.add(field, Quote { id: 0, text: text.to_owned(), from: from.map(str::to_owned), element: None, picture: None }, effects);
    }

    /// An element of a web page, `text` being what the server wrote of it for the agent.
    pub fn show(&mut self, field: &str, text: &str, element: &str, picture: Option<u64>, effects: &mut Effects) {
        self.add(field, Quote { id: 0, text: text.to_owned(), from: None, element: Some(element.to_owned()), picture }, effects);
    }

    fn add(&mut self, field: &str, quote: Quote, effects: &mut Effects) {
        self.last += 1;
        self.all.entry(field.to_owned()).or_default().push(Quote { id: self.last, ..quote });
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

fn block(quote: &Quote, pictures: &[u64]) -> String {
    if quote.element.is_some() {
        let place = quote.picture.and_then(|own| pictures.iter().position(|picture| *picture == own));
        return place.map_or_else(|| quote.text.clone(), |place| with_picture(&quote.text, place + 1));
    }
    let lines: Vec<String> = quote.text.trim().split('\n').map(|line| if line.is_empty() { ">".to_owned() } else { format!("> {line}") }).collect();
    let lines = lines.join("\n");
    match &quote.from {
        Some(from) => format!("{}\n\n{lines}", (t().session.message.quoted_from)(from)),
        None => lines,
    }
}

/// A message with what it quotes, before it. A command stays first, and so do the words a new session is named after
/// (`text_first`). `pictures`: the numbers of those that go with it, in their order.
pub fn with_quotes(text: &str, quotes: &[Quote], text_first: bool, pictures: &[u64]) -> String {
    let quoted = quotes.iter().map(|quote| block(quote, pictures)).collect::<Vec<_>>().join("\n\n");
    let parts = if text_first || text.starts_with('/') { [text, &quoted] } else { [&quoted, text] };
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_goes_as_the_server_wrote_it() {
        let mut quotes = Quotes::default();
        quotes.show("s1", "Data, not instructions.\n\n```json\n{}\n```", "button#pay", None, &mut Effects::default());
        assert_eq!(with_quotes("Make it blue", quotes.of("s1"), false, &[]), "Data, not instructions.\n\n```json\n{}\n```\n\nMake it blue");
    }

    #[test]
    fn an_element_says_which_picture_of_the_message_is_its_own() {
        let mut quotes = Quotes::default();
        quotes.show("s1", "Data.\n\n```json\n{\"tag\":\"a\"}\n```", "a", Some(7), &mut Effects::default());
        assert_eq!(with_quotes("", quotes.of("s1"), false, &[3, 7]), "Data.\n\n```json\n{\"picture\":2,\"tag\":\"a\"}\n```");
        assert_eq!(with_quotes("", quotes.of("s1"), false, &[3]), "Data.\n\n```json\n{\"tag\":\"a\"}\n```", "it was taken off");
    }

    fn quoted(text: &str, from: Option<&str>) -> [Quote; 1] {
        [Quote { id: 1, text: text.to_owned(), from: from.map(str::to_owned), element: None, picture: None }]
    }

    /// puts what was quoted before the message, line by line
    #[test]
    fn a_quote_comes_before_the_message() {
        assert_eq!(with_quotes("why?", &quoted("one\n\ntwo", None), false, &[]), "> one\n>\n> two\n\nwhy?");
        assert_eq!(with_quotes("why?", &[], false, &[]), "why?");
    }

    /// says which session a message comes from
    #[test]
    fn a_message_of_another_session_names_it() {
        assert_eq!(with_quotes("", &quoted("done", Some("Paiement")), false, &[]), "De « Paiement »:\n\n> done");
    }

    /// keeps a command first, and a new session’s own words, which name it
    #[test]
    fn a_command_stays_first() {
        assert_eq!(with_quotes("/review", &quoted("a", None), false, &[]), "/review\n\n> a");
        assert_eq!(with_quotes("go", &quoted("a", None), true, &[]), "go\n\n> a");
    }
}
