//! The old `seats.test.ts`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use tokio::task::{LocalSet, spawn_local, yield_now};

use super::*;
use crate::i18n::st;

const MINUTE: f64 = 60_000.0;

/// `free` is `places - live`.
struct Room {
    places: Cell<usize>,
    live: Cell<usize>,
    now: Cell<f64>,
    asked: RefCell<Vec<usize>>,
}

impl SeatRoom for Room {
    fn free(&self, wanted: usize) -> i64 {
        self.asked.borrow_mut().push(wanted);
        self.places.get() as i64 - self.live.get() as i64
    }
    fn places(&self) -> usize {
        self.places.get()
    }
    fn timed_out(&self, minutes: f64, places: usize) -> String {
        format!("no place in {minutes} min ({places}/{places})")
    }
    fn now(&self) -> f64 {
        self.now.get()
    }
}

fn setup(places: usize, limit_minutes: u64) -> (Rc<Seats>, Rc<Room>) {
    let room = Rc::new(Room { places: Cell::new(places), live: Cell::new(places), now: Cell::new(0.0), asked: RefCell::default() });
    (Seats::new(room.clone(), Duration::from_secs(limit_minutes * 60), None), room)
}

/// Lets every task that can run do so.
async fn settled() {
    for _ in 0..10 {
        yield_now().await;
    }
}

/// A take in a task of its own: what it ended with, once it did.
type Answer = Rc<RefCell<Option<Result<Seat, NoSeat>>>>;

fn waiting_for(taking: impl Future<Output = Result<Seat, NoSeat>> + 'static) -> Answer {
    let answer = Answer::default();
    let kept = answer.clone();
    spawn_local(async move {
        let got = taking.await;
        kept.replace(Some(got));
    });
    answer
}

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().expect("a runtime");
    LocalSet::new().block_on(&runtime, test);
}

/// gives one at once when a place is free and nobody waits
#[test]
fn gives_one_at_once() {
    run(async {
        let (seats, room) = setup(12, 120);
        room.live.set(11);
        let waited = Cell::new(false);
        let seat = seats.take(|| waited.set(true), None, "").await;
        assert!(seat.is_ok() && !waited.get());
        assert_eq!(seats.waiting(), 0);
    });
}

/// makes a run wait while every place is taken, then starts it when one frees
#[test]
fn makes_a_run_wait() {
    run(async {
        let (seats, room) = setup(12, 120);
        let waited = Cell::new(0);
        let answer = waiting_for(seats.take(|| waited.set(waited.get() + 1), None, ""));
        seats.check();
        settled().await;
        assert_eq!((waited.get(), answer.borrow().is_some(), seats.waiting()), (1, false, 1), "told once that it waits");
        room.live.set(11);
        seats.check();
        settled().await;
        assert!(matches!(*answer.borrow(), Some(Ok(_))));
        assert_eq!(seats.waiting(), 0);
    });
}

/// hands one freed place to the oldest waiting, and the next only once that one has started
#[test]
fn hands_one_freed_place_to_the_oldest() {
    run(async {
        let (seats, room) = setup(12, 120);
        let first = waiting_for(seats.take(|| {}, None, ""));
        let second = waiting_for(seats.take(|| {}, None, ""));
        room.live.set(11);
        seats.check();
        seats.check();
        settled().await;
        assert!(first.borrow().is_some() && second.borrow().is_none(), "a place handed out counts until its process is up");
        room.live.set(12);
        first.borrow_mut().take();
        settled().await;
        assert!(second.borrow().is_none(), "its process took the place");
        room.live.set(11);
        seats.check();
        settled().await;
        assert!(second.borrow().is_some());
    });
}

/// a place handed back unused goes to the next one waiting
#[test]
fn a_place_handed_back_goes_to_the_next() {
    run(async {
        let (seats, room) = setup(12, 120);
        let first = waiting_for(seats.take(|| {}, None, ""));
        let second = waiting_for(seats.take(|| {}, None, ""));
        room.live.set(11);
        seats.check();
        settled().await;
        // given back once: a Seat cannot be released twice
        first.borrow_mut().take();
        settled().await;
        assert!(second.borrow().is_some(), "its start failed: the place is free again");
    });
}

/// asks for as many places as it hands out, so that idle processes can be let go for each
#[test]
fn asks_for_as_many_places_as_it_hands_out() {
    run(async {
        let (seats, room) = setup(2, 1);
        let _waiting = waiting_for(seats.take(|| {}, None, ""));
        seats.check();
        let asked = room.asked.borrow();
        assert!(!asked.is_empty() && asked.iter().all(|&wanted| wanted == 1), "{asked:?}");
    });
}

/// takes out of the line one no longer wanted, before handing it a place
#[test]
fn takes_out_of_the_line_one_no_longer_wanted() {
    run(async {
        let (seats, room) = setup(12, 120);
        let gone = Rc::new(Cell::new(false));
        let asked = gone.clone();
        let refused = waiting_for(seats.take(|| {}, Some(Rc::new(move || asked.get().then(|| "pipeline closed".to_owned()))), ""));
        let second = waiting_for(seats.take(|| {}, None, ""));
        gone.set(true);
        room.live.set(11);
        seats.check();
        settled().await;
        assert!(matches!(&*refused.borrow(), Some(Err(NoSeat::Refused(why))) if why == "pipeline closed"));
        assert!(matches!(*second.borrow(), Some(Ok(_))), "the place went to the next one");
    });
}

/// fails a wait past the limit, with the reason
#[test]
fn fails_a_wait_past_the_limit() {
    run(async {
        let (seats, room) = setup(12, 120);
        let answer = waiting_for(seats.take(|| {}, None, ""));
        room.now.set(119.0 * MINUTE);
        seats.check();
        assert_eq!(seats.waiting(), 1);
        room.now.set(120.0 * MINUTE);
        seats.check();
        settled().await;
        let expected = SeatTimeout { minutes: 120.0, places: 12, message: "no place in 120 min (12/12)".into() };
        assert!(matches!(&*answer.borrow(), Some(Err(NoSeat::TimedOut(timeout))) if *timeout == expected));
        assert_eq!(seats.waiting(), 0);
    });
}

/// names who waits and since when, oldest first
#[test]
fn names_who_waits_and_since_when() {
    run(async {
        let (seats, room) = setup(12, 120);
        let _first = waiting_for(seats.take(|| {}, None, "nightly review"));
        room.now.set(MINUTE);
        let _second = waiting_for(seats.take(|| {}, None, "team · Ada"));
        let entry = |title: &str, since: f64| Waiting { title: title.into(), since: Num(since) };
        assert_eq!(seats.waiting_list(), [entry("nightly review", 0.0), entry("team · Ada", MINUTE)]);
        room.live.set(11);
        seats.check();
        settled().await;
        assert_eq!(seats.waiting_list(), [entry("team · Ada", MINUTE)]);
    });
}

/// says the number of places in effect when a wait times out, not the one it started with
#[test]
fn says_the_places_in_effect_when_it_times_out() {
    run(async {
        let (seats, room) = setup(10, 1);
        let answer = waiting_for(seats.take(|| {}, None, ""));
        room.places.set(18);
        room.live.set(18);
        room.now.set(MINUTE);
        seats.check();
        settled().await;
        assert!(matches!(&*answer.borrow(), Some(Err(NoSeat::TimedOut(timeout))) if timeout.places == 18 && timeout.message.ends_with("(18/18)")));
    });
}

/// counts in the singular and says how many places are really kept
#[test]
fn counts_in_the_singular() {
    let no_seat = |places, kept, locked| (st().triggers.no_seat)(120.0, places, kept, locked);
    let one = no_seat(1.0, 2.0, false);
    assert!(!one.contains("1 places") && !one.contains("1 pipelines"), "{one}");
    assert!(one.contains("2 autres restent"), "{one}");
    let none_kept = no_seat(1.0, 0.0, false);
    assert!(!none_kept.contains("restent") && !none_kept.contains("reste "), "{none_kept}");
    assert!(no_seat(1.0, 1.0, false).contains("1 autre reste"));
    let locked = no_seat(10.0, 2.0, true);
    assert!(locked.contains("OFFICE_MAX_LIVE") && !locked.contains("Réglages"), "{locked}");
}

/// Not in the old tests: the timer that looks for a place while nothing calls `check()`.
#[test]
fn looks_for_a_place_by_itself() {
    run(async {
        let room = Rc::new(Room { places: Cell::new(1), live: Cell::new(1), now: Cell::new(0.0), asked: RefCell::default() });
        let seats = Seats::new(room.clone(), Duration::from_secs(60), Some(Duration::from_secs(2)));
        let answer = waiting_for(seats.take(|| {}, None, ""));
        room.live.set(0);
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert!(matches!(*answer.borrow(), Some(Ok(_))));
        // and `stop` ends it: a later wait is left alone
        room.live.set(1);
        let left = waiting_for(seats.take(|| {}, None, ""));
        seats.stop();
        room.live.set(0);
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(left.borrow().is_none());
    });
}

/// One place, and a room that looks at the line again while it says so, as letting an idle process go does.
#[derive(Default)]
struct LetsGo {
    seats: RefCell<Weak<Seats>>,
    free: Cell<i64>,
    looking: Cell<bool>,
}

impl SeatRoom for LetsGo {
    fn free(&self, _wanted: usize) -> i64 {
        if let Some(seats) = self.seats.borrow().upgrade()
            && !self.looking.replace(true)
        {
            seats.check();
            self.looking.set(false);
        }
        self.free.get()
    }
    fn places(&self) -> usize {
        1
    }
    fn timed_out(&self, _minutes: f64, _places: usize) -> String {
        String::new()
    }
}

/// Not in the old tests: what was handed out while the room was asked counts.
#[test]
fn counts_the_places_handed_out_while_the_room_is_asked() {
    run(async {
        let room = Rc::new(LetsGo::default());
        let seats = Seats::new(room.clone(), Duration::from_secs(60), None);
        let first = waiting_for(seats.take(|| {}, None, ""));
        let second = waiting_for(seats.take(|| {}, None, ""));
        room.seats.replace(Rc::downgrade(&seats));
        room.free.set(1);
        seats.check();
        settled().await;
        assert!(first.borrow().is_some() && second.borrow().is_none());
        assert_eq!(seats.waiting(), 1);
    });
}
