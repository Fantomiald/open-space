//! The places of the live processes, and the stop of the server.

use std::cell::Cell;

use serde_json::json;
use shared::accounts::app::shared_places;
use shared::types::{Num, PendingItem, SpawnedPolicy};

use super::*;
use crate::automation::triggers::seats::{SeatRoom, Seats};
use crate::i18n::st;
use crate::sessions::manager::Refused;

fn spawned(afterwards: SpawnedPolicy) -> Started {
    Started { spawned: true, spawned_by: Some("run1".to_owned()), afterwards: Some(afterwards), ..Started::default() }
}

fn too_many(server_max: f64) -> String {
    (st().sessions.too_many)(server_max)
}

async fn refused(server: &Server, options: Value) -> String {
    match server.manager.create(asked(options), Started::default()).await.expect_err("refused") {
        Refused::Said(message) => message,
        refused => panic!("{refused:?}"),
    }
}

/// refuses to run more live processes than the limit while they all work
#[tokio::test(start_paused = true)]
async fn refuses_more_than_the_limit_while_all_work() {
    local(async {
        let world = World::new();
        let server = world.server_with(2);
        server.init().await;
        server.create(json!({ "cwd": world.a(), "text": "one" })).await;
        server.create(json!({ "cwd": world.a(), "text": "two" })).await;
        assert_eq!(refused(&server, json!({ "cwd": world.a(), "text": "three" })).await, too_many(2.0));
        assert_eq!(server.manager.list().len(), 2);
        server.manager.shutdown().await;
    })
    .await;
}

/// at the limit, lets go the process of the session waiting the longest, and none at work
#[tokio::test(start_paused = true)]
async fn lets_go_the_session_waiting_the_longest() {
    local(async {
        let world = World::new();
        let server = world.server_with(2);
        server.deps.clock.set(Some(1_000.0));
        server.init().await;
        let first = server.create(json!({ "cwd": world.a(), "text": "one" })).await.id;
        let second = server.create(json!({ "cwd": world.a(), "text": "two" })).await.id;
        server.done(0, "");
        server.deps.clock.set(Some(2_000.0));
        server.done(1, "");
        server.create(json!({ "cwd": world.a(), "text": "three" })).await;
        assert!(!server.process(0).alive.get(), "waiting the longest: released");
        assert!(server.process(1).alive.get());
        assert_eq!(server.find(&first).state.as_str(), "wait");
        server.send(&second, "more");
        assert_eq!(refused(&server, json!({ "cwd": world.a(), "text": "four" })).await, too_many(2.0), "the other two work");
        server.manager.shutdown().await;
    })
    .await;
}

/// counts the places left for the waiting runs, letting go as many idle processes as they ask for
#[tokio::test(start_paused = true)]
async fn counts_the_places_left() {
    local(async {
        let world = World::new();
        let server = world.server_with(3);
        server.deps.clock.set(Some(1_000.0));
        server.init().await;
        for text in ["one", "two", "three"] {
            server.create(json!({ "cwd": world.a(), "text": text })).await;
        }
        assert_eq!(server.manager.room_for(1), 0, "all three at work: nothing to let go");
        server.done(0, "");
        server.deps.clock.set(Some(2_000.0));
        server.done(1, "");
        assert_eq!(server.manager.room_for(1), 1);
        assert_eq!(server.alive(), [false, true, true], "one asked for: only the longest waiting goes");
        assert_eq!(server.manager.room_for(2), 2);
        assert_eq!(server.alive(), [false, false, true], "the one at work stays");
        assert_eq!(server.manager.room_for(3), 2);
        server.manager.shutdown().await;
    })
    .await;
}

/// The list and the queue of the runs and pipeline agents, wired as the server does.
struct Shared {
    server: Rc<Server>,
    seats: Rc<Seats>,
    world: Rc<World>,
    started: Rc<Cell<u32>>,
    clock: Cell<f64>,
}

struct Room(Rc<Server>);

impl SeatRoom for Room {
    fn free(&self, wanted: usize) -> i64 {
        self.0.manager.shared_room_for(wanted as i64)
    }
    fn places(&self) -> usize {
        shared_places(self.0.deps.config.borrow().max_live as u32) as usize
    }
    fn timed_out(&self, _minutes: f64, _places: usize) -> String {
        "no place".to_owned()
    }
}

async fn sharing(max_live: u64) -> Shared {
    let world = Rc::new(World::new());
    let server = Rc::new(world.server_with(max_live));
    server.deps.clock.set(Some(1_000.0));
    server.init().await;
    let seats = Seats::new(Rc::new(Room(server.clone())), std::time::Duration::from_secs(60), None);
    Shared { server, seats, world, started: Rc::default(), clock: Cell::new(1_000.0) }
}

impl Shared {
    /// A run that waits for its place, then starts its session.
    fn run(&self) -> tokio::task::JoinHandle<()> {
        let (seats, server, started, cwd) = (self.seats.clone(), self.server.clone(), self.started.clone(), self.world.a());
        let asked = seats.take(|| (), None, "run");
        tokio::task::spawn_local(async move {
            let place = asked.await.expect("a place");
            server.create(json!({ "cwd": cwd, "text": "run" })).await;
            started.set(started.get() + 1);
            drop(place);
        })
    }

    async fn by_hand(&self) {
        self.server.create(json!({ "cwd": self.world.a(), "text": "by hand" })).await;
    }

    fn done(&self, index: usize) {
        self.clock.set(self.clock.get() + 1_000.0);
        self.server.deps.clock.set(Some(self.clock.get()));
        self.server.done(index, "");
    }

    fn running(&self) -> usize {
        self.server.alive().iter().filter(|alive| **alive).count()
    }

    fn max_live(&self, max_live: u64) {
        *self.server.deps.config.borrow_mut() = Rc::new(self.world.config(max_live));
    }
}

/// frees enough idle sessions at once for one opened by hand after the limit was lowered
#[tokio::test(start_paused = true)]
async fn frees_enough_idle_sessions_at_once() {
    local(async {
        let shared = sharing(12).await;
        for each in 0..6 {
            shared.by_hand().await;
            shared.done(each);
        }
        shared.max_live(3);
        shared.by_hand().await;
        assert_eq!(shared.running(), 3);
        shared.server.manager.shutdown().await;
    })
    .await;
}

/// keeps two places for the sessions opened by hand: a run waits, they still start
#[tokio::test(start_paused = true)]
async fn keeps_two_places_for_the_user() {
    local(async {
        let shared = sharing(5).await;
        for _ in 0..3 {
            shared.run().await.unwrap();
        }
        let waiting = shared.run();
        wait(1).await;
        assert_eq!(shared.seats.waiting(), 1);
        shared.by_hand().await;
        shared.by_hand().await;
        assert_eq!(shared.running(), 5);
        assert_eq!(shared.started.get(), 3, "the run still waits");
        shared.seats.stop();
        waiting.abort();
        shared.server.manager.shutdown().await;
    })
    .await;
}

/// hands the place over once the limit is raised, and stops nobody once it is lowered
#[tokio::test(start_paused = true)]
async fn hands_the_place_over_once_raised() {
    local(async {
        let shared = sharing(5).await;
        for _ in 0..3 {
            shared.run().await.unwrap();
        }
        let waiting = shared.run();
        wait(1).await;
        shared.seats.check();
        assert_eq!(shared.started.get(), 3);
        shared.max_live(6);
        shared.seats.check();
        waiting.await.unwrap();
        assert_eq!(shared.started.get(), 4);
        for _ in 0..2 {
            shared.max_live(8);
            shared.run().await.unwrap();
        }
        shared.max_live(3);
        let waiting = shared.run();
        wait(1).await;
        shared.seats.check();
        assert_eq!(shared.running(), 6, "none at work is stopped");
        assert_eq!(shared.seats.waiting(), 1);
        shared.seats.stop();
        waiting.abort();
        shared.server.manager.shutdown().await;
    })
    .await;
}

/// lets no idle session go for a run when that would not free it a place
#[tokio::test(start_paused = true)]
async fn lets_no_idle_session_go_for_nothing() {
    local(async {
        let shared = sharing(5).await;
        for _ in 0..3 {
            shared.run().await.unwrap();
        }
        shared.by_hand().await;
        shared.by_hand().await;
        shared.done(3);
        shared.done(4);
        assert_eq!(shared.server.manager.shared_room_for(1), -2);
        assert_eq!(shared.server.alive(), [true; 5]);
        shared.done(0);
        assert_eq!(shared.server.manager.shared_room_for(1), 1, "three idle ones gone: one place under the shared three");
        assert_eq!(shared.running(), 2);
        shared.seats.stop();
        shared.server.manager.shutdown().await;
    })
    .await;
}

/// gives the state of one session without copying them all
#[tokio::test(start_paused = true)]
async fn gives_the_state_of_one_session() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert_eq!(server.manager.state_of(&id), Some(server.find(&id).state));
        assert_eq!(server.manager.state_of("nobody"), None);
        server.manager.shutdown().await;
    })
    .await;
}

/// says which session a message would have to start: not one whose process is there, one the limit paused, nor one gone
#[tokio::test(start_paused = true)]
async fn says_which_session_a_message_would_start() {
    local(async {
        let world = World::new();
        world.stored(json!([{ "id": "paused-1", "name": "Iris", "cwd": world.a(), "state": "wait", "pausedUntil": 4_000_000_000_000_u64 }]));
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        assert!(!server.manager.sleeps(&id));
        server.process(0).exit(Some(0), None, "");
        assert!(server.manager.sleeps(&id));
        assert!(!server.manager.sleeps("nobody"));
        assert!(!server.manager.sleeps("paused-1"), "its message waits in its own queue");
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps what is sent to a held queue for the next start, without a process
#[tokio::test(start_paused = true)]
async fn keeps_what_is_sent_to_a_held_queue() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await.id;
        server.process(0).exit(Some(0), None, "");
        server.manager.hold_queue(&id);
        server.manager.hold_queue("nobody");
        server.send(&id, "not yet");
        assert_eq!(server.processes(), 1);
        server.manager.shutdown().await;
        let again = world.server();
        again.init().await;
        let queued: Vec<_> = again.find(&id).queued.unwrap_or_default().into_iter().map(|message| message.text).collect();
        assert_eq!(queued, ["not yet"]);
        again.manager.shutdown().await;
    })
    .await;
}

/// puts a session an automaton started to rest once its turn is done, frees its place, and wakes it on a message
#[tokio::test(start_paused = true)]
async fn rests_a_spawned_session_once_done() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let spawn = server.create_as(json!({ "cwd": world.a(), "text": "make the tasks" }), spawned(SpawnedPolicy::Hide)).await.id;
        let info = server.find(&spawn);
        assert_eq!((info.spawned_by.as_deref(), info.rest_when_done, info.hidden), (Some("run1"), true, true));
        let kept = server.create_as(json!({ "cwd": world.a(), "text": "side task" }), spawned(SpawnedPolicy::Keep)).await.id;
        server.done(0, "Tasks made.");
        server.done(1, "Tasks made.");
        wait(4_000).await;
        assert_eq!(server.find(&spawn).resting, None, "a moment first, for the bots to tell it finished");
        wait(1_100).await;
        assert_eq!(server.find(&spawn).resting, Some(true));
        assert!(!server.process(0).alive.get(), "its place is free");
        assert_eq!(*server.deps.rested.borrow(), std::slice::from_ref(&spawn));
        assert_ne!(server.find(&kept).resting, Some(true), "one kept stays as any session");
        server.manager.take_over(&spawn);
        let info = server.find(&spawn);
        assert_eq!((info.rest_when_done, info.hidden), (false, false), "written to from the page: shown, and followed");
        server.send(&spawn, "one more thing");
        assert_eq!(server.processes(), 3, "a message wakes it up");
        server.done(2, "Tasks made.");
        wait(5_100).await;
        assert_ne!(server.find(&spawn).resting, Some(true), "the user follows it now");
        server.manager.shutdown().await;
    })
    .await;
}

/// keeps a session that closes when done awake while a new turn came, or something is left for the user
#[tokio::test(start_paused = true)]
async fn keeps_awake_a_session_with_something_left() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create_as(json!({ "cwd": world.a(), "text": "go" }), spawned(SpawnedPolicy::Close)).await.id;
        server.done(0, "ok");
        let session = server.manager.session(&id).unwrap();
        session.set().info.pending = Some(vec![PendingItem { id: "p1".to_owned(), text: "A key to give".to_owned(), since: Num(1.0) }]);
        wait(5_100).await;
        assert_ne!(server.find(&id).resting, Some(true), "a pending line keeps it");
        session.set().info.pending = None;
        server.done(0, "ok");
        server.send(&id, "again");
        wait(5_100).await;
        assert_ne!(server.find(&id).resting, Some(true), "a turn since keeps it");
        server.manager.shutdown().await;
    })
    .await;
}

/// interrupt() reaches the process only while a turn is running
#[tokio::test(start_paused = true)]
async fn interrupts_only_a_turn_running() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.manager.interrupt(&id).unwrap();
        assert_eq!(server.processes(), 0);
        server.send(&id, "work");
        server.manager.interrupt(&id).unwrap();
        assert_eq!(server.process(0).interrupts.get(), 0, "still starting: nothing to interrupt yet");
        server.process(0).feed_part("simple-turn", 0, Some(3));
        server.manager.interrupt(&id).unwrap();
        assert_eq!(server.process(0).interrupts.get(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// refuses to create a session or start a process once shutdown has begun
#[tokio::test(start_paused = true)]
async fn refuses_once_shutdown_has_begun() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        let manager = server.manager.clone();
        let stopping = tokio::task::spawn_local(async move { manager.shutdown().await });
        tokio::task::yield_now().await;
        assert_eq!(refused(&server, json!({ "cwd": world.a(), "text": "late" })).await, st().sessions.stopping_no_create);
        let late = server.manager.send(&id, "late", Vec::new(), Vec::new(), false).expect_err("stopping");
        assert_eq!(late, st().sessions.stopping_no_start);
        stopping.await.unwrap();
        assert_eq!(server.processes(), 0);
    })
    .await;
}

/// shutdown stops every process; working sessions come back closed, waiting ones still waiting
#[tokio::test(start_paused = true)]
async fn shutdown_stops_every_process() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let working = server.create(json!({ "cwd": world.a(), "text": "long task" })).await.id;
        let waiting = server.create(json!({ "cwd": world.text("root/project-b"), "text": "quick" })).await.id;
        server.process(1).feed("simple-turn");
        server.manager.shutdown().await;
        assert!(server.alive().iter().all(|alive| !alive));
        let restarted = world.server();
        restarted.init().await;
        assert_eq!(restarted.find(&working).state.as_str(), "closed");
        assert_eq!(restarted.find(&waiting).state.as_str(), "wait");
        restarted.manager.shutdown().await;
    })
    .await;
}
