//! The old `wakes.test.ts`, what it says of a pipeline: an agent woken while the places are full, its messages going through
//! Wakes as the server wires them.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, ready};

use super::*;
use crate::automation::triggers::seats::{SeatRoom, Seats};
use crate::automation::triggers::wakes::{Lost, Wakes, WakesHost};

/// Sessions, the places their processes take, and who was sent what.
#[derive(Default)]
struct Office {
    places: Cell<usize>,
    alive: RefCell<HashSet<String>>,
    states: RefCell<HashMap<String, SessionState>>,
    sent: RefCell<Vec<(String, String)>>,
    count: Cell<usize>,
    teams: RefCell<Option<Rc<Teams>>>,
    wakes: RefCell<Option<Rc<Wakes>>>,
}

impl Office {
    fn teams(&self) -> Rc<Teams> {
        self.teams.borrow().clone().expect("the pipelines")
    }
    fn wakes(&self) -> Rc<Wakes> {
        self.wakes.borrow().clone().expect("the wakes")
    }
    fn deliver(self: &Rc<Self>, session_id: &str, text: &str, outside: bool) -> Result<(), String> {
        let (office, id, text) = (self.clone(), session_id.to_owned(), text.to_owned());
        let send = Box::new(move || {
            office.alive.borrow_mut().insert(id.clone());
            office.states.borrow_mut().insert(id.clone(), SessionState::Work);
            office.sent.borrow_mut().push((id, text));
            Ok(())
        });
        self.wakes().send(session_id, send, outside)
    }
}

impl SeatRoom for Office {
    fn free(&self, _wanted: usize) -> i64 {
        self.places.get() as i64 - self.alive.borrow().len() as i64
    }
    fn places(&self) -> usize {
        self.places.get()
    }
    fn timed_out(&self, _minutes: f64, _places: usize) -> String {
        "no place".to_owned()
    }
}

struct Host(Rc<Office>);

impl WakesHost for Host {
    fn sleeps(&self, session_id: &str) -> bool {
        !self.0.alive.borrow().contains(session_id)
    }
    fn refused(&self, _session_id: &str) -> Option<String> {
        None
    }
    fn over(&self, session_id: &str) -> bool {
        self.0.teams().run_of(session_id).is_some_and(|(run, _)| run.borrow().ended == Some(true))
    }
    fn title(&self, session_id: &str) -> String {
        session_id.to_owned()
    }
    fn on_wait(&self, session_id: &str) {
        self.0.teams().waits_for_seat(session_id, self.0.places.get());
    }
    fn on_lost(&self, session_id: &str, _why: &Lost) {
        let (teams, id) = (self.0.teams(), session_id.to_owned());
        spawn_local(async move { teams.turn_ended(&id, TurnEnd::Exited).await });
    }
}

impl TeamsHost for Host {
    fn start(&self, _asked: StartAsked, _on_wait: OnWait) -> LocalBoxFuture<'static, Result<String, String>> {
        let office = &self.0;
        office.count.set(office.count.get() + 1);
        let id = format!("s{}", office.count.get());
        office.states.borrow_mut().insert(id.clone(), SessionState::Work);
        office.alive.borrow_mut().insert(id.clone());
        ready(Ok(id)).boxed_local()
    }
    fn send(&self, session_id: &str, text: &str, _attached: Option<&Attached>) -> Result<(), String> {
        self.0.deliver(session_id, text, false)
    }
    fn session_state(&self, session_id: &str) -> Option<SessionState> {
        let state = self.0.states.borrow().get(session_id).cloned()?;
        Some(if self.0.wakes().is_waiting(session_id) { SessionState::Starting } else { state })
    }
    fn last_words(&self, _session_id: &str) -> String {
        String::new()
    }
    fn allowed_folder(&self, cwd: &str) -> Option<String> {
        Some(cwd.to_owned())
    }
    fn user(&self) -> String {
        "Julien".to_owned()
    }
    fn on_change(&self) {}
    fn log(&self, _message: &str, _error: Option<&str>) {}
    fn interrupt(&self, session_id: &str) {
        if self.0.wakes().hold(session_id) {
            let (teams, id) = (self.0.teams(), session_id.to_owned());
            spawn_local(async move { teams.turn_ended(&id, TurnEnd::Interrupted).await });
        }
    }
    fn unline(&self, session_id: &str) {
        self.0.wakes().hold(session_id);
    }
    fn reline(&self, session_id: &str) {
        self.0.wakes().resume(session_id);
    }
}

/// A pipeline of one agent gone to rest, its places all taken.
struct Resting {
    office: Rc<Office>,
    seats: Rc<Seats>,
    teams: Rc<Teams>,
    run: Run,
    lead: String,
    malo: String,
    _folder: tempfile::TempDir,
}

impl Resting {
    async fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let office = Rc::new(Office::default());
        office.places.set(10);
        let seats = Seats::new(office.clone(), Duration::from_millis(60_000), None);
        *office.wakes.borrow_mut() = Some(Wakes::new(seats.clone(), Rc::new(Host(office.clone()))));
        let teams = Teams::new(folder.path().join("teams.json"), Rc::new(Host(office.clone())));
        *office.teams.borrow_mut() = Some(teams.clone());
        let (_, run) = {
            let team = teams.save(None, &input(json!({ "members": [member("m1", "Malo", json!({}))] }))).await.expect("saved");
            let run = teams.launch(&team.id, "Ship it", None, &[], false, None).await.expect("launched");
            (team.id, run)
        };
        settle().await;
        let lead = run.borrow().lead_session_id.clone().expect("a lead");
        let malo = run.borrow().members[0].session_id.clone().expect("Malo's session");
        let resting = Self { office, seats, teams, run, lead, malo, _folder: folder };
        // Malo's process goes to rest, and every place is then taken by something else
        resting.rest(&resting.malo);
        resting.office.places.set(resting.office.alive.borrow().len());
        resting
    }

    fn rest(&self, session_id: &str) {
        self.office.alive.borrow_mut().remove(session_id);
        self.office.states.borrow_mut().insert(session_id.to_owned(), SessionState::Wait);
    }

    async fn free(&self) {
        self.office.places.set(self.office.places.get() + 1);
        self.seats.check();
        settle().await;
    }

    async fn say(&self, words: &str) {
        self.teams.say(&self.lead, words, false).await.expect("said");
        settle().await;
    }

    /// News of Malo's pull request, which no stop keeps back.
    async fn news(&self, words: &str) {
        self.office.deliver(&self.malo, words, true).expect("taken");
        settle().await;
    }

    fn to_malo(&self) -> Vec<String> {
        self.office.sent.borrow().iter().filter(|(id, _)| *id == self.malo).map(|(_, text)| text.clone()).collect()
    }

    fn malo_step(&self) -> MemberStep {
        now_of(&self.run, "m1").step
    }
}

/// gets two messages once each, in order, after a place frees, the room saying it waits
#[test]
fn gets_two_messages_in_order_once_a_place_frees() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo first question").await;
        test.say("@Malo second question").await;
        assert_eq!(test.to_malo(), Vec::<String>::new());
        let waiting: Vec<Option<String>> = feed(&test.run).into_iter().filter(|post| post.kind == PostKind::Seat).map(|post| post.from).collect();
        assert_eq!(waiting, [Some("m1".to_owned())]);
        test.free().await;
        let got = test.to_malo();
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("first question") && got[1].contains("second question"), "{got:?}");
    });
}

/// keeps the pipeline open and the agent working meanwhile
#[test]
fn keeps_the_pipeline_open_while_an_agent_waits_for_a_place() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo still there?").await;
        test.rest(&test.lead);
        test.office.states.borrow_mut().insert(test.lead.clone(), SessionState::Closed);
        test.office.states.borrow_mut().insert(test.malo.clone(), SessionState::Closed);
        test.teams.sweep();
        settle().await;
        assert_eq!(test.run.borrow().ended, None);
        assert!(test.teams.is_working(&id_of(&test.run)));
        assert_eq!(test.malo_step(), Started);
    });
}

/// sends nothing when the run is closed while it waits
#[test]
fn sends_nothing_once_the_run_is_closed() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo too late").await;
        test.teams.end(&id_of(&test.run));
        settle().await;
        test.free().await;
        assert_eq!(test.to_malo(), Vec::<String>::new());
        assert!(!test.office.wakes().is_waiting(&test.malo));
    });
}

/// gets the news of its pull request after the run ended, once a place frees
#[test]
fn gets_the_news_after_the_run_ended() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo too late").await;
        test.teams.end(&id_of(&test.run));
        test.news("checks failed").await;
        assert_eq!(test.to_malo(), Vec::<String>::new());
        test.free().await;
        assert_eq!(test.to_malo(), ["checks failed"]);
    });
}

/// gets the news waiting when the user stops the run and then ends it
#[test]
fn gets_the_waiting_news_after_a_stop_and_an_end() {
    local(async {
        let test = Resting::new().await;
        test.news("checks failed").await;
        test.teams.halt(&id_of(&test.run));
        test.teams.end(&id_of(&test.run));
        settle().await;
        test.free().await;
        assert_eq!(test.to_malo(), ["checks failed"]);
    });
}

/// shows the agent interrupted when Snowkite stops before a place freed, without writing to the lead
#[test]
fn shows_the_agent_interrupted_at_a_stop() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo not in time").await;
        let before = test.office.sent.borrow().len();
        test.teams.cut_off(&test.office.wakes().sessions());
        settle().await;
        assert_eq!(test.malo_step(), Interrupted);
        assert_eq!(last_post(&test.run).kind, PostKind::Interrupted);
        assert_eq!(test.office.sent.borrow().len(), before);
    });
}

/// stopped by the user, keeps an agent already done from waking until the pipeline goes on
#[test]
fn a_stop_keeps_a_done_agent_asleep() {
    local(async {
        let test = Resting::new().await;
        test.teams.turn_ended(&test.malo, TurnEnd::Done).await;
        test.say("@Malo one more thing").await;
        test.teams.halt(&id_of(&test.run));
        test.free().await;
        test.free().await;
        assert_eq!(test.to_malo(), Vec::<String>::new());
        assert_eq!(test.malo_step(), Done);
        assert!(test.teams.go_on(&id_of(&test.run)).await);
        settle().await;
        assert_eq!(test.to_malo().len(), 1);
    });
}

/// stopped by the user while it waits, wakes only once the pipeline goes on, with its messages
#[test]
fn a_stop_keeps_a_waiting_agent_asleep() {
    local(async {
        let test = Resting::new().await;
        test.say("@Malo keep this").await;
        test.teams.halt(&id_of(&test.run));
        test.free().await;
        test.free().await;
        assert_eq!(test.to_malo(), Vec::<String>::new());
        assert_eq!(test.malo_step(), Interrupted);
        assert!(test.teams.go_on(&id_of(&test.run)).await);
        settle().await;
        let got = test.to_malo();
        assert_eq!(got.len(), 2);
        assert!(got[0].contains("keep this"), "{got:?}");
    });
}
