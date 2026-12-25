//! The old `machine-notices.test.ts`

use std::future::Future;

use serde_json::{Value, json};
use shared::types::{AttentionKind, MachineState, PushDetail};

use super::{World, online, pause, state};
use crate::devices::push::notifier::notification_text;
use crate::devices::push::web::push_payload;
use crate::machines::link::tests::{StandIn, local, session, until};
use crate::machines::relays::MachineRelays;

fn prompt(request: &str, more: Value) -> Value {
    let mut prompt = json!({ "requestId": request, "who": "chef", "tool": "Bash", "detail": "make deploy", "canAlways": false });
    prompt.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    prompt
}

/// What the machine now says of a session, kept for the next snapshot and told to who is connected.
fn change(world: &World, session: &str, more: Value) {
    let info = {
        let mut sessions = world.machine.held.sessions.borrow_mut();
        let (info, _) = sessions.iter_mut().find(|(info, _)| info["id"] == session).expect("a session of the machine");
        info.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        info.clone()
    };
    world.machine.raw(&json!({ "t": "session", "session": info }).to_string());
}

fn kinds(world: &World) -> Vec<AttentionKind> {
    world.told.borrow().iter().map(|(kind, _)| kind.clone()).collect()
}

async fn told(world: &World, count: usize) {
    until("told", || world.told.borrow().len() >= count).await;
}

/// The same while the link is down: only the next snapshot says it.
async fn while_cut(world: &World, relays: &MachineRelays, run: impl FnOnce()) {
    world.machine.cut();
    until("offline", || state(relays) != Some(MachineState::Online)).await;
    run();
    online(relays).await;
    pause(40).await;
}

/// A machine with one session at work, linked and watched.
async fn watched<F: Future<Output = ()>>(test: impl FnOnce(World, MachineRelays) -> F) {
    local(async {
        let machine = StandIn::new().await;
        machine.add(session("s1", json!({ "title": "Fix the login", "state": "work" })));
        let world = World::new(machine).await;
        world.machines.rename(&world.id, "box").unwrap();
        let relays = world.open();
        online(&relays).await;
        test(world, relays).await;
    })
    .await;
}

/// tells a permission once, with no page open here, the machine named in the title
#[tokio::test]
async fn tells_a_permission_once() {
    watched(async |world, relays| {
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({}))] }));
        told(&world, 1).await;
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({}))] }));
        pause(40).await;
        assert_eq!(kinds(&world), [AttentionKind::Permission]);
        let session = world.told.borrow()[0].1.clone();
        assert_eq!(session.id, world.own("s1"));
        assert!(notification_text(&session, &AttentionKind::Permission).0.starts_with("box · Fix the login "));
        assert_eq!(relays.session(&world.own("s1")).and_then(|session| session.title).as_deref(), Some("box · Fix the login"));
    })
    .await;
}

/// tells nothing again once the link is back, but what was asked meanwhile
#[tokio::test]
async fn tells_nothing_again_once_the_link_is_back() {
    watched(async |world, relays| {
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({}))] }));
        told(&world, 1).await;
        while_cut(&world, &relays, || {}).await;
        assert_eq!(kinds(&world), [AttentionKind::Permission]);
        let questions = json!({ "questions": [{ "question": "Which one?", "header": "Pick", "multiSelect": false, "options": [] }] });
        while_cut(&world, &relays, || change(&world, "s1", json!({ "permissions": [prompt("r1", json!({})), prompt("r2", questions)] }))).await;
        assert_eq!(kinds(&world), [AttentionKind::Permission, AttentionKind::Question]);
    })
    .await;
}

/// tells a question for keys, an error and the end of a turn
#[tokio::test]
async fn tells_a_question_an_error_and_the_end_of_a_turn() {
    watched(async |world, _relays| {
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({ "tool": "os-secret", "secrets": ["TOKEN"] }))] }));
        told(&world, 1).await;
        change(&world, "s1", json!({ "state": "work", "permissions": [] }));
        change(&world, "s1", json!({ "state": "wait", "turns": 1, "lastMessage": "Done." }));
        told(&world, 2).await;
        change(&world, "s1", json!({ "state": "error", "error": "it broke" }));
        told(&world, 3).await;
        change(&world, "s1", json!({ "state": "error", "error": "it broke" }));
        pause(40).await;
        assert_eq!(kinds(&world), [AttentionKind::Question, AttentionKind::Finished, AttentionKind::Error]);
    })
    .await;
}

/// says nothing of a turn the user stopped, nor of one that goes on with a queued message or a usage limit
#[tokio::test]
async fn says_nothing_of_a_turn_stopped_or_going_on() {
    watched(async |world, _relays| {
        world.machine.raw(&json!({ "t": "ev", "sessionId": "s1", "seq": 1, "at": 1, "ev": { "k": "end", "ok": false, "text": "", "ms": 1, "stopped": true } }).to_string());
        change(&world, "s1", json!({ "state": "wait", "turns": 1 }));
        change(&world, "s1", json!({ "state": "work" }));
        change(&world, "s1", json!({ "state": "wait", "turns": 2, "queued": [{ "id": "q1", "text": "and then" }] }));
        change(&world, "s1", json!({ "state": "work", "queued": [] }));
        change(&world, "s1", json!({ "state": "wait", "turns": 3, "pausedUntil": 99 }));
        pause(40).await;
        assert_eq!(kinds(&world), []);
    })
    .await;
}

/// tells the end of a turn even when its count was published while it still worked
#[tokio::test]
async fn tells_the_end_of_a_turn_counted_while_at_work() {
    watched(async |world, _relays| {
        change(&world, "s1", json!({ "state": "work", "turns": 1 }));
        change(&world, "s1", json!({ "state": "wait", "turns": 1 }));
        told(&world, 1).await;
        assert_eq!(kinds(&world), [AttentionKind::Finished]);
    })
    .await;
}

/// tells a turn that ended while the link was down, also of a session it had not seen
#[tokio::test]
async fn tells_a_turn_that_ended_while_the_link_was_down() {
    watched(async |world, relays| {
        while_cut(&world, &relays, || {
            change(&world, "s1", json!({ "state": "wait", "turns": 1 }));
            world.machine.add(session("s2", json!({ "state": "wait", "turns": 1 })));
        })
        .await;
        assert_eq!(kinds(&world), [AttentionKind::Finished, AttentionKind::Finished]);
    })
    .await;
}

/// at its own start tells what still asks, not what ended before
#[tokio::test]
async fn at_its_own_start_tells_what_still_asks() {
    watched(async |world, relays| {
        drop(relays);
        world.machine.add(session("old", json!({ "state": "wait", "turns": 4 })));
        world.machine.add(session("broken", json!({ "state": "error", "error": "long ago" })));
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({}))] }));
        world.told.borrow_mut().clear();
        let relays = world.open();
        online(&relays).await;
        told(&world, 1).await;
        pause(40).await;
        assert_eq!(kinds(&world), [AttentionKind::Permission]);
    })
    .await;
}

/// cannot be crashed or flooded by the words of a machine
#[tokio::test]
async fn cannot_be_crashed_or_flooded_by_the_words_of_a_machine() {
    watched(async |world, _relays| {
        let permissions = [prompt("r1", json!({ "detail": format!("\0{}", "y".repeat(50_000)) }))];
        change(&world, "s1", json!({ "title": format!("a\0b\nc{}", "x".repeat(5000)), "state": "perm", "permissions": permissions }));
        told(&world, 1).await;
        let session = world.told.borrow()[0].1.clone();
        let (title, detail) = (session.title.unwrap(), &session.permissions[0].detail);
        assert!(title.encode_utf16().count() <= 100);
        assert!(!title.contains(char::is_control));
        assert!(!detail.contains('\0'));
        assert!(detail.encode_utf16().count() <= 2000);
    })
    .await;
}

/// gives the phones a notice with no answer button
#[tokio::test]
async fn gives_the_phones_a_notice_with_no_answer_button() {
    watched(async |world, relays| {
        change(&world, "s1", json!({ "state": "perm", "permissions": [prompt("r1", json!({}))] }));
        told(&world, 1).await;
        for detail in [PushDetail::Name, PushDetail::Full] {
            let payload = push_payload(&relays.session(&world.own("s1")).unwrap(), &AttentionKind::Permission, &detail);
            let said = serde_json::to_string(&payload).unwrap();
            assert!(!said.contains("requestId"), "{said}");
            assert!(said.contains("box · Fix the login"), "{said}");
        }
    })
    .await;
}

/// raises a bounded number at once, however many sessions a machine makes up
#[tokio::test]
async fn raises_a_bounded_number_of_notices_at_once() {
    watched(async |world, relays| {
        for index in 0..60 {
            let waiting = session(&format!("n{index}"), json!({ "state": "perm", "permissions": [prompt(&format!("r{index}"), json!({}))] }));
            world.machine.raw(&json!({ "t": "session", "session": waiting }).to_string());
        }
        until("all heard", || relays.session(&world.own("n59")).is_some()).await;
        assert_eq!(world.told.borrow().len(), 20);
    })
    .await;
}

/// forgets a machine that is removed
#[tokio::test]
async fn forgets_a_machine_that_is_removed() {
    watched(async |world, relays| {
        relays.remove(&world.id).unwrap();
        assert!(relays.session(&world.own("s1")).is_none());
    })
    .await;
}
