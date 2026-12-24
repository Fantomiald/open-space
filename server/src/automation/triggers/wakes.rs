//! server/wakes.ts: what a pipeline or a trigger writes to its sessions (the pipelines, the news of a pull request). A
//! sleeping one needs a process to read it: its messages wait for a place as a run does (seats.rs), one place for the
//! session however many messages, so that waking never takes the places kept for the user. Held in memory, sent in order.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tokio::task::spawn_local;

use super::seats::{Failed, NoSeat, Refused, SeatTimeout, Seats};

/// Why the messages of a session will not arrive.
#[derive(Debug, Clone, PartialEq)]
pub enum Lost {
    /// no place came in time
    NoPlace(SeatTimeout),
    /// it could not start
    Failed(String),
}

pub trait WakesHost {
    /// sending to it now would start a process: false when it has one, or needs none yet
    fn sleeps(&self, session_id: &str) -> bool;
    /// why nothing is wanted for it any more (gone), or None
    fn refused(&self, session_id: &str) -> Option<String>;
    /// its pipeline run ended: what the pipeline wrote to it is dropped
    fn over(&self, session_id: &str) -> bool;
    /// its name in the list of what waits
    fn title(&self, session_id: &str) -> String;
    /// it has to wait for a place
    fn on_wait(&self, session_id: &str);
    /// its messages will not arrive
    fn on_lost(&self, session_id: &str, why: &Lost);
}

/// Sends one message; an error when the session could not start.
pub type Delivery = Box<dyn FnOnce() -> Result<(), String>>;

struct Message {
    send: Delivery,
    /// news from outside its pipeline (a pull request's), which neither a stop nor an ended run keeps back
    outside: bool,
}

#[derive(Default)]
struct Held {
    messages: Vec<Message>,
    /// the user stopped its pipeline, whose messages stay back
    stopped: bool,
    /// its place in the line, none once out of it
    line: Option<u64>,
}

/// Why its place in the line is no use any more.
enum Unwanted {
    /// it left the line, or what it held is another's now
    Left,
    Gone(String),
    /// woken by hand: the messages go now
    Awake,
    Over,
}

pub struct Wakes {
    seats: Rc<Seats>,
    host: Rc<dyn WakesHost>,
    /// by session, in the order they first waited
    held: RefCell<Vec<(String, Rc<RefCell<Held>>)>>,
    lines: Cell<u64>,
}

// No borrow is held while a message is sent or the host is asked: either may write to a session, which comes back here.
impl Wakes {
    pub fn new(seats: Rc<Seats>, host: Rc<dyn WakesHost>) -> Rc<Self> {
        Rc::new(Self { seats, host, held: RefCell::default(), lines: Cell::new(0) })
    }

    /// Its messages wait for a place.
    pub fn is_waiting(&self, session_id: &str) -> bool {
        self.get(session_id).is_some_and(|held| held.borrow().line.is_some()) && self.host.sleeps(session_id)
    }

    /// The sessions with messages not sent yet, still wanted.
    pub fn sessions(&self) -> Vec<String> {
        let held = self.held.borrow().clone();
        held.into_iter()
            .filter(|(id, held)| {
                let over = self.host.over(id);
                self.host.refused(id).is_none() && held.borrow().messages.iter().any(|message| !over || message.outside)
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// Runs `send` now, its errors let through, unless the session sleeps: then once a place is there, after those
    /// before. `outside`: not written by its pipeline.
    pub fn send(self: &Rc<Self>, session_id: &str, send: Delivery, outside: bool) -> Result<(), String> {
        let before = self.get(session_id);
        // the pipeline writes to it again: what the stop kept back goes with it
        if let Some(before) = before.as_ref().filter(|_| !outside) {
            before.borrow_mut().stopped = false;
        }
        if !self.host.sleeps(session_id) {
            // awake meanwhile: the older ones go first, if still wanted
            match before {
                Some(before) if self.host.refused(session_id).is_none() => self.send_due(session_id, &before),
                _ => self.delete(session_id),
            }
            return send();
        }
        let held = before.unwrap_or_else(|| {
            let held = Rc::new(RefCell::new(Held::default()));
            self.held.borrow_mut().push((session_id.to_owned(), held.clone()));
            held
        });
        held.borrow_mut().messages.push(Message { send, outside });
        let out = held.borrow().line.is_none();
        if out {
            self.wait(session_id, held);
        }
        Ok(())
    }

    /// The user stopped it: its pipeline's messages are kept back, news from outside still waits its turn. false: it was
    /// not waiting.
    pub fn hold(&self, session_id: &str) -> bool {
        if !self.is_waiting(session_id) {
            return false;
        }
        let Some(held) = self.get(session_id) else { return false };
        held.borrow_mut().stopped = true;
        if !self.has_due(session_id, &held) {
            held.borrow_mut().line = None;
        }
        true
    }

    /// Its pipeline goes on: what was kept back takes its turn again.
    pub fn resume(self: &Rc<Self>, session_id: &str) {
        let Some(held) = self.get(session_id) else { return };
        held.borrow_mut().stopped = false;
        let out = held.borrow().line.is_none();
        if out {
            self.wait(session_id, held);
        }
    }

    /// Sends all it holds now, whatever the places: the session was woken by hand, or keeps it in its own queue.
    pub fn flush(&self, session_id: &str) {
        let Some(held) = self.get(session_id) else { return };
        self.delete(session_id);
        let over = self.host.over(session_id);
        let messages = std::mem::take(&mut held.borrow_mut().messages);
        self.deliver(session_id, messages.into_iter().filter(|message| !over || message.outside));
    }

    fn get(&self, session_id: &str) -> Option<Rc<RefCell<Held>>> {
        self.held.borrow().iter().find(|(id, _)| id == session_id).map(|(_, held)| held.clone())
    }

    fn delete(&self, session_id: &str) {
        self.held.borrow_mut().retain(|(id, _)| id != session_id);
    }

    /// Whether something may go to it now.
    fn has_due(&self, session_id: &str, held: &RefCell<Held>) -> bool {
        let over = self.host.over(session_id);
        let held = held.borrow();
        held.messages.iter().any(|message| message.outside || !(over || held.stopped))
    }

    /// Takes what may go to it now out of what it holds, keeping what a stop holds back and dropping what nothing wants,
    /// and leaves the line.
    fn take_due(&self, session_id: &str, held: &RefCell<Held>) -> Vec<Message> {
        let over = self.host.over(session_id);
        let (due, empty) = {
            let mut held = held.borrow_mut();
            let stopped = held.stopped;
            let wanted = std::mem::take(&mut held.messages).into_iter().filter(|message| !over || message.outside);
            let (due, kept): (Vec<_>, Vec<_>) = wanted.partition(|message| !stopped || message.outside);
            held.messages = kept;
            held.line = None;
            (due, held.messages.is_empty())
        };
        if empty {
            self.delete(session_id);
        }
        due
    }

    /// Sends what may go now, out of the line.
    fn send_due(&self, session_id: &str, held: &RefCell<Held>) {
        let due = self.take_due(session_id, held);
        self.deliver(session_id, due);
    }

    fn unwanted(&self, session_id: &str, held: &Rc<RefCell<Held>>, line: u64) -> Option<Unwanted> {
        if self.left(session_id, held, line) {
            return Some(Unwanted::Left);
        }
        if let Some(gone) = self.host.refused(session_id) {
            return Some(Unwanted::Gone(gone));
        }
        if !self.host.sleeps(session_id) {
            return Some(Unwanted::Awake);
        }
        (!self.has_due(session_id, held)).then_some(Unwanted::Over)
    }

    fn left(&self, session_id: &str, held: &Rc<RefCell<Held>>, line: u64) -> bool {
        held.borrow().line != Some(line) || !self.get(session_id).is_some_and(|now| Rc::ptr_eq(&now, held))
    }

    /// Takes a place in the line at once, and sends once it is its turn.
    fn wait(self: &Rc<Self>, session_id: &str, held: Rc<RefCell<Held>>) {
        self.lines.set(self.lines.get() + 1);
        let line = self.lines.get();
        held.borrow_mut().line = Some(line);
        let refused: Refused = {
            let (wakes, id, held) = (Rc::downgrade(self), session_id.to_owned(), held.clone());
            Rc::new(move || {
                let why = wakes.upgrade()?.unwanted(&id, &held, line)?;
                Some(match why {
                    Unwanted::Left => "held".to_owned(),
                    Unwanted::Gone(gone) => gone,
                    Unwanted::Awake => "awake".to_owned(),
                    Unwanted::Over => "over".to_owned(),
                })
            })
        };
        // the line ends as soon as no place will come: what is written next must not queue behind it
        let failed: Failed = {
            let (wakes, id, held) = (Rc::downgrade(self), session_id.to_owned(), held.clone());
            Box::new(move |why| {
                if let Some(wakes) = wakes.upgrade() {
                    wakes.settle(&id, &held, line, Some(why));
                }
            })
        };
        let taking = self.seats.take_telling(|| self.host.on_wait(session_id), Some(refused), &self.host.title(session_id), Some(failed));
        let (wakes, id) = (self.clone(), session_id.to_owned());
        spawn_local(async move {
            let answer = taking.await;
            if answer.is_ok() {
                wakes.settle(&id, &held, line, None);
            }
            // only now: what was sent has its process, counted among the live ones
            drop(answer);
        });
    }

    /// What becomes of a line whose wait is over: a place is there (`no_seat` None), or none will come.
    fn settle(&self, session_id: &str, held: &Rc<RefCell<Held>>, line: u64, no_seat: Option<&NoSeat>) {
        if self.left(session_id, held, line) {
            return;
        }
        match (self.unwanted(session_id, held, line), no_seat) {
            (Some(Unwanted::Awake), _) => self.flush(session_id),
            (None, None) => self.send_due(session_id, held),
            (None, Some(NoSeat::TimedOut(timeout))) => {
                // what a stop holds back stays
                self.take_due(session_id, held);
                self.host.on_lost(session_id, &Lost::NoPlace(timeout.clone()));
            }
            _ => self.delete(session_id),
        }
    }

    fn deliver(&self, session_id: &str, messages: impl IntoIterator<Item = Message>) {
        let mut failed = None;
        for message in messages {
            if let Err(error) = (message.send)() {
                failed.get_or_insert(error);
            }
        }
        if let Some(error) = failed {
            self.host.on_lost(session_id, &Lost::Failed(error));
        }
    }
}

#[cfg(test)]
mod tests;
