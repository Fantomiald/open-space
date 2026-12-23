//! server/wakes.test.ts.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use tokio::task::{LocalSet, yield_now};

use super::*;
use crate::automation::triggers::seats::SeatRoom;

// Those below drive the pipeline engine (server/teams.ts) over these messages: they go with it.
// not carried: gets two messages once each, in order, after a place frees, the room saying it waits
// because: drives the pipeline engine, which is not in this module
// not carried: keeps the pipeline open and the agent working meanwhile
// because: drives the pipeline engine, which is not in this module
// not carried: sends nothing when the run is closed while it waits
// because: drives the pipeline engine, which is not in this module
// not carried: gets the news of its pull request after the run ended, once a place frees
// because: drives the pipeline engine, which is not in this module
// not carried: gets the news waiting when the user stops the run and then ends it
// because: drives the pipeline engine, which is not in this module
// not carried: shows the agent interrupted when Atrium stops before a place freed, without writing to the lead
// because: drives the pipeline engine, which is not in this module
// not carried: stopped by the user, keeps an agent already done from waking until the pipeline goes on
// because: drives the pipeline engine, which is not in this module
// not carried: stopped by the user while it waits, wakes only once the pipeline goes on, with its messages
// because: drives the pipeline engine, which is not in this module

/// Sessions as the server wires them: sending to a sleeping one starts it, and a process takes one of the places.
#[derive(Default)]
struct Office {
    places: Cell<usize>,
    now: Cell<f64>,
    alive: RefCell<HashSet<String>>,
    sent: RefCell<Vec<String>>,
    lost: RefCell<Vec<(String, Lost)>>,
    waited: RefCell<Vec<String>>,
    unwanted: RefCell<HashMap<String, String>>,
    over: RefCell<HashSet<String>>,
    /// gone: no message could start it
    gone: RefCell<HashSet<String>>,
}

impl SeatRoom for Office {
    fn free(&self, _wanted: usize) -> i64 {
        self.places.get() as i64 - self.alive.borrow().len() as i64
    }
    fn places(&self) -> usize {
        self.places.get()
    }
    fn timed_out(&self, minutes: f64, _places: usize) -> String {
        format!("no place in {minutes} min")
    }
    fn now(&self) -> f64 {
        self.now.get()
    }
}

impl WakesHost for Office {
    fn sleeps(&self, session_id: &str) -> bool {
        !self.alive.borrow().contains(session_id) && !self.gone.borrow().contains(session_id)
    }
    fn refused(&self, session_id: &str) -> Option<String> {
        self.unwanted.borrow().get(session_id).cloned()
    }
    fn over(&self, session_id: &str) -> bool {
        self.over.borrow().contains(session_id)
    }
    fn title(&self, session_id: &str) -> String {
        format!("session {session_id}")
    }
    fn on_wait(&self, session_id: &str) {
        self.waited.borrow_mut().push(session_id.to_owned());
    }
    fn on_lost(&self, session_id: &str, why: &Lost) {
        self.lost.borrow_mut().push((session_id.to_owned(), why.clone()));
    }
}

struct Setup {
    office: Rc<Office>,
    seats: Rc<Seats>,
    wakes: Rc<Wakes>,
}

fn setup(places: usize) -> Setup {
    let office = Rc::new(Office { places: Cell::new(places), ..Office::default() });
    let seats = Seats::new(office.clone(), Duration::from_secs(60), None);
    let wakes = Wakes::new(seats.clone(), office.clone());
    Setup { office, seats, wakes }
}

impl Setup {
    fn write(&self, session_id: &str, text: &str, outside: bool) {
        let (office, id, line) = (self.office.clone(), session_id.to_owned(), format!("{session_id}: {text}"));
        let delivery: Delivery = Box::new(move || {
            office.alive.borrow_mut().insert(id);
            office.sent.borrow_mut().push(line);
            Ok(())
        });
        self.wakes.send(session_id, delivery, outside).expect("sent or kept");
    }
    fn send(&self, session_id: &str, text: &str) {
        self.write(session_id, text, false);
    }
    fn news(&self, session_id: &str, text: &str) {
        self.write(session_id, text, true);
    }
    async fn check(&self) {
        self.seats.check();
        tick().await;
    }
    fn alive(&self, session_id: &str) {
        self.office.alive.borrow_mut().insert(session_id.to_owned());
    }
    fn rest(&self, session_id: &str) {
        self.office.alive.borrow_mut().remove(session_id);
    }
    fn unwanted(&self, session_id: &str, why: &str) {
        self.office.unwanted.borrow_mut().insert(session_id.to_owned(), why.to_owned());
    }
    fn sent(&self) -> Vec<String> {
        self.office.sent.borrow().clone()
    }
    fn lost(&self) -> Vec<(String, Lost)> {
        self.office.lost.borrow().clone()
    }
}

async fn tick() {
    for _ in 0..10 {
        yield_now().await;
    }
}

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
    LocalSet::new().block_on(&runtime, test);
}

/// keeps what a stop holds back when no place came in time for the news
#[test]
fn keeps_what_a_stop_holds_back_when_no_place_came() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "pipeline");
        it.wakes.hold("a");
        it.news("a", "news");
        it.office.now.set(60_001.0);
        it.check().await;
        assert_eq!(it.lost().len(), 1);
        it.rest("busy");
        it.wakes.resume("a");
        it.check().await;
        assert_eq!(it.sent(), ["a: pipeline"]);
    });
}

/// sends at once to a session whose process is there, its errors let through
#[test]
fn sends_at_once_to_a_session_that_is_there() {
    run(async {
        let it = setup(0);
        it.alive("a");
        it.send("a", "hello");
        assert_eq!(it.sent(), ["a: hello"]);
        assert_eq!(it.wakes.send("a", Box::new(|| Err("closing".into())), false), Err("closing".to_owned()));
    });
}

/// keeps the messages of a sleeping one until a place frees, then sends each once, in order
#[test]
fn keeps_the_messages_until_a_place_frees() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.send("a", "second");
        it.check().await;
        assert!(it.sent().is_empty());
        assert!(it.wakes.is_waiting("a"));
        assert_eq!(it.seats.waiting(), 1, "one place for the session, not one per message");
        assert_eq!(*it.office.waited.borrow(), ["a"], "said once");
        assert_eq!(it.seats.waiting_list().iter().map(|each| each.title.as_str()).collect::<Vec<_>>(), ["session a"]);
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: first", "a: second"]);
        assert!(!it.wakes.is_waiting("a"));
        it.check().await;
        assert_eq!(it.sent().len(), 2);
    });
}

/// takes a free place without saying it waits
#[test]
fn takes_a_free_place_without_saying_it_waits() {
    run(async {
        let it = setup(1);
        it.send("a", "first");
        tick().await;
        assert_eq!(it.sent(), ["a: first"]);
        assert!(it.office.waited.borrow().is_empty());
    });
}

/// gives the place back once sent, so the next sleeping one takes its turn
#[test]
fn gives_the_place_back_once_sent() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "for a");
        it.send("b", "for b");
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: for a"]);
        it.rest("a");
        it.check().await;
        assert_eq!(it.sent(), ["a: for a", "b: for b"]);
    });
}

/// sends them all, older first, once the user woke the session by hand
#[test]
fn sends_them_all_once_woken_by_hand() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.alive("a");
        assert!(!it.wakes.is_waiting("a"));
        it.send("a", "second");
        assert_eq!(it.sent(), ["a: first", "a: second"]);
        it.check().await;
        assert_eq!(it.sent().len(), 2, "nothing twice once its place in line is looked at");
    });
}

/// leaves the line without a new message when the user woke the session
#[test]
fn leaves_the_line_when_woken_by_hand() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.alive("a");
        it.check().await;
        assert_eq!(it.sent(), ["a: first"]);
        assert_eq!(it.seats.waiting(), 0);
        assert!(it.lost().is_empty());
    });
}

/// drops the messages of a session not wanted any more
#[test]
fn drops_the_messages_of_a_session_not_wanted() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.unwanted("a", "closed");
        it.rest("busy");
        it.check().await;
        assert!(it.sent().is_empty());
        assert!(!it.wakes.is_waiting("a"));
        assert_eq!(it.seats.waiting(), 0);
        assert!(it.lost().is_empty(), "nothing to tell the user");
    });
}

/// drops quietly those of a session gone, which no message could start
#[test]
fn drops_quietly_those_of_a_session_gone() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.office.gone.borrow_mut().insert("a".into());
        it.unwanted("a", "gone");
        it.check().await;
        assert!(it.sent().is_empty());
        assert!(it.lost().is_empty());
    });
}

/// once its run is over, drops what the pipeline wrote and still sends the news from outside
#[test]
fn once_its_run_is_over_sends_the_news_only() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.news("a", "checks failed");
        it.office.over.borrow_mut().insert("a".into());
        assert!(it.wakes.is_waiting("a"));
        assert_eq!(it.wakes.sessions(), ["a"]);
        it.news("a", "changes asked");
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: checks failed", "a: changes asked"]);
        assert!(it.lost().is_empty());
    });
}

/// gives up its place in line when its run ends and only pipeline messages waited
#[test]
fn gives_up_its_place_when_its_run_ends() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.office.over.borrow_mut().insert("a".into());
        it.check().await;
        assert_eq!(it.seats.waiting(), 0);
        assert!(!it.wakes.is_waiting("a"));
        assert!(it.wakes.sessions().is_empty());
        assert!(it.sent().is_empty());
    });
}

/// stopped, keeps the pipeline messages back and lets the news take its turn
#[test]
fn stopped_keeps_the_pipeline_messages_back() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.news("a", "checks failed");
        assert!(it.wakes.hold("a"));
        assert!(it.wakes.is_waiting("a"), "the news still waits");
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: checks failed"]);
        assert_eq!(it.wakes.sessions(), ["a"], "the rest is kept");
    });
}

/// stopped, then news arrives: only the news goes, the pipeline messages once it goes on
#[test]
fn stopped_then_news_arrives() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.wakes.hold("a");
        it.news("a", "checks failed");
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: checks failed"]);
        it.news("a", "changes asked");
        assert_eq!(it.sent(), ["a: checks failed", "a: changes asked"]);
        it.rest("a");
        it.wakes.resume("a");
        tick().await;
        assert_eq!(it.sent(), ["a: checks failed", "a: changes asked", "a: from the pipeline"]);
    });
}

/// asks again whether it is wanted once the place is there
#[test]
fn asks_again_once_the_place_is_there() {
    run(async {
        let it = setup(1);
        it.send("a", "first");
        it.unwanted("a", "closed");
        tick().await;
        assert!(it.sent().is_empty());
    });
}

/// tells when no place came in time, and keeps nothing
#[test]
fn tells_when_no_place_came_in_time() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.office.now.set(60_000.0);
        it.check().await;
        assert!(!it.wakes.is_waiting("a"));
        assert!(matches!(it.lost().as_slice(), [(id, Lost::NoPlace(_))] if id == "a"));
        it.rest("busy");
        it.check().await;
        assert!(it.sent().is_empty());
    });
}

/// tells once when what waited cannot be sent
#[test]
fn tells_once_when_what_waited_cannot_be_sent() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        for _ in 0..2 {
            it.wakes.send("a", Box::new(|| Err("the folder is gone".into())), false).expect("kept");
        }
        it.rest("busy");
        it.check().await;
        assert_eq!(it.lost(), [("a".to_owned(), Lost::Failed("the folder is gone".into()))]);
    });
}

/// held out of the line, takes no place until a new message, then sends everything
#[test]
fn held_takes_no_place_until_a_new_message() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        assert!(it.wakes.hold("a"));
        assert!(!it.wakes.hold("a"), "it does not wait any more");
        assert!(!it.wakes.is_waiting("a"));
        it.rest("busy");
        it.check().await;
        assert!(it.sent().is_empty());
        assert_eq!(it.seats.waiting(), 0);
        it.send("a", "go on");
        tick().await;
        assert_eq!(it.sent(), ["a: first", "a: go on"]);
    });
}

/// takes its turn again once resumed, without a new message
#[test]
fn takes_its_turn_again_once_resumed() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.wakes.hold("a");
        it.wakes.resume("a");
        it.wakes.resume("a");
        it.wakes.resume("nobody");
        assert!(it.wakes.is_waiting("a"));
        it.rest("busy");
        it.check().await;
        it.check().await;
        assert_eq!(it.sent(), ["a: first"]);
    });
}

/// can send at once what it holds, whatever the places
#[test]
fn can_send_at_once_what_it_holds() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "first");
        it.wakes.flush("a");
        assert_eq!(it.sent(), ["a: first"]);
        assert!(!it.wakes.is_waiting("a"));
    });
}

/// names the sessions whose messages wait, those still wanted
#[test]
fn names_the_sessions_whose_messages_wait() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        for id in ["a", "b", "c"] {
            it.send(id, "first");
        }
        it.wakes.hold("b");
        it.wakes.hold("c");
        it.unwanted("c", "closed");
        assert_eq!(it.wakes.sessions(), ["a", "b"]);
    });
}

/// Not in the old tests: news written once the line gave its place up, before anything else had run.
#[test]
fn keeps_the_news_that_follows_a_refused_place() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.office.over.borrow_mut().insert("a".into());
        it.seats.check();
        it.news("a", "checks failed");
        tick().await;
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: checks failed"]);
        assert!(it.lost().is_empty());
    });
}

/// Not in the old tests: the same once no place came in time. What waited is lost, the news takes a new place in the line.
#[test]
fn keeps_the_news_that_follows_a_wait_too_long() {
    run(async {
        let it = setup(1);
        it.alive("busy");
        it.send("a", "from the pipeline");
        it.office.now.set(60_000.0);
        it.seats.check();
        it.news("a", "checks failed");
        tick().await;
        it.rest("busy");
        it.check().await;
        assert_eq!(it.sent(), ["a: checks failed"]);
        assert!(matches!(it.lost().as_slice(), [(id, Lost::NoPlace(_))] if id == "a"));
    });
}
