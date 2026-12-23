//! server/seats.ts: the places among the live processes (OFFICE_MAX_LIVE) for what nobody is there to retry: an
//! automaton's run, a pipeline's agent. One that finds none waits its turn, oldest first, instead of failing: it starts as
//! soon as one frees (a session rests, a run ends, makeRoom lets an idle process go), and fails past the wait limit. A
//! session the user starts never waits here: it takes a free place or says there is none. The places handed out here stop
//! short of the limit (shared/places.ts sharedPlaces): the last ones are kept for the user.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt;
use std::future::{Future, pending};
use std::rc::{Rc, Weak};
use std::time::Duration;

use shared::types::{Num, Waiting};
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use crate::base::now_ms;

/// Why a wait for a place ended without one: the limit passed, with every place still taken.
#[derive(Debug, Clone, PartialEq)]
pub struct SeatTimeout {
    pub minutes: f64,
    pub places: usize,
    /// what a timed-out wait says, in the user's words
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NoSeat {
    /// not wanted any more while it waited, and why
    Refused(String),
    TimedOut(SeatTimeout),
}

impl fmt::Display for NoSeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => f.write_str(why),
            Self::TimedOut(timeout) => f.write_str(&timeout.message),
        }
    }
}

/// What the places are given to work from.
pub trait SeatRoom {
    /// how many more processes may start now, `wanted` being how many are asked for (it may let idle ones go to make them
    /// room)
    fn free(&self, wanted: usize) -> i64;
    /// how many places the waiting ones may take, as of now (the setting changes it)
    fn places(&self) -> usize;
    /// what a timed-out wait says, in the user's words
    fn timed_out(&self, minutes: f64, places: usize) -> String;
    fn now(&self) -> f64 {
        now_ms() as f64
    }
}

/// Why it is not wanted any more (its trigger deleted, its pipeline closed), or None.
pub type Refused = Rc<dyn Fn() -> Option<String>>;

/// Told that a wait ended without a place, and why.
pub type Failed = Box<dyn FnOnce(&NoSeat)>;

/// A place handed out: to be kept until the process started, or failed to. Dropping it gives it back.
pub struct Seat {
    seats: Weak<Seats>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let Some(seats) = self.seats.upgrade() else { return };
        seats.granted.set(seats.granted.get() - 1);
        if seats.waiting() > 0 {
            seats.check();
        }
    }
}

struct Waiter {
    id: u64,
    title: String,
    since: f64,
    refused: Option<Refused>,
    failed: Option<Failed>,
    answer: oneshot::Sender<Result<Seat, NoSeat>>,
}

pub struct Seats {
    room: Rc<dyn SeatRoom>,
    limit: Duration,
    every: Option<Duration>,
    /// oldest first
    waiters: RefCell<VecDeque<Waiter>>,
    /// places handed out whose process may not be up yet
    granted: Cell<usize>,
    last: Cell<u64>,
    timer: RefCell<Option<JoinHandle<()>>>,
}

impl Seats {
    /// `limit`: how long one waits at most. `every`: how often the waiting ones look for a place, None: only when
    /// `check()` is called.
    pub fn new(room: Rc<dyn SeatRoom>, limit: Duration, every: Option<Duration>) -> Rc<Self> {
        Rc::new(Self { room, limit, every, waiters: RefCell::default(), granted: Cell::new(0), last: Cell::new(0), timer: RefCell::default() })
    }

    pub fn waiting(&self) -> usize {
        self.waiters.borrow().len()
    }

    /// Who waits for a place, oldest first.
    pub fn waiting_list(&self) -> Vec<Waiting> {
        self.waiters.borrow().iter().map(|waiter| Waiting { title: waiter.title.clone(), since: Num(waiter.since) }).collect()
    }

    /// A place for one process: at once when one is free and nobody waits before, else once one frees. All that comes
    /// before the wait is done by the call itself, so that the line is in the order of the calls. `on_wait` is called once,
    /// when it has to wait. `refused`, asked while it waits: why it is not wanted any more, which takes it out of the line
    /// with that reason, before it makes any process let go.
    pub fn take(self: &Rc<Self>, on_wait: impl FnOnce(), refused: Option<Refused>, title: &str) -> impl Future<Output = Result<Seat, NoSeat>> + 'static {
        self.take_telling(on_wait, refused, title, None)
    }

    /// `take`, with `failed` called by the `check()` that ends the wait without a place, before anything else runs. A task
    /// waiting for the future only hears of it later: too late for one whose line must not be written to any more.
    pub fn take_telling(
        self: &Rc<Self>,
        on_wait: impl FnOnce(),
        refused: Option<Refused>,
        title: &str,
        failed: Option<Failed>,
    ) -> impl Future<Output = Result<Seat, NoSeat>> + 'static {
        let (answer, answered) = oneshot::channel();
        if self.waiting() == 0 && self.available() > 0 {
            // the receiver is right here
            let _ = answer.send(Ok(self.grant()));
        } else {
            on_wait();
            self.last.set(self.last.get() + 1);
            let waiter = Waiter { id: self.last.get(), title: title.to_owned(), since: self.room.now(), refused, failed, answer };
            self.waiters.borrow_mut().push_back(waiter);
            self.arm();
        }
        async move {
            match answered.await {
                Ok(answer) => answer,
                // the places are gone with the server: nothing goes on by itself
                Err(_) => pending().await,
            }
        }
    }

    /// Hands the places now free to the oldest waiting ones, and fails those that waited too long.
    // No borrow is held while the room or a `refused` is asked: they may let a process go, which comes back here.
    pub fn check(self: &Rc<Self>) {
        let now = self.room.now();
        let mut told = Vec::new();
        let ids: Vec<u64> = self.waiters.borrow().iter().rev().map(|waiter| waiter.id).collect();
        for id in ids {
            let Some((since, refused, left)) = self.find(id, |waiter| (waiter.since, waiter.refused.clone(), waiter.answer.is_closed())) else { continue };
            if left {
                // nobody waits for the answer any more
                self.remove(id);
                continue;
            }
            let reason = refused.and_then(|refused| refused());
            if reason.is_none() && now - since < self.limit.as_millis() as f64 {
                continue;
            }
            let Some(waiter) = self.remove(id) else { continue };
            let error = reason.map_or_else(|| NoSeat::TimedOut(self.timed_out()), NoSeat::Refused);
            let _ = waiter.answer.send(Err(error.clone()));
            told.extend(waiter.failed.map(|failed| (failed, error)));
        }
        while self.waiting() > 0 && self.available() > 0 {
            let Some(waiter) = self.waiters.borrow_mut().pop_front() else { break };
            // a seat nobody takes is given back as it is dropped
            let _ = waiter.answer.send(Ok(self.grant()));
        }
        if self.waiting() == 0 {
            self.stop();
        }
        // once the line is as it stays: what they write may take a new place
        for (failed, why) in told {
            failed(&why);
        }
    }

    /// Ends the timer. Those waiting stay in the line.
    pub fn stop(&self) {
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }

    fn timed_out(&self) -> SeatTimeout {
        let minutes = (self.limit.as_secs_f64() / 60.0).round();
        let places = self.room.places();
        SeatTimeout { minutes, places, message: self.room.timed_out(minutes, places) }
    }

    fn find<T>(&self, id: u64, read: impl FnOnce(&Waiter) -> T) -> Option<T> {
        self.waiters.borrow().iter().find(|waiter| waiter.id == id).map(read)
    }

    fn remove(&self, id: u64) -> Option<Waiter> {
        let mut waiters = self.waiters.borrow_mut();
        let at = waiters.iter().position(|waiter| waiter.id == id)?;
        waiters.remove(at)
    }

    fn available(&self) -> i64 {
        let free = self.room.free(self.granted.get() + 1);
        // read again: the room may have let a process go and looked at the line itself
        free - self.granted.get() as i64
    }

    fn grant(self: &Rc<Self>) -> Seat {
        self.granted.set(self.granted.get() + 1);
        Seat { seats: Rc::downgrade(self) }
    }

    fn arm(self: &Rc<Self>) {
        let Some(every) = self.every else { return };
        if self.timer.borrow().is_some() {
            return;
        }
        let seats = Rc::downgrade(self);
        let mut tick = interval_at(Instant::now() + every, every);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        self.timer.replace(Some(spawn_local(async move {
            loop {
                tick.tick().await;
                let Some(seats) = seats.upgrade() else { break };
                seats.check();
            }
        })));
    }
}

#[cfg(test)]
mod tests;
