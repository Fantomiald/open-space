//! The old `machine-relays.test.ts`, and what a pairing cut short or a closed page leaves.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use shared::types::{ClientMessage, MachineState, ServerMessage, SessionOptions};

use super::{POLL, TIMING, World, online, pause, state};
use crate::base::json as js;
use crate::i18n::st;
use crate::machines::link::Timing;
use crate::machines::link::tests::{StandIn, local, session, until};
use crate::machines::relays::{MachineRelays, PageRelay};

/// A page of this computer, with what it was sent.
struct Page {
    got: Rc<RefCell<Vec<Value>>>,
    relay: PageRelay,
}

impl Page {
    fn new(relays: &MachineRelays) -> Self {
        let got: Rc<RefCell<Vec<Value>>> = Rc::default();
        let kept = got.clone();
        let relay = relays.page(move |message: ServerMessage| kept.borrow_mut().push(js::parse(&js::stringify(&message)).unwrap()));
        Self { got, relay }
    }

    fn of(&self, kind: &str) -> Vec<Value> {
        self.got.borrow().iter().filter(|message| message["t"] == kind).cloned().collect()
    }

    fn toasts(&self) -> Vec<String> {
        self.of("toast").iter().map(|toast| toast["text"].as_str().unwrap().to_owned()).collect()
    }

    fn route(&self, message: Value) -> bool {
        self.relay.route(&parsed(message), false)
    }

    fn route_phone(&self, message: Value) -> bool {
        self.relay.route(&parsed(message), true)
    }
}

fn parsed(message: Value) -> ClientMessage {
    serde_json::from_value(message).expect("a message of a page")
}

async fn world() -> World {
    let machine = StandIn::new().await;
    machine.add(session("s1", json!({})));
    World::new(machine).await
}

/// Once each page's own link to the machine said what it has.
async fn linked(pages: &[&Page]) {
    until("the machine told to each page", || pages.iter().all(|page| !page.of("machine").is_empty())).await;
}

fn linking(relays: &MachineRelays) -> Value {
    js::parse(&js::stringify(&relays.message())).unwrap()["linking"].clone()
}

fn arrived(world: &World, kind: &str) -> Vec<Value> {
    world.machine.held.arrived.borrow().iter().filter(|message| message["t"] == kind).cloned().collect()
}

fn ids(relays: &MachineRelays) -> Vec<String> {
    relays.list()[0].sessions.iter().map(|session| session.id.clone()).collect()
}

/// The options of the session an agent asked the machine for, once they arrived.
async fn asked(world: &World) -> Value {
    until("create", || !arrived(world, "create").is_empty()).await;
    arrived(world, "create")[0]["options"].clone()
}

fn go() -> SessionOptions {
    serde_json::from_value(json!({ "cwd": "/srv/app", "text": "Go" })).unwrap()
}

/// a session an agent of this computer starts on a machine is told once the machine says it started, among the others
#[tokio::test]
async fn a_session_an_agent_starts_on_a_machine_is_told_once_it_started() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let started = relays.start(&world.id, go(), Duration::from_secs(5));
        let machine = async {
            let options = asked(&world).await;
            assert_eq!(options["text"], "Go");
            for info in [session("other", json!({})), session("mine", json!({ "ref": options["ref"] }))] {
                world.machine.raw(&json!({ "t": "session", "session": info }).to_string());
            }
        };
        let (started, ()) = tokio::join!(started, machine);
        assert_eq!(started.unwrap().id, world.own("mine"));
    })
    .await;
}

/// gives back why the machine refused it, a folder not approved there included
#[tokio::test]
async fn gives_back_why_the_machine_refused_a_session() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let refused = relays.start(&world.id, go(), Duration::from_secs(5));
        let machine = async {
            let options = asked(&world).await;
            world.machine.raw(&json!({ "t": "toast", "kind": "error", "text": "Not in there", "ref": options["ref"] }).to_string());
        };
        let (refused, ()) = tokio::join!(refused, machine);
        assert_eq!(refused.unwrap_err(), "Not in there");
        let trust = relays.start(&world.id, go(), Duration::from_secs(5));
        let machine = async {
            until("create", || arrived(&world, "create").len() == 2).await;
            let code = json!({ "hooks": [], "mcpServers": [], "settings": [], "instructions": true });
            world.machine.raw(&json!({ "t": "trustNeeded", "cwd": "/srv/app", "code": code }).to_string());
        };
        let (trust, ()) = tokio::join!(trust, machine);
        assert_eq!(trust.unwrap_err(), (st().machines.trust_there)("/srv/app"));
    })
    .await;
}

/// says why no session started: no answer, or a machine that is not there
#[tokio::test]
async fn says_why_no_session_started_on_a_machine() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        assert_eq!(relays.start(&world.id, go(), Duration::from_millis(20)).await.unwrap_err(), (st().machines.start_unknown)("box"));
        assert_eq!(relays.start("gone", go(), Duration::from_secs(5)).await.unwrap_err(), (st().machines.offline)(""));
        world.machine.close();
        until("offline", || state(&relays) == Some(MachineState::Offline)).await;
        assert_eq!(relays.start(&world.id, go(), Duration::from_secs(5)).await.unwrap_err(), (st().machines.offline)("box"));
    })
    .await;
}

/// tells a page that its own link dropped, and gives back what was typed and could not leave
#[tokio::test]
async fn tells_a_page_its_link_dropped_and_gives_back_what_was_typed() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        world.machine.close();
        until("the cut told to the page", || !one.of("machineCut").is_empty()).await;
        assert_eq!(one.of("machineCut")[0]["id"], world.id.as_str());
        assert!(one.route(json!({ "t": "send", "sessionId": world.own("s1"), "text": "kept" })));
        assert!(one.route(json!({ "t": "aside", "sessionId": world.own("s1"), "question": "why?" })));
        let back: Vec<Value> = one.of("toast").iter().map(|toast| toast["back"].clone()).collect();
        let typed = |text: &str| json!([{ "sessionId": world.own("s1"), "text": text }]);
        assert_eq!(back, [typed("kept"), typed("/btw why?")]);
    })
    .await;
}

/// a page closed right after a message on a link that no longer answers does not lose it, nor sends it twice
#[tokio::test]
async fn a_page_closed_on_a_silent_link_loses_nothing() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        online(&relays).await;
        world.machine.swallow(true, true);
        assert!(one.route(json!({ "t": "send", "sessionId": world.own("s1"), "text": "as the page closes" })));
        drop(one);
        until("offline", || state(&relays) == Some(MachineState::Offline)).await;
        world.machine.swallow(false, false);
        online(&relays).await;
        until("applied", || !world.machine.held.applied.borrow().is_empty()).await;
        pause(50).await;
        assert_eq!(*world.machine.held.applied.borrow(), ["as the page closes"]);
    })
    .await;
}

/// gives each page its own link: the events go to both, a terminal to the page that shows it
#[tokio::test]
async fn gives_each_page_its_own_link() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let (one, two) = (Page::new(&relays), Page::new(&relays));
        linked(&[&one, &two]).await;
        assert_eq!(one.of("machine")[0]["sessions"][0]["id"], world.own("s1").as_str());
        world.machine.emit("s1", "hi");
        until("the event", || !one.of("ev").is_empty() && !two.of("ev").is_empty()).await;
        assert_eq!(one.of("ev")[0]["sessionId"], world.own("s1").as_str());
        assert!(one.route(json!({ "t": "terminalAttach", "terminalId": world.own("t1") })));
        until("attached", || !arrived(&world, "terminalAttach").is_empty()).await;
        pause(20).await;
        world.machine.print("t1", "secret of page one");
        until("the output", || !one.of("terminalOutput").is_empty()).await;
        assert_eq!(one.of("terminalOutput")[0]["terminalId"], world.own("t1").as_str());
        pause(20).await;
        assert_eq!(two.of("terminalOutput").len(), 0);
    })
    .await;
}

/// passes on what names the machine, under its own ids, and leaves the rest to this computer
#[tokio::test]
async fn passes_on_what_names_the_machine() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        assert!(one.route(json!({ "t": "send", "sessionId": world.own("s1"), "text": "over there" })));
        until("applied", || world.machine.held.applied.borrow().iter().any(|text| text == "over there")).await;
        assert!(one.route(json!({ "t": "directories", "machine": world.id })));
        until("asked", || !arrived(&world, "directories").is_empty()).await;
        assert!(!one.route(json!({ "t": "send", "sessionId": "9b2c4e1a-0000-4000-8000-000000000000", "text": "here" })));
        assert!(!one.route(json!({ "t": "directories" })));
        assert_eq!(one.toasts(), Vec::<String>::new());
    })
    .await;
}

/// never leaves to this computer what names a machine: not linked, or not done there
#[tokio::test]
async fn never_leaves_to_this_computer_what_names_a_machine() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        let before = world.machine.held.arrived.borrow().len();
        assert!(one.route(json!({ "t": "openTerminal", "sessionId": world.own("s1") })));
        assert!(one.route(json!({ "t": "send", "sessionId": "abcdefgh_s1", "text": "nowhere" })));
        assert_eq!(one.toasts(), [(st().machines.not_there)("box"), st().machines.gone.to_owned()]);
        pause(20).await;
        assert_eq!(world.machine.held.arrived.borrow().len(), before);
    })
    .await;
}

/// says the machine is away, without a word for what the page sends on its own
#[tokio::test]
async fn says_the_machine_is_away() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        world.machine.close();
        until("offline", || state(&relays) == Some(MachineState::Offline)).await;
        // until the page's own link saw it too
        let lost = json!({ "t": "send", "sessionId": world.own("s1"), "text": "lost?" });
        until("refused", || {
            assert!(one.route(lost.clone()));
            !one.toasts().is_empty()
        })
        .await;
        for quiet in [
            json!({ "t": "seen", "sessionId": world.own("s1"), "seq": 1 }),
            json!({ "t": "log", "sessionId": world.own("s1"), "after": 0 }),
            json!({ "t": "terminalDetach", "terminalId": world.own("t1") }),
        ] {
            assert!(one.route(quiet));
        }
        assert!(one.route(json!({ "t": "terminalOpen", "sessionId": world.own("s1"), "requestId": "r1", "cols": 80, "rows": 24 })));
        assert_eq!(one.toasts(), [(st().machines.offline)("box")]);
        assert_eq!(one.of("terminalOpened"), [json!({ "t": "terminalOpened", "requestId": "r1", "error": (st().machines.offline)("box"), "machine": world.id })]);
        assert_eq!(ids(&relays), [world.own("s1")], "the last sessions known stay");
    })
    .await;
}

/// names the session asked for on what refuses it
#[tokio::test]
async fn names_the_session_asked_for_on_what_refuses_it() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let one = Page::new(&relays);
        linked(&[&one]).await;
        one.route(json!({ "t": "create", "options": { "cwd": "/home/lina/work", "ref": "asked-1" }, "machine": "abcdefgh" }));
        world.machine.close();
        until("offline", || state(&relays) == Some(MachineState::Offline)).await;
        let asked = json!({ "t": "create", "options": { "cwd": "/home/lina/work", "ref": "asked-2" }, "machine": world.id });
        until("refused", || {
            one.route(asked.clone());
            one.of("toast").len() > 1
        })
        .await;
        assert_eq!(
            one.of("toast")[..2],
            [
                json!({ "t": "toast", "kind": "error", "text": st().machines.gone, "ref": "asked-1" }),
                json!({ "t": "toast", "kind": "error", "text": (st().machines.offline)("box"), "ref": "asked-2" }),
            ]
        );
    })
    .await;
}

/// holds a phone to what it may start before the machine’s own limits
#[tokio::test]
async fn holds_a_phone_to_what_it_may_start() {
    local(async {
        let world = world().await;
        let relays = world.open();
        let phone = Page::new(&relays);
        linked(&[&phone]).await;
        online(&relays).await;
        assert!(phone.route_phone(json!({ "t": "create", "options": { "cwd": "/home/lina/work", "provider": "codex" }, "machine": world.id })));
        until("created", || !arrived(&world, "create").is_empty()).await;
        assert_eq!(arrived(&world, "create")[0]["options"]["provider"], "claude");
        phone.route_phone(json!({ "t": "create", "options": { "cwd": "/home/lina/work", "account": "paid" }, "machine": world.id }));
        phone.route_phone(json!({ "t": "switchProvider", "sessionId": world.own("s1"), "to": "codex" }));
        assert_eq!(phone.toasts(), [st().devices.forbidden, st().devices.forbidden]);
        pause(20).await;
        assert_eq!(arrived(&world, "create").len() + arrived(&world, "switchProvider").len(), 1);
    })
    .await;
}

/// keeps the sessions of the machine as they change
#[tokio::test]
async fn keeps_the_sessions_of_the_machine_as_they_change() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        world.machine.raw(&json!({ "t": "session", "session": session("s2", json!({})) }).to_string());
        until("two", || relays.list()[0].sessions.len() == 2).await;
        world.machine.raw(&json!({ "t": "forgotten", "sessionId": "s1" }).to_string());
        until("one", || relays.list()[0].sessions.len() == 1).await;
        assert_eq!(ids(&relays), [world.own("s2")]);
    })
    .await;
}

/// closes a page’s link with it
#[tokio::test]
async fn closes_a_pages_link_with_it() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let one = Page::new(&relays);
        linked(&[&one]).await;
        let connections = world.machine.held.connections.get();
        drop(one.relay);
        world.machine.cut();
        until("the standing link back", || world.machine.held.connections.get() == connections + 1 && state(&relays) == Some(MachineState::Online)).await;
        pause(60).await;
        assert_eq!(world.machine.held.connections.get(), connections + 1);
    })
    .await;
}

/// renames one, and says so
#[tokio::test]
async fn renames_one_and_says_so() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let before = world.changes.get();
        relays.rename(&world.id, "Office").unwrap();
        assert_eq!(relays.list()[0].info.name, "Office");
        assert_eq!(world.changes.get(), before + 1);
    })
    .await;
}

/// tries again at once when asked
#[tokio::test]
async fn tries_again_at_once_when_asked() {
    local(async {
        let world = world().await;
        let minute = std::time::Duration::from_secs(60);
        let relays = MachineRelays::new(world.options(Timing { min_retry: minute, max_retry: minute, ..TIMING }));
        online(&relays).await;
        world.machine.cut();
        until("offline", || state(&relays) == Some(MachineState::Offline)).await;
        relays.retry(&world.id);
        online(&relays).await;
    })
    .await;
}

/// removes one: it forgets this computer, and every link to it closes
#[tokio::test]
async fn removes_one() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let one = Page::new(&relays);
        linked(&[&one]).await;
        relays.remove(&world.id).unwrap();
        assert!(relays.list().is_empty());
        until("unlinked there", || world.machine.devices.list().is_empty()).await;
        let connections = world.machine.held.connections.get();
        pause(80).await;
        assert_eq!(world.machine.held.connections.get(), connections);
        assert!(one.route(json!({ "t": "send", "sessionId": world.own("s1"), "text": "gone" })));
        assert_eq!(one.toasts(), [st().machines.gone]);
    })
    .await;
}

/// links one: the digits to compare, then the machine, on the pages already open
#[tokio::test]
async fn links_one() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        relays.remove(&world.id).unwrap();
        until("unlinked there", || world.machine.devices.list().is_empty()).await;
        let one = Page::new(&relays);
        let done = tokio::task::spawn_local(relays.link(&world.machine.offer()));
        until("the digits", || linking(&relays)["code"].is_string()).await;
        let code = linking(&relays)["code"].as_str().unwrap().to_owned();
        assert!(code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()));
        world.machine.approve(true);
        done.await.unwrap();
        assert_eq!(linking(&relays), Value::Null);
        linked(&[&one]).await;
        assert_eq!(relays.list().len(), 1);
    })
    .await;
}

/// says why a link was not made, and nothing once given up
#[tokio::test]
async fn says_why_a_link_was_not_made() {
    local(async {
        let world = world().await;
        let relays = world.open();
        relays.remove(&world.id).unwrap();
        relays.link("https://example.com").await;
        assert_eq!(linking(&relays), json!({ "error": st().machines.address }));
        let done = relays.link(&world.machine.offer());
        relays.cancel();
        done.await;
        assert_eq!(linking(&relays), Value::Null);
        assert!(relays.list().is_empty());
    })
    .await;
}

// Beyond the old tests.

/// a pairing given up while the machine waits for its user, or replaced by another, says and links nothing more
#[tokio::test]
async fn a_pairing_given_up_says_nothing_more() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        relays.remove(&world.id).unwrap();
        until("unlinked there", || world.machine.devices.list().is_empty()).await;
        let first = relays.link(&world.machine.offer());
        until("the digits", || linking(&relays)["code"].is_string()).await;
        relays.cancel();
        first.await;
        let changes = world.changes.get();
        world.machine.approve(true);
        pause(POLL.as_millis() as u64 * 6).await;
        assert_eq!((world.changes.get(), linking(&relays), relays.list().len()), (changes, Value::Null, 0));
        let replaced = relays.link(&world.machine.offer());
        relays.link("https://example.com").await;
        replaced.await;
        pause(POLL.as_millis() as u64 * 6).await;
        assert_eq!(linking(&relays), json!({ "error": st().machines.address }));
    })
    .await;
}

/// closing the server's relays ends every link, the pages' too
#[tokio::test]
async fn closing_ends_every_link() {
    local(async {
        let world = world().await;
        let relays = world.open();
        online(&relays).await;
        let one = Page::new(&relays);
        linked(&[&one]).await;
        relays.close();
        let connections = world.machine.held.connections.get();
        world.machine.cut();
        pause(80).await;
        assert_eq!(world.machine.held.connections.get(), connections);
        assert!(relays.list()[0].sessions.is_empty());
    })
    .await;
}

/// a session the machine names twice is kept once, as it said it last
#[tokio::test]
async fn a_session_named_twice_is_kept_once() {
    local(async {
        let machine = StandIn::new().await;
        machine.add(session("s1", json!({ "title": "first" })));
        machine.add(session("s1", json!({ "title": "last" })));
        let world = World::new(machine).await;
        let relays = world.open();
        online(&relays).await;
        let sessions = relays.list()[0].sessions.clone();
        assert_eq!(sessions.iter().map(|session| session.title.as_deref()).collect::<Vec<_>>(), [Some("last")]);
    })
    .await;
}
