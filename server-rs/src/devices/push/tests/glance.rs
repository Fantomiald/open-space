use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use jiff::tz::TimeZone;
use serde_json::{Value, json};
use shared::types::{FocusTone, Glance, GlanceTone, Num, PushDetail, Secret, SessionInfo};

use super::{
    apns::{Apple, config, registration},
    local, prompt, session,
};
use crate::devices::push::{
    apns::{ApnsConfig, ApnsTokens, activity_body},
    glance::*,
    glance_sender::*,
    web::PageState,
};

const NOW: i64 = 1_800_000_000_000;
const MIN: i64 = 60_000;

/// A session of this file of the old server: nothing asked, everything read.
fn at(id: &str, changes: Value) -> SessionInfo {
    let mut base = json!({ "id": id, "name": id, "state": "wait", "stateSince": NOW - MIN, "lastSeq": 5, "seenSeq": 5, "permissions": [], "lastMessage": "Fait." });
    base.as_object_mut().unwrap().extend(changes.as_object().cloned().unwrap());
    session(base)
}

fn command(changes: Value) -> Value {
    let mut asked = prompt(json!({ "requestId": "r", "detail": "npm test\nrm x" }));
    asked.as_object_mut().unwrap().extend(changes.as_object().cloned().unwrap());
    asked
}

fn asking() -> SessionInfo {
    at("ask", json!({ "title": "Panier", "state": "perm", "permissions": [command(json!({}))] }))
}

fn working() -> SessionInfo {
    at("work", json!({ "state": "work", "busySince": NOW - 72 * MIN, "lastMessage": "Je **teste**" }))
}

fn of(sessions: &[SessionInfo], detail: &str, now: i64) -> Glance {
    glance_of(sessions, &PushDetail::from(detail), now, &TimeZone::UTC)
}

fn text(glance: &Glance) -> String {
    serde_json::to_string(glance).unwrap()
}

/// puts what asks for an answer first, then what broke, then what works the longest
#[test]
fn puts_what_asks_for_an_answer_first() {
    let broken = at("broken", json!({ "state": "error", "error": "code 1", "seenSeq": 1 }));
    let closed = at("gone", json!({ "state": "closed", "permissions": [command(json!({}))] }));
    let hidden = at("away", json!({ "hidden": true, "permissions": [command(json!({}))] }));
    let glance = of(&[working(), broken, asking(), at("read", json!({})), closed, hidden], "full", NOW);
    assert_eq!((glance.waiting, glance.asking, glance.working), (Num(2.0), Num(1.0), Num(1.0)));
    let lines: Vec<(&str, &str, &GlanceTone)> = glance.lines.iter().map(|line| (line.name.as_str(), line.line.as_str(), &line.tone)).collect();
    assert_eq!(lines, [("Panier", "npm test", &GlanceTone::Permission), ("broken", "code 1", &GlanceTone::Error), ("work", "Je teste", &GlanceTone::Work)]);
    // 2027-01-15, 08:00 UTC less a minute
    assert_eq!(glance.lines[0].time, "07:59");
    assert_eq!(glance.lines[2].time, "1 h 12");
    let focus = glance.focus.unwrap();
    assert_eq!((focus.name.as_str(), focus.what.as_str(), focus.detail.as_str(), focus.tone), ("Panier", "Bash", "npm test", FocusTone::Permission));
}

/// counts neither a session paused by its limit nor an error already read
#[test]
fn counts_neither_a_paused_session_nor_a_read_error() {
    let paused = at("paused", json!({ "pausedUntil": NOW + MIN, "subagents": [{ "id": "a", "name": "a", "type": "general-purpose" }] }));
    let glance = of(&[paused, at("old", json!({ "state": "error" }))], "full", NOW);
    assert_eq!((glance.waiting, glance.working, glance.focus), (Num(0.0), Num(0.0), None));
}

#[test]
fn counts_a_turn_that_waits_for_what_it_left_running() {
    let background = at("shell", json!({ "background": [{ "id": "b", "description": "tests" }] }));
    let glance = of(&[background], "full", NOW);
    assert_eq!(glance.working, Num(1.0));
    assert_eq!(glance.focus.unwrap().detail, "Fait.");
    assert_eq!(glance.lines[0].time, "1 min");
}

#[test]
fn takes_the_marks_of_a_message_away() {
    let said = |message: &str| of(&[at("w", json!({ "state": "work", "lastMessage": message }))], "full", NOW).lines[0].line.clone();
    assert_eq!(said("  ## Done: `all` **green**\nand more"), "Done: all green");
    assert_eq!(said("- first\n- second"), "first");
}

/// says no more than the notifications do at each detail level
#[test]
fn says_no_more_than_the_notifications_do() {
    let secret = at("s", json!({ "title": "Projet X", "state": "perm", "permissions": [command(json!({ "detail": "cat plan.txt" }))] }));
    let named = text(&of(&[secret.clone(), working()], "name", NOW));
    assert!(!named.contains("plan.txt") && !named.contains("teste"), "{named}");
    let discreet = text(&of(&[secret, working()], "discreet", NOW));
    for word in ["Projet X", "plan.txt", "teste", "Bash"] {
        assert!(!discreet.contains(word), "{discreet}");
    }
    let other = at("m", json!({ "state": "perm", "permissions": [command(json!({ "tool": "mcp__crm__find", "detail": "{\"client\":\"Ada\"}" }))] }));
    assert!(!text(&of(&[other], "full", NOW)).contains("Ada"), "the input of an unknown tool may hold anything");
}

#[test]
fn says_only_that_one_waits_or_works_when_discreet() {
    let waits = of(&[asking(), working()], "discreet", NOW);
    assert!(waits.lines.is_empty());
    assert_eq!(waits.focus.unwrap().tone, FocusTone::Permission);
    assert_eq!(of(&[working()], "discreet", NOW).focus.unwrap().tone, FocusTone::Work);
    assert_eq!(of(&[], "discreet", NOW).focus, None);
}

/// changes for the widget only when who waits or works does
#[test]
fn changes_for_the_widget_only_when_who_waits_or_works_does() {
    let mut said = working();
    said.last_message = "Autre chose".to_owned();
    let (later, before) = (of(&[said], "full", NOW + MIN), of(&[working()], "full", NOW));
    assert_eq!(widget_key(&before), widget_key(&later));
    assert_ne!(activity_key(&before), activity_key(&later));
}

// not carried: may be sent by a linked phone
// because: it tests server/device-scope.ts, which the linked devices (devices::linked) carry over, not this folder

// not carried: is refused for a device unknown here
// because: it tests server/devices.ts, which the linked devices (devices::linked) carry over, not this folder

#[derive(Default)]
struct Phone {
    sessions: RefCell<Vec<SessionInfo>>,
    active: Cell<bool>,
    now: Cell<i64>,
    activity: RefCell<Option<Secret>>,
    apns: Option<Rc<ApnsConfig>>,
    dropped: Cell<usize>,
    logged: RefCell<Vec<String>>,
}

impl GlanceDeps for Phone {
    fn config(&self) -> Option<Rc<ApnsConfig>> {
        self.apns.clone()
    }
    fn targets(&self) -> Vec<GlanceTarget> {
        vec![GlanceTarget { device_id: "d1".to_owned(), registration: registration(false), activity: self.activity.borrow().clone() }]
    }
    fn pages(&self) -> Vec<PageState> {
        vec![PageState { device_id: Some("d1".to_owned()), active: self.active.get(), input_at: 0 }]
    }
    fn glance(&self, now: i64) -> Glance {
        of(&self.sessions.borrow(), "full", now)
    }
    fn drop_activity(&self, _device_id: &str, _token: &str) {
        self.dropped.set(self.dropped.get() + 1);
        *self.activity.borrow_mut() = None;
    }
    fn log(&self, message: &str) {
        self.logged.borrow_mut().push(message.to_owned());
    }
    fn now(&self) -> i64 {
        self.now.get()
    }
}

struct Closed {
    state: Rc<Phone>,
    apple: Rc<Apple>,
    sender: GlanceSender,
}

impl Closed {
    fn of(active: bool, status: u16, apns: Option<ApnsConfig>) -> Self {
        let state = Rc::new(Phone {
            sessions: RefCell::new(vec![working()]),
            active: Cell::new(active),
            now: Cell::new(NOW),
            activity: RefCell::new(Some("ab".repeat(40).into())),
            apns: apns.map(Rc::new),
            ..Phone::default()
        });
        let apple = Rc::new(Apple::answering(status, None));
        let sender = GlanceSender::new(state.clone(), apple.clone(), Rc::new(ApnsTokens::default()));
        Self { state, apple, sender }
    }

    fn new() -> Self {
        Self::of(false, 200, Some(config()))
    }

    async fn pass(&self, ms: i64) {
        self.state.now.set(self.state.now.get() + ms);
        tokio::time::sleep(Duration::from_millis(ms as u64)).await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    async fn changed(&self, sessions: Vec<SessionInfo>) {
        *self.state.sessions.borrow_mut() = sessions;
        self.sender.changed();
        self.pass(GLANCE_GATHER_MS).await;
    }

    fn kinds(&self) -> Vec<String> {
        (0..self.apple.sent.borrow().len()).map(|call| self.apple.header(call, "apns-push-type")).collect()
    }

    fn events(&self) -> Vec<String> {
        (0..self.apple.sent.borrow().len())
            .filter(|&call| self.apple.header(call, "apns-push-type") == "liveactivity")
            .map(|call| self.apple.body(call)["aps"]["event"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// updates the Live Activity by its token and wakes the app for the widget, once for the same state
#[tokio::test(start_paused = true)]
async fn updates_the_live_activity_and_wakes_the_widget_once() {
    local(async {
        let closed = Closed::new();
        closed.sender.changed();
        closed.changed(vec![working()]).await;
        assert_eq!(closed.kinds(), ["liveactivity", "background"]);
        assert_eq!(closed.apple.header(0, "apns-topic"), "app.openspace.mobile.push-type.liveactivity");
        assert_eq!(closed.apple.header(1, "apns-topic"), "app.openspace.mobile");
        assert_eq!(closed.apple.header(1, "apns-collapse-id"), "glance");
        assert!(closed.apple.sent.borrow()[0].1.path.ends_with(&"ab".repeat(40)), "its own token");
        let state = closed.apple.body(0)["aps"]["content-state"].clone();
        assert_eq!(state["name"], "SessionsActivity");
        let props: Value = serde_json::from_str(state["props"].as_str().unwrap()).unwrap();
        assert_eq!((&props["focus"]["name"], &props["lines"]), (&json!("work"), &json!([])));
        assert_eq!(closed.apple.body(1)["aps"]["content-available"], 1);
        closed.changed(vec![working()]).await;
        assert_eq!(closed.kinds().len(), 2);
    })
    .await;
}

/// sends a request at once, and spaces out the rest
#[tokio::test(start_paused = true)]
async fn sends_a_request_at_once_and_spaces_out_the_rest() {
    local(async {
        let closed = Closed::new();
        let said = |message: &str| {
            let mut session = working();
            session.last_message = message.to_owned();
            session
        };
        closed.changed(vec![working()]).await;
        closed.changed(vec![said("Suite")]).await;
        assert_eq!(closed.kinds().len(), 2, "only its words changed: later");
        closed.changed(vec![working(), asking()]).await;
        assert_eq!((closed.kinds().len(), closed.kinds()[2].clone(), closed.apple.header(2, "apns-priority")), (3, "liveactivity".to_owned(), "10".to_owned()));
        closed.changed(vec![said("Fin"), asking(), at("other", json!({ "state": "work" }))]).await;
        assert_eq!(closed.kinds().len(), 3);
        closed.pass(ACTIVITY_EVERY_MS).await;
        assert_eq!((closed.kinds().len(), closed.apple.header(3, "apns-priority")), (4, "5".to_owned()));
        closed.pass(WIDGET_EVERY_MS).await;
        assert_eq!(closed.kinds().iter().filter(|kind| *kind == "background").count(), 2);
    })
    .await;
}

/// sends nothing while the app is in front, nor without the key
#[tokio::test(start_paused = true)]
async fn sends_nothing_while_the_app_is_in_front() {
    local(async {
        for closed in [Closed::of(true, 200, Some(config())), Closed::of(false, 200, None)] {
            closed.changed(vec![working()]).await;
            assert_eq!(closed.kinds().len(), 0);
        }
    })
    .await;
}

/// ends a Live Activity with nothing to show for a while, and no sooner
#[tokio::test(start_paused = true)]
async fn ends_a_live_activity_with_nothing_to_show() {
    local(async {
        let closed = Closed::new();
        closed.changed(vec![working()]).await;
        closed.changed(vec![]).await;
        closed.pass(ACTIVITY_EVERY_MS).await;
        assert_eq!(closed.events(), ["update", "update"]);
        closed.pass(ACTIVITY_QUIET_MS).await;
        assert_eq!((closed.events(), closed.state.dropped.get()), (["update", "update", "end"].map(str::to_owned).to_vec(), 1));
    })
    .await;
}

/// forgets a Live Activity Apple no longer knows, and tries again after a failure
#[tokio::test(start_paused = true)]
async fn forgets_a_dead_live_activity_and_tries_again_after_a_failure() {
    local(async {
        let gone = Closed::of(false, 410, Some(config()));
        gone.changed(vec![working()]).await;
        assert_eq!(gone.state.dropped.get(), 1);
        let failing = Closed::of(false, 500, Some(config()));
        failing.changed(vec![working()]).await;
        assert_eq!(*failing.state.logged.borrow(), ["Live Activity push failed (500)", "widget push failed (500)"]);
        failing.sender.changed();
        failing.pass(ACTIVITY_EVERY_MS).await;
        assert_eq!(failing.events().len(), 2);
    })
    .await;
}

/// keeps the content under Apple's 4 KB
#[test]
fn keeps_the_content_under_apples_4_kb() {
    let long: Vec<SessionInfo> =
        (0..12).map(|n| at(&format!("s{n}"), json!({ "title": "é".repeat(300), "state": "perm", "permissions": [command(json!({ "detail": "x".repeat(4000) }))] }))).collect();
    let glance = of(&long, "full", NOW);
    assert!(activity_body(&glance, false, NOW).to_string().len() < 4096);
    assert!(json!({ "aps": { "content-available": 1 }, "body": { "glance": glance } }).to_string().len() < 4096);
}
