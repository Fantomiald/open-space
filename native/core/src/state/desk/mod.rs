//! What is open and shown: the sessions side by side and the one that has the keyboard. A screen that wants
//! something shown calls a function here, and the screen concerned draws from it.

use super::Effects;
use super::store::Store;
use crate::protocol::{Message, Session};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// which sessions are shown, or which has the keyboard
    Shown,
}

#[derive(Debug, Default)]
pub struct Desk {
    shown: Vec<String>,
    focused: Option<String>,
}

impl Desk {
    /// The sessions on screen, from left to right.
    pub fn shown(&self) -> &[String] {
        &self.shown
    }

    /// The sessions some window draws: their logs are held. A window of its own counts, whatever the main one shows.
    pub fn held(&self) -> &[String] {
        &self.shown
    }

    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    pub(super) fn show(&mut self, id: &str, effects: &mut Effects) {
        if self.focused() == Some(id) {
            return;
        }
        if !self.has(id) {
            match self.shown.iter_mut().find(|shown| Some(shown.as_str()) == self.focused.as_deref()) {
                Some(place) => *place = id.to_owned(),
                None => self.shown.push(id.to_owned()),
            }
        }
        self.focus(id, effects);
    }

    pub(super) fn show_beside(&mut self, id: &str, effects: &mut Effects) {
        if self.focused() == Some(id) {
            return;
        }
        if !self.has(id) {
            self.shown.push(id.to_owned());
        }
        self.focus(id, effects);
    }

    pub(super) fn close(&mut self, id: &str, effects: &mut Effects) {
        let Some(at) = self.shown.iter().position(|shown| shown == id) else { return };
        self.shown.remove(at);
        if self.focused() == Some(id) {
            self.focused = self.shown.get(at).or(self.shown.last()).cloned();
        }
        effects.changed(Change::Shown);
    }

    fn has(&self, id: &str) -> bool {
        self.shown.iter().any(|shown| shown == id)
    }

    fn focus(&mut self, id: &str, effects: &mut Effects) {
        self.focused = Some(id.to_owned());
        effects.changed(Change::Shown);
    }

    pub fn hear(&mut self, message: &Message, store: &Store, effects: &mut Effects) {
        match message {
            Message::Hello { sessions, .. } => self.hello(sessions, store, effects),
            Message::Forgotten { session_id } => self.close(session_id, effects),
            Message::Machine { .. } | Message::Machines { .. } => self.close_gone(store, effects),
            _ => {}
        }
    }

    /// The first words of a server: what was removed while it was gone is closed, and a window that shows nothing
    /// shows the first session that is not at rest.
    fn hello(&mut self, sessions: &[Session], store: &Store, effects: &mut Effects) {
        if self.shown.is_empty() {
            if let Some(first) = sessions.iter().find(|session| !session.resting) {
                self.show(&first.id, effects);
            }
            return;
        }
        self.close_gone(store, effects);
    }

    fn close_gone(&mut self, store: &Store, effects: &mut Effects) {
        let gone: Vec<String> = self.shown.iter().filter(|id| !store.holds(id)).cloned().collect();
        for id in gone {
            self.close(&id, effects);
        }
    }
}
