//! The old `machine-link.test.ts`, and what a slow link, a machine that answers nothing or an unlink do.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{ClientMessage, MachineState, ServerMessage};

use super::{Plain, StandIn, local, session, until};
use crate::base::json as js;
use crate::devices::push::Pipe;
use crate::i18n::st;
use crate::machines::link::{Dial, LinkOptions, MAX_SESSIONS, MachineLink, Machines, PairOptions, Timing};

/// a silent link is dead after 120 ms here, 20 s for real
const TIMING: Timing = Timing {
    ping: Duration::from_millis(30),
    dead: Duration::from_millis(120),
    min_retry: Duration::from_millis(5),
    max_retry: Duration::from_millis(40),
    stale: Duration::from_secs(300),
};

struct World {
    machine: StandIn,
    machines: Rc<Machines>,
    id: String,
    file: PathBuf,
    got: Rc<RefCell<Vec<Value>>>,
    states: Rc<RefCell<Vec<MachineState>>>,
    _folder: tempfile::TempDir,
}

async fn world() -> World {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("machines.json");
    let machine = StandIn::new().await;
    machine.add(session("s1", json!({})));
    let machines = Rc::new(Machines::new(file.clone()));
    let (offer, dial) = (machine.offer(), machine.dial());
    let on_code = |_: &str| drop(machine.approve(true));
    let paired = machines.pair(PairOptions { link: &offer, name: "laptop", on_code: &on_code, dial: &dial, poll: Duration::from_millis(5) }).await.unwrap();
    World { machine, machines, id: paired.id, file, got: Rc::default(), states: Rc::default(), _folder: folder }
}

impl World {
    fn link_with(&self, dial: Rc<dyn Dial>, timing: Timing) -> MachineLink {
        let (got, states) = (self.got.clone(), self.states.clone());
        MachineLink::new(LinkOptions {
            machines: self.machines.clone(),
            id: self.id.clone(),
            version: "2.6.2".into(),
            home: "/home/lina".into(),
            on_message: Box::new(move |message: ServerMessage| got.borrow_mut().push(js::parse(&js::stringify(&message)).unwrap())),
            on_state: Box::new(move |state| states.borrow_mut().push(state)),
            dial,
            timing,
        })
    }

    fn link(&self) -> MachineLink {
        self.link_with(Rc::new(self.machine.dial()), TIMING)
    }

    async fn connect(&self) -> MachineLink {
        let link = self.link();
        until("online", || link.state() == MachineState::Online).await;
        link
    }

    fn of(&self, kind: &str) -> Vec<Value> {
        self.got.borrow().iter().filter(|message| message["t"] == kind).cloned().collect()
    }

    /// the link again, on a new connection
    async fn back(&self, link: &MachineLink, connections: usize) {
        until("back online", || link.state() == MachineState::Online && self.machine.held.connections.get() > connections && self.of("machine").len() > 1).await;
    }

    fn own(&self, id: &str) -> String {
        format!("{}_{id}", self.id)
    }

    fn message(&self, value: Value) -> ClientMessage {
        serde_json::from_value(value).unwrap()
    }

    fn send(&self, link: &MachineLink, text: &str) -> bool {
        link.send(&self.message(json!({ "t": "send", "sessionId": self.own("s1"), "text": text })))
    }

    fn connections(&self) -> usize {
        self.machine.held.connections.get()
    }

    fn applied(&self) -> Vec<String> {
        self.machine.held.applied.borrow().clone()
    }

    fn arrived(&self, kind: &str) -> usize {
        self.machine.held.arrived.borrow().iter().filter(|message| message["t"] == kind).count()
    }

    fn close(&self) {
        self.machine.close();
    }
}

/// proves it is this computer, then tells the machine’s sessions under its ids
#[tokio::test]
async fn proves_it_is_this_computer_then_tells_the_sessions() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        assert_eq!(*world.states.borrow(), [MachineState::Online]);
        assert_eq!(link.version().as_deref(), Some("2.6.2"));
        assert!(link.seen_at().is_some());
        let snapshot = world.of("machine").remove(0);
        assert_eq!(snapshot["sessions"][0]["id"], world.own("s1").as_str());
        assert!(snapshot["hello"]["device"]["scope"]["messages"].as_array().unwrap().contains(&json!("send")));
        world.machine.emit("s1", "hello");
        until("an event", || !world.of("ev").is_empty()).await;
        let expected = json!({ "t": "ev", "sessionId": world.own("s1"), "seq": 1, "at": 1, "ev": { "k": "say", "who": "chef", "text": "hello" } });
        assert_eq!(world.got.borrow().last(), Some(&expected));
        world.close();
    })
    .await;
}

/// reads a hello that arrives in one piece with the answer that opens the socket
#[tokio::test]
async fn reads_a_hello_that_arrives_with_the_answer() {
    local(async {
        let world = world().await;
        world.machine.lump(15);
        let _link = world.connect().await;
        assert_eq!(world.of("machine").len(), 1);
        world.close();
    })
    .await;
}

/// cut while 200 events are written, then back: the log after the last seen gives each once
#[tokio::test]
async fn cut_while_events_are_written_gives_each_once() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        let seen = || {
            let mut seen: Vec<u64> = Vec::new();
            for message in world.got.borrow().iter() {
                let events = match message["t"].as_str() {
                    Some("ev") => vec![message.clone()],
                    Some("log") => message["events"].as_array().unwrap().clone(),
                    _ => continue,
                };
                for event in events {
                    let seq = event["seq"].as_u64().unwrap();
                    if !seen.contains(&seq) {
                        seen.push(seq);
                    }
                }
            }
            seen.sort_unstable();
            seen
        };
        for index in 0..100 {
            world.machine.emit("s1", &format!("event {index}"));
        }
        until("100 events", || world.of("ev").len() == 100).await;
        let before = world.connections();
        world.machine.cut();
        until("offline", || link.state() == MachineState::Offline).await;
        for index in 100..200 {
            world.machine.emit("s1", &format!("event {index}"));
        }
        world.back(&link, before).await;
        assert!(link.send(&world.message(json!({ "t": "log", "sessionId": world.own("s1"), "after": seen().last() }))));
        until("the log", || !world.of("log").is_empty()).await;
        assert_eq!(seen(), (1..=200).collect::<Vec<_>>());
        world.close();
    })
    .await;
}

/// a message a silent link swallowed arrives once, in order, before anything newer
#[tokio::test]
async fn a_message_a_silent_link_swallowed_arrives_once_in_order() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        let before = world.connections();
        world.machine.swallow(true, true);
        assert!(world.send(&link, "first"));
        assert!(world.send(&link, "second"));
        until("found dead", || link.state() == MachineState::Offline).await;
        world.machine.swallow(false, false);
        world.back(&link, before).await;
        assert!(world.send(&link, "third"));
        until("three", || world.applied().len() == 3).await;
        assert_eq!(world.applied(), ["first", "second", "third"]);
        world.close();
    })
    .await;
}

/// a message the machine got but never said so is not applied twice
#[tokio::test]
async fn a_message_got_but_never_said_so_is_not_applied_twice() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        let before = world.connections();
        world.machine.swallow(false, true);
        world.send(&link, "once");
        until("applied", || world.applied().len() == 1).await;
        until("found dead", || link.state() == MachineState::Offline).await;
        world.machine.swallow(false, false);
        world.back(&link, before).await;
        until("sent again", || world.arrived("send") == 2).await;
        world.send(&link, "after");
        until("after", || world.applied().len() == 2).await;
        assert_eq!(world.applied(), ["once", "after"]);
        world.close();
    })
    .await;
}

/// once taken, a message is not sent again
#[tokio::test]
async fn once_taken_a_message_is_not_sent_again() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.send(&link, "taken");
        until("applied", || world.applied().len() == 1).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let before = world.connections();
        world.machine.cut();
        world.back(&link, before).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(world.arrived("send"), 1);
        world.close();
    })
    .await;
}

/// gives a mid to what acts, none to reads nor to keystrokes, which are never sent again
#[tokio::test]
async fn gives_a_mid_to_what_acts_only() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        link.send(&world.message(json!({ "t": "log", "sessionId": world.own("s1"), "after": 0 })));
        link.send(&world.message(json!({ "t": "terminalInput", "terminalId": world.own("t1"), "data": "ls" })));
        link.send(&world.message(json!({ "t": "interrupt", "sessionId": world.own("s1") })));
        until("three", || world.machine.held.arrived.borrow().len() == 3).await;
        for read in [
            json!({ "t": "previewRewind", "sessionId": world.own("s1"), "before": 1 }),
            json!({ "t": "git", "sessionId": world.own("s1") }),
            json!({ "t": "gitFiles", "sessionId": world.own("s1"), "root": "/w", "range": { "kind": "branch" } }),
            json!({ "t": "pr", "sessionId": world.own("s1"), "url": "https://github.com/a/b/pull/1" }),
            json!({ "t": "prFiles", "sessionId": world.own("s1"), "url": "https://github.com/a/b/pull/1" }),
        ] {
            assert!(link.send(&world.message(read)));
        }
        until("the reads", || world.machine.held.arrived.borrow().len() == 8).await;
        assert!(world.machine.held.arrived.borrow().iter().skip(3).all(|each| each["mid"].is_null()));
        world.machine.held.arrived.borrow_mut().truncate(3);
        let arrived: Vec<(String, bool)> = world.machine.held.arrived.borrow().iter().map(|each| (each["t"].as_str().unwrap().to_owned(), each["mid"].is_string())).collect();
        assert_eq!(arrived, [("log".to_owned(), false), ("terminalInput".to_owned(), false), ("interrupt".to_owned(), true)]);
        world.close();
    })
    .await;
}

fn lost(world: &World, reference: Option<&str>, typed: &str) -> Value {
    let mut toast = json!({ "t": "toast", "kind": "error", "text": (st().machines.not_arrived)("box"), "machine": world.id });
    if let Some(reference) = reference {
        toast["ref"] = reference.into();
    }
    toast["back"] = json!([{ "sessionId": world.own("s1"), "text": typed }]);
    toast
}

/// the machine restarted meanwhile: nothing is sent again, and it is said
#[tokio::test]
async fn the_machine_restarted_meanwhile_and_it_is_said() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.machine.swallow(true, true);
        world.send(&link, "lost");
        let before = world.connections();
        world.machine.restart();
        world.machine.swallow(false, false);
        world.back(&link, before).await;
        until("said", || !world.of("toast").is_empty()).await;
        world.send(&link, "next");
        until("next", || world.applied().len() == 1).await;
        assert_eq!(world.applied(), ["next"]);
        assert_eq!(world.of("toast"), [lost(&world, None, "lost")]);
        world.close();
    })
    .await;
}

/// a session asked for and lost with the run of the machine is named, for the page that waits for it
#[tokio::test]
async fn a_session_asked_for_and_lost_is_named() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.machine.swallow(true, true);
        link.send(&world.message(json!({ "t": "create", "options": { "cwd": "/home/lina/work", "ref": "asked-1" } })));
        world.send(&link, "lost too");
        let before = world.connections();
        world.machine.restart();
        world.machine.swallow(false, false);
        world.back(&link, before).await;
        until("said", || !world.of("toast").is_empty()).await;
        assert_eq!(world.of("toast"), [lost(&world, Some("asked-1"), "lost too")]);
        world.close();
    })
    .await;
}

/// back too long after, does not act on what was asked before, and says so
#[tokio::test]
async fn back_too_long_after_does_not_act_on_what_was_asked_before() {
    local(async {
        let world = world().await;
        let link = world.link_with(Rc::new(world.machine.dial()), Timing { stale: Duration::from_millis(1), ..TIMING });
        until("online", || link.state() == MachineState::Online).await;
        let before = world.connections();
        world.machine.swallow(true, true);
        assert!(world.send(&link, "of last night"));
        until("found dead", || link.state() == MachineState::Offline).await;
        world.machine.swallow(false, false);
        world.back(&link, before).await;
        until("said", || !world.of("toast").is_empty()).await;
        assert!(world.send(&link, "of this morning"));
        until("applied", || !world.applied().is_empty()).await;
        assert_eq!(world.applied(), ["of this morning"]);
        assert_eq!(world.of("toast"), [lost(&world, None, "of last night")]);
        world.close();
    })
    .await;
}

/// hears of a bounded number of sessions, those known still kept up to date
#[tokio::test]
async fn hears_of_a_bounded_number_of_sessions() {
    local(async {
        let world = world().await;
        let patient = Timing { ping: Duration::from_secs(1), dead: Duration::from_secs(30), ..TIMING };
        let link = world.link_with(Rc::new(world.machine.dial()), patient);
        until("online", || link.state() == MachineState::Online).await;
        let last_title = || world.got.borrow().iter().rev().find(|message| message["t"] == "session").map(|message| message["session"]["title"].clone());
        for from in (0..MAX_SESSIONS + 50).step_by(150) {
            for index in from..from + 150 {
                world.machine.raw(&json!({ "t": "session", "session": session(&format!("n{index}"), json!({})) }).to_string());
            }
            let title = format!("after {from}");
            world.machine.raw(&json!({ "t": "session", "session": session("s1", json!({ "title": title })) }).to_string());
            until("the batch", || last_title() == Some(json!(title))).await;
        }
        let ids: std::collections::HashSet<String> = world.of("session").iter().map(|message| message["session"]["id"].as_str().unwrap().to_owned()).collect();
        // s1 was in the snapshot
        assert_eq!(ids.len(), MAX_SESSIONS);
        world.close();
    })
    .await;
}

/// while the machine is away, takes nothing: the page keeps the text
#[tokio::test]
async fn while_the_machine_is_away_takes_nothing() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.close();
        until("offline", || link.state() == MachineState::Offline).await;
        assert!(!world.send(&link, "kept by the page"));
    })
    .await;
}

/// takes nothing for another machine or out of a computer’s scope
#[tokio::test]
async fn takes_nothing_for_another_machine_or_out_of_scope() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        assert!(!link.send(&world.message(json!({ "t": "send", "sessionId": "s1", "text": "a laptop session" }))));
        assert!(!link.send(&world.message(json!({ "t": "preferences", "preferences": {} }))));
        world.close();
    })
    .await;
}

/// revoked: says so, deletes the key and stops trying
#[tokio::test]
async fn revoked_says_so_deletes_the_key_and_stops() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.machine.devices.revoke_all().1.unwrap();
        world.machine.cut();
        until("revoked", || link.state() == MachineState::Revoked).await;
        let stored = fs::read_to_string(&world.file).unwrap();
        assert!(!stored.contains("cookie") && !stored.contains("\"d\""), "{stored}");
        let before = world.connections();
        tokio::time::sleep(Duration::from_millis(100)).await;
        link.retry();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(world.connections(), before);
        assert!(!world.send(&link, "x"));
        world.close();
    })
    .await;
}

/// says which side is behind when the machine does not speak its language, and shows none of its sessions
#[tokio::test]
async fn says_which_side_is_behind() {
    local(async {
        let world = world().await;
        let mut link = None;
        for (version, expected) in [("2.5.0", MachineState::Older), ("2.10.0", MachineState::Newer)] {
            world.machine.speaks(version, &["protocol-1"]);
            drop(link.take());
            let tried = world.link();
            until(expected.as_str(), || tried.state() == expected).await;
            assert_eq!(tried.version().as_deref(), Some(version));
            assert!(!world.send(&tried, "x"));
            link = Some(tried);
        }
        assert_eq!(*world.got.borrow(), Vec::<Value>::new());
        world.machine.speaks("2.10.0", &["protocol-1", "computer-1"]);
        until("updated, then online", || link.as_ref().unwrap().state() == MachineState::Online).await;
        world.close();
    })
    .await;
}

#[tokio::test]
async fn takes_one_hello_for_each_connection() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        let hello = json!({
            "t": "hello", "sessions": [], "models": [], "commands": [], "folderCommands": {}, "browsers": {}, "device": { "scope": { "messages": [], "preferences": [] } },
            "boot": "another", "version": "2.6.2", "capabilities": ["protocol-1", "computer-1"]
        });
        world.machine.raw(&hello.to_string());
        let mut behind = hello;
        behind["capabilities"] = json!([]);
        world.machine.raw(&behind.to_string());
        world.machine.raw(r#"{"t":"toast","kind":"info","text":"last"}"#);
        until("the last", || !world.of("toast").is_empty()).await;
        assert_eq!(world.of("machine").len(), 1);
        assert_eq!(*world.states.borrow(), [MachineState::Online]);
        assert_eq!(link.state(), MachineState::Online);
        world.close();
    })
    .await;
}

/// a hostile machine changes nothing of this computer and throws nothing
#[tokio::test]
async fn a_hostile_machine_changes_nothing() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        world.machine.raw(&json!({ "t": "session", "session": session("a-laptop-session", json!({})) }).to_string());
        world.machine.raw(&json!({ "t": "devices", "state": {} }).to_string());
        let mut nameless = session("s1", json!({}));
        nameless.as_object_mut().unwrap().remove("id");
        world.machine.raw(&json!({ "t": "session", "session": nameless }).to_string());
        world.machine.raw(&json!({ "t": "hello", "sessions": [] }).to_string());
        world.machine.raw("not json");
        world.machine.raw("null");
        world.machine.raw(r#"{"t":"toast","kind":"info","text":"last"}"#);
        until("the last", || !world.of("toast").is_empty()).await;
        let after: Vec<String> = world.got.borrow()[1..].iter().map(|message| message["session"]["id"].as_str().or(message["t"].as_str()).unwrap().to_owned()).collect();
        assert_eq!(after, [world.own("a-laptop-session"), "toast".to_owned()]);
        let before = world.connections();
        world.machine.raw(&json!({ "t": "toast", "kind": "info", "text": "x".repeat(40_000_000) }).to_string());
        world.back(&link, before).await;
        assert_eq!(world.of("toast").len(), 1);
        world.close();
    })
    .await;
}

/// backs off while nothing answers, tries at once when asked, and stops once closed
#[tokio::test]
async fn backs_off_tries_at_once_and_stops_once_closed() {
    local(async {
        let world = world().await;
        let dial = world.machine.dial();
        let dialled = dial.dialled.clone();
        let slow = Timing { min_retry: Duration::from_secs(10), max_retry: Duration::from_secs(10), ..TIMING };
        let link = world.link_with(Rc::new(dial), slow);
        until("online", || link.state() == MachineState::Online).await;
        world.machine.cut();
        until("offline", || link.state() == MachineState::Offline).await;
        let waiting = dialled.get();
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(dialled.get(), waiting, "it backs off");
        link.retry();
        until("retried at once", || link.state() == MachineState::Online).await;
        assert!(dialled.get() > waiting);
        link.close();
        let closed_at = dialled.get();
        world.machine.cut();
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(dialled.get(), closed_at);
        assert!(!world.send(&link, "x"));
        world.close();
    })
    .await;
}

#[tokio::test]
async fn a_long_message_on_a_slow_link_is_no_silence() {
    local(async {
        let world = world().await;
        let _link = world.connect().await;
        let before = world.connections();
        // 30 pieces, 20 ms apart: much longer than the link may stay silent
        world.machine.trickle(1000, 20);
        world.machine.raw(&json!({ "t": "toast", "kind": "info", "text": "x".repeat(30_000) }).to_string());
        until("the long one", || !world.of("toast").is_empty()).await;
        assert_eq!(world.connections(), before);
        world.close();
    })
    .await;
}

/// Answers the challenge's connection, then nothing: every other dial never ends.
struct Stuck {
    then: Plain,
    dialled: Rc<Cell<usize>>,
}

impl Dial for Stuck {
    fn dial(&self, hostname: &str) -> LocalBoxFuture<'static, io::Result<Pipe>> {
        self.dialled.set(self.dialled.get() + 1);
        if self.dialled.get() % 2 == 1 { self.then.dial(hostname) } else { Box::pin(std::future::pending()) }
    }
}

#[tokio::test]
async fn a_socket_that_never_opens_is_given_up_and_tried_again() {
    local(async {
        let world = world().await;
        let dialled = Rc::new(Cell::new(0));
        let link = world.link_with(Rc::new(Stuck { then: world.machine.dial(), dialled: dialled.clone() }), TIMING);
        until("tried again", || dialled.get() >= 4).await;
        assert_eq!(link.state(), MachineState::Offline);
        link.close();
        let closed_at = dialled.get();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(dialled.get(), closed_at);
        world.close();
    })
    .await;
}

#[tokio::test]
async fn takes_no_more_than_the_machine_takes() {
    local(async {
        let world = world().await;
        let patient = Timing { dead: Duration::from_secs(5), ..TIMING };
        let link = world.link_with(Rc::new(world.machine.dial()), patient);
        until("online", || link.state() == MachineState::Online).await;
        world.machine.swallow(true, false);
        for index in 0..500 {
            assert!(world.send(&link, &index.to_string()), "{index}");
        }
        assert!(!world.send(&link, "one too many"));
        // a read is not kept, so still goes
        assert!(link.send(&world.message(json!({ "t": "log", "sessionId": world.own("s1"), "after": 0 }))));
        world.close();
    })
    .await;
}

#[tokio::test]
async fn unlinking_tells_the_machine_before_it_closes() {
    local(async {
        let world = world().await;
        let link = world.connect().await;
        link.unlink();
        drop(link);
        until("forgotten there", || world.machine.devices.list().is_empty()).await;
        let before = world.connections();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(world.connections(), before);
        world.close();
    })
    .await;
}

#[tokio::test]
async fn a_dropped_link_stops() {
    local(async {
        let world = world().await;
        let dial = world.machine.dial();
        let dialled = dial.dialled.clone();
        let link = world.link_with(Rc::new(dial), TIMING);
        until("online", || link.state() == MachineState::Online).await;
        drop(link);
        let dropped_at = dialled.get();
        world.machine.cut();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(dialled.get(), dropped_at);
        world.close();
    })
    .await;
}
