//! Saving by itself: what is edited is sent a moment after the last change, with no button to forget
//! (`src/command/useAutosave.ts`).

use rune::Tx;

/// In seconds.
const DELAY: f64 = 0.5;
/// How long the tick stays.
const SAVED_SHOWN: f64 = 2.0;

/// Where a draft stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Saved,
    Pending,
    /// why it is not saved
    Blocked(String),
}

/// What became of a draft given to the server.
pub enum Saving {
    Sent,
    /// It cannot be saved as it is, and why: it is tried again once it changes.
    Refused(String),
    /// The server is not there, in words: it is tried again until it is.
    Away(String),
}

/// Follows a draft kept by its editor: call `changed` after each change, `poll` in the screen's `poll`, `flush` when the
/// editor closes, `start` when it takes up another one.
pub struct Autosave<T> {
    saved: T,
    due: Option<f64>,
    status: Status,
    /// until when the tick is shown
    ticked: Option<f64>,
}

impl<T: Clone + PartialEq> Autosave<T> {
    pub fn new(saved: T) -> Self {
        Self { saved, due: None, status: Status::Saved, ticked: None }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Saved a moment ago: the tick is shown.
    pub fn just_saved(&self) -> bool {
        self.ticked.is_some()
    }

    /// Another draft, already saved.
    pub fn start(&mut self, saved: T) {
        *self = Self::new(saved);
    }

    pub fn changed(&mut self, draft: &T, tx: &mut Tx) {
        self.ticked = None;
        if *draft == self.saved {
            (self.due, self.status) = (None, Status::Saved);
            return;
        }
        let due = tx.clock() + DELAY;
        (self.due, self.status) = (Some(due), Status::Pending);
        tx.wake_at(due);
    }

    /// Sends the draft when its time has come: true when the note must be drawn again.
    pub fn poll(&mut self, draft: &T, tx: &mut Tx, save: impl FnOnce(&T) -> Saving) -> bool {
        let now = tx.clock();
        if self.ticked.is_some_and(|until| now >= until) {
            self.ticked = None;
            return true;
        }
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        let before = self.status.clone();
        let _ = self.flush(draft, tx, save);
        self.status != before
    }

    /// Sends now what was waiting. False when the draft is not saved: an editor that closes must keep it, or say so.
    #[must_use = "what is not saved must not be dropped without a word"]
    pub fn flush(&mut self, draft: &T, tx: &mut Tx, save: impl FnOnce(&T) -> Saving) -> bool {
        if *draft == self.saved {
            (self.due, self.status) = (None, Status::Saved);
            return true;
        }
        match save(draft) {
            Saving::Sent => {
                self.saved = draft.clone();
                let until = tx.clock() + SAVED_SHOWN;
                (self.due, self.status, self.ticked) = (None, Status::Saved, Some(until));
                tx.wake_at(until);
                true
            }
            Saving::Refused(why) => {
                (self.due, self.status) = (None, Status::Blocked(why));
                false
            }
            Saving::Away(why) => {
                // the news that it is back wakes the window, and `poll` with it
                (self.due, self.status) = (Some(tx.clock()), Status::Blocked(why));
                false
            }
        }
    }
}
