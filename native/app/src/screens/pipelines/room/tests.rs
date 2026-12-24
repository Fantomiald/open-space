//! The room of a run, headless: what it shows of the run, and what each press asks of the server.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Instant;

use atrium_core::net::link::{News, Outbox};
use atrium_core::protocol;
use atrium_core::state::desk::{PanelView, TeamView};
use atrium_core::words;
use futures::channel::mpsc::unbounded;
use rune::{AppSpec, ClipboardContent, ClipboardImage, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};

use super::{Room, bar};
use crate::{Atrium, Panel};

const RUN: &str = "run000000001";
const TEAM: &str = "team00000001";
/// Wide enough for the run beside its conversation, or not.
const WIDE: f32 = 1200.0;
const NARROW: f32 = 700.0;

fn body(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    // as the window of a session does: the group, or one of its agents
    let shown = app.state.opened().unwrap_or("lead").to_owned();
    if app.state.desk.ui().team_view(RUN) == TeamView::Salon {
        return Room::of(app, RUN, cx);
    }
    col().w_full().h_full().child(bar(app, &shown, cx))
}

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Atrium>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

fn session(id: &str, member: &str, more: Value) -> Value {
    let base = json!({ "id": id, "name": id, "cwd": "/work", "state": "wait", "createdAt": 1, "turns": 1, "lastMessage": "", "team": { "runId": RUN, "teamId": TEAM, "name": "Release", "member": member } });
    with(base, more)
}

fn plan(id: &str, name: &str, after: &[&str], more: Value) -> Value {
    with(json!({ "id": id, "name": name, "job": "", "command": "", "prompt": format!("Do the part of {name}."), "model": "", "effort": "", "after": after }), more)
}

/// A scout, a builder, a script, then a shipper the user lets go.
fn crew() -> Value {
    json!({ "cwd": "/work", "permissionMode": "auto", "language": "en", "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "agents": {}, "members": [
        plan("scout", "Scout", &[], json!({ "job": "Writes the plan" })),
        plan("dev", "Builder", &["scout"], json!({ "afterKo": ["qa"] })),
        plan("qa", "Reviewer", &["dev"], json!({})),
        plan("checks", "Checks", &["dev"], json!({ "script": { "command": "npm test", "minutes": 10, "keys": [] } })),
        plan("ship", "Shipper", &["qa", "checks"], json!({ "wait": { "kind": "you" } })),
    ] })
}

fn member(id: &str, step: &str, more: Value) -> Value {
    let own = if id == "checks" { json!({}) } else { json!({ "sessionId": id }) };
    with(with(json!({ "memberId": id, "step": step }), own), more)
}

fn post(id: u64, kind: &str, more: Value) -> Value {
    with(json!({ "id": id, "at": id * 60_000, "kind": kind }), more)
}

fn run(members: &[Value], feed: &[Value], more: Value) -> Value {
    with(json!({ "id": RUN, "teamId": TEAM, "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "lead", "members": members, "feed": feed, "crew": crew() }), more)
}

fn waiting_for_a_go() -> Vec<Value> {
    vec![
        member("scout", "done", json!({})),
        member("dev", "done", json!({})),
        member("qa", "done", json!({ "verdict": "ok" })),
        member("checks", "done", json!({ "script": { "code": 0, "ms": 61_000, "output": "ok 12 tests" } })),
        member("ship", "ready", json!({ "sessionId": null })),
    ]
}

fn after_a_ko() -> Vec<Value> {
    vec![
        member("scout", "done", json!({})),
        member("dev", "done", json!({})),
        member("qa", "done", json!({ "verdict": "ko", "reason": "A test is red" })),
        member("checks", "done", json!({})),
        member("ship", "waiting", json!({ "sessionId": null })),
    ]
}

fn at_work() -> Vec<Value> {
    vec![
        member("scout", "done", json!({})),
        member("dev", "started", json!({})),
        member("qa", "waiting", json!({ "sessionId": null })),
        member("checks", "waiting", json!({})),
        member("ship", "waiting", json!({ "sessionId": null })),
    ]
}

impl Desk {
    fn new(width: f32, run: Value) -> Self {
        Self::of(width, run, &[])
    }

    /// `sessions`: in place of those of the same id.
    fn of(width: f32, run: Value, sessions: &[Value]) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Atrium>::without_init("Room", (width, 900.0), view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Atrium::new(outbox, news, None, None)).headless_runtime((width, 900.0), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut all: Vec<Value> = ["lead", "scout", "dev", "qa", "ship"].iter().map(|id| session(id, id, json!({}))).collect();
        for one in sessions {
            match all.iter_mut().find(|each| each["id"] == one["id"]) {
                Some(each) => each.clone_from(one),
                None => all.push(one.clone()),
            }
        }
        let mut desk = Self { rt, sent, up };
        desk.hears(json!({ "t": "hello", "sessions": all, "roots": ["/work"], "browserAvailable": true, "preferences": { "language": "en" } }));
        desk.runs(run);
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.select(Some("lead"))));
        desk.draw();
        desk.said();
        desk
    }

    fn runs(&mut self, run: Value) {
        let team = with(json!({ "id": TEAM, "createdAt": 1, "name": "Release", "note": "" }), crew());
        self.hears(json!({ "t": "teams", "state": { "teams": [team], "runs": [run] } }));
    }

    /// The server says `message`, as the link gives it: typed for the state, then as text for the places.
    fn hears(&mut self, message: Value) {
        let text = message.to_string();
        let typed = protocol::parse(&text).expect("a message");
        self.rt.update(|app, tx| {
            app.hear(News::Message(Box::new(typed)), tx);
            app.hear(News::Other(text), tx);
        });
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    /// Time goes by: a list settled at once is not let go by the wheel.
    fn wait(&mut self) {
        for _ in 0..90 {
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// The runs are told again, without settling.
    fn up_to(&mut self, run: &Value) {
        let message = protocol::parse(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }).to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.wait();
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn press(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.draw();
    }

    /// What was sent since the last time, but what a window asks by itself.
    fn said(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        all.filter(|one| !["changes", "seen", "branch", "watch", "unwatch", "directories", "log"].contains(&one["t"].as_str().unwrap_or_default())).collect()
    }

    /// Every name and value of the accessibility tree.
    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    #[track_caller]
    fn shows(&self, words: &str) {
        assert!(self.tree().contains(words), "{words} is not shown");
    }

    #[track_caller]
    fn hides(&self, words: &str) {
        assert!(!self.tree().contains(words), "{words} is shown");
    }

    fn shown(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }
}

/// A key of the room, which ends with its run's id.
fn own(key: &str) -> String {
    format!("{key}-{RUN}")
}

#[test]
fn the_conversation_tells_who_said_what_and_what_happened() {
    let feed = [
        post(1, "user", json!({ "text": "Ship the total" })),
        post(2, "unlock", json!({ "members": ["scout"] })),
        post(3, "say", json!({ "from": "scout", "text": "The plan is ready" })),
        post(4, "done", json!({ "members": ["scout"] })),
        with(post(5, "unlock", json!({ "members": ["dev"] })), json!({ "at": 4 * 60_000 + 10 })),
        post(6, "halted", json!({})),
        post(7, "late", json!({ "members": ["qa"], "text": "30" })),
        post(8, "returned", json!({ "members": ["qa"] })),
        post(9, "go", json!({ "members": ["ship"] })),
        post(10, "sentBack", json!({ "members": ["dev"], "text": "Keep the name" })),
    ];
    let desk = Desk::new(WIDE, run(&waiting_for_a_go(), &feed, json!({})));
    for words in
        ["Ship the total", "You", "Unlocked:", "The plan is ready", "Scout is done", "takes over", "Pipeline stopped", "Reviewer is past 30 min", "Builder", "Keep the name"]
    {
        desk.shows(words);
    }
    // told by the line before, or by the card below
    for words in ["Back to Reviewer", "Go for Shipper:"] {
        desk.hides(words);
    }
    assert!(!desk.there("post-5"), "the hand-over is one line with what ended");
}

#[test]
fn a_ko_taken_by_an_agent_is_one_line_with_who_takes_over() {
    let feed = [
        post(1, "ko", json!({ "from": "qa", "members": ["qa"], "text": "red" })),
        post(2, "sentBack", json!({ "from": "qa", "members": ["dev"], "text": "Look at the second test" })),
    ];
    let desk = Desk::new(WIDE, run(&at_work(), &feed, json!({})));
    desk.shows("Reviewer: KO");
    desk.shows("Look at the second test");
    assert!(desk.there("chip-1-dev"));
}

#[test]
fn an_agent_opens_its_own_thread_and_its_bar_goes_back_to_the_group() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[post(1, "say", json!({ "from": "scout", "text": "Hello" }))], json!({})));
    desk.press("who-1");
    assert_eq!(desk.shown(), Some("scout"));
    assert_eq!(desk.rt.state.state.desk.ui().team_view(RUN), TeamView::Agent);
    desk.press(&own("bar-back"));
    assert_eq!((desk.shown(), desk.rt.state.state.desk.ui().team_view(RUN)), (Some("lead"), TeamView::Salon));
    assert!(desk.said().is_empty(), "looking asks nothing");
}

#[test]
fn a_go_is_given_with_a_word_once() {
    let mut desk = Desk::new(WIDE, run(&waiting_for_a_go(), &[], json!({})));
    desk.shows("Shipper waits for your go");
    // what the last step before it handed in
    desk.shows("What Checks handed in");
    desk.shows("ok 12 tests");
    desk.press(&own("go-word"));
    desk.types("on tuesday");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "ship", "words": "on tuesday" })]);
}

#[test]
fn a_go_can_be_refused_and_the_work_before_sent_back() {
    let mut desk = Desk::new(WIDE, run(&waiting_for_a_go(), &[], json!({})));
    desk.press(&own("no-go"));
    assert_eq!(desk.said(), [json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "ship", "go": false })]);
    desk.press(&own("go-word"));
    desk.types("too slow");
    desk.press(&own("send-back"));
    assert_eq!(desk.said(), [json!({ "t": "sendBackTeamMember", "runId": RUN, "memberId": "checks", "note": "too slow" })]);
    // what was written went with it
    desk.press(&own("go"));
    assert_eq!(desk.said(), [json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "ship" })]);
}

#[test]
fn a_go_that_cannot_leave_keeps_its_word_and_nothing_goes_later() {
    let mut desk = Desk::new(WIDE, run(&waiting_for_a_go(), &[], json!({})));
    desk.press(&own("go-word"));
    desk.types("wait");
    desk.cut();
    for button in ["send-back", "no-go", "go"] {
        desk.press(&own(button));
    }
    assert!(desk.said().is_empty());
    assert!(!desk.rt.state.state.desk.ui().toasts.is_empty(), "it is said");
    desk.shows("wait");
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(json!({ "t": "hello", "sessions": [session("lead", "lead", json!({}))], "preferences": { "language": "en" } }));
    desk.runs(run(&waiting_for_a_go(), &[], json!({})));
    assert!(desk.said().iter().all(|one| one["t"] != "approveTeamMember" && one["t"] != "sendBackTeamMember"));
    desk.press(&own("go"));
    assert_eq!(desk.said(), [json!({ "t": "approveTeamMember", "runId": RUN, "memberId": "ship", "words": "wait" })]);
}

#[test]
fn a_step_sent_back_too_often_is_not_offered_again() {
    let mut members = waiting_for_a_go();
    members[3]["sentBack"] = json!(10);
    let desk = Desk::new(WIDE, run(&members, &[], json!({})));
    assert!(desk.there(&own("go")) && !desk.there(&own("send-back")));
}

#[test]
fn the_run_is_stopped_then_goes_on() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press(&own("halt"));
    assert_eq!(desk.said(), [json!({ "t": "haltTeamRun", "runId": RUN })]);
    desk.runs(run(&at_work(), &[], json!({ "halted": true })));
    desk.press(&own("halt"));
    assert_eq!(desk.said(), [json!({ "t": "continueTeamRun", "runId": RUN })]);
    // nothing to stop once it is over
    desk.runs(run(&at_work(), &[], json!({ "ended": true })));
    assert!(!desk.there(&own("halt")));
}

#[test]
fn a_ko_nobody_takes_says_what_it_holds_and_opens_its_step() {
    let mut desk = Desk::new(WIDE, run(&after_a_ko(), &[], json!({})));
    for words in ["Reviewer gave a KO", "A test is red", "Shipper does not start until it is sorted."] {
        desk.shows(words);
    }
    desk.press(&own("ask-act"));
    assert_eq!(desk.shown(), Some("qa"));
}

#[test]
fn a_blocked_agent_says_what_it_needs_and_is_answered_in_its_thread() {
    let mut members = at_work();
    members[1] = member("dev", "blocked", json!({ "blocked": ["A key for staging", "Which region"] }));
    let mut desk = Desk::new(WIDE, run(&members, &[], json!({})));
    desk.shows("Builder is blocked");
    desk.shows("A key for staging");
    desk.press(&own("ask-act"));
    assert_eq!(desk.shown(), Some("dev"));
}

#[test]
fn an_interrupted_step_is_launched_again_but_not_while_the_run_is_stopped() {
    let mut members = at_work();
    members[1] = member("dev", "interrupted", json!({}));
    let mut desk = Desk::new(WIDE, run(&members, &[], json!({})));
    desk.shows("Builder stopped before finishing");
    desk.press(&own("ask-act"));
    assert_eq!(desk.said(), [json!({ "t": "relaunchTeamMember", "runId": RUN, "memberId": "dev" })]);
    desk.runs(run(&members, &[], json!({ "halted": true })));
    assert!(!desk.there(&own("ask-act")));
}

#[test]
fn several_requests_are_gone_through_one_at_a_time() {
    let mut members = waiting_for_a_go();
    members[1] = member("dev", "interrupted", json!({}));
    let mut desk = Desk::new(WIDE, run(&members, &[], json!({})));
    desk.shows("1 of 2");
    assert!(desk.there(&own("go")));
    desk.press(&own("ask-next"));
    desk.shows("2 of 2");
    assert!(desk.there(&own("ask-act")) && !desk.there(&own("go")));
    desk.press(&own("ask-next"));
    desk.shows("1 of 2");
}

#[test]
fn an_agent_that_asks_comes_first_with_its_name() {
    let asks = json!({ "state": "perm", "permissions": [{ "requestId": "r1", "tool": "Bash", "detail": "ls" }] });
    let mut desk = Desk::of(WIDE, run(&at_work(), &[], json!({})), &[session("dev", "dev", asks)]);
    desk.shows("Builder waits for your approval");
    desk.press(&own("ask-who"));
    assert_eq!(desk.shown(), Some("dev"));
}

#[test]
fn a_script_step_shows_its_command_and_what_it_wrote() {
    let mut members = waiting_for_a_go();
    members[3] = member("checks", "failed", json!({ "script": { "code": 1, "ms": 2_000, "output": "1 test failed" }, "error": "It did not pass" }));
    let mut desk = Desk::new(WIDE, run(&members, &[post(1, "say", json!({ "from": "checks", "text": "1 test failed" }))], json!({})));
    desk.press("who-1");
    for words in ["npm test", "Exit code 1", "1 test failed", "It did not pass"] {
        desk.shows(words);
    }
    desk.press(&own("script-relaunch"));
    assert_eq!(desk.said(), [json!({ "t": "relaunchTeamMember", "runId": RUN, "memberId": "checks" })]);
    desk.key(Key::Escape);
    assert!(!desk.there(&own("script-relaunch")));
}

#[test]
fn the_group_is_written_to_and_a_message_that_cannot_leave_stays() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press("message");
    desk.types("@Builder hurry");
    desk.press(&own("send"));
    assert_eq!(desk.said(), [json!({ "t": "teamSay", "runId": RUN, "text": "@Builder hurry" })]);
    assert_eq!(desk.rt.state.message_box.text(RUN), "");
    desk.press("message");
    desk.types("again");
    desk.cut();
    desk.key(Key::Enter);
    assert!(desk.said().is_empty());
    assert_eq!(desk.rt.state.message_box.text(RUN), "again");
}

#[test]
fn a_message_longer_than_the_server_keeps_is_not_cut_without_a_word() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press("message");
    let long = "a".repeat(20_001);
    desk.rt.paste(long.clone());
    desk.draw();
    desk.key(Key::Enter);
    assert!(desk.said().is_empty());
    assert_eq!(desk.rt.state.message_box.text(RUN), long);
    assert!(!desk.rt.state.state.desk.ui().toasts.is_empty(), "it is said");
}

#[test]
fn an_ended_group_is_reopened_and_no_longer_written_to() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({ "ended": true })));
    desk.shows("The group has ended");
    assert!(!desk.there("message"));
    desk.press(&own("reopen"));
    assert_eq!(desk.said(), [json!({ "t": "reopenTeamRun", "runId": RUN })]);
}

#[test]
fn the_crew_says_who_needs_the_user_and_lists_everyone() {
    let mut members = at_work();
    members[3] = member("checks", "failed", json!({ "script": { "code": 1, "ms": 5, "output": "no" } }));
    let mut desk = Desk::of(WIDE, run(&members, &[], json!({})), &[session("dev", "dev", json!({ "state": "work" }))]);
    assert!(desk.there("crew-dev") && desk.there("crew-checks") && !desk.there("crew-scout"));
    desk.shows("1 of 5 done");
    desk.press(&own("crew"));
    for words in ["Open the session of", "Lena", "Writes the plan", "Error"] {
        desk.shows(words);
    }
    desk.press("member-scout");
    assert_eq!(desk.shown(), Some("scout"));
}

#[test]
fn who_is_at_work_is_told_under_the_messages() {
    let working = |id: &str| session(id, id, json!({ "state": "work" }));
    let mut desk = Desk::of(WIDE, run(&at_work(), &[], json!({})), &[working("dev")]);
    desk.shows("Builder is working");
    desk.hears(json!({ "t": "session", "session": working("scout") }));
    desk.shows("Scout and Builder are working");
    desk.press("typing-dev");
    assert_eq!(desk.shown(), Some("dev"));
}

#[test]
fn an_empty_room_says_so() {
    Desk::new(WIDE, run(&at_work(), &[], json!({}))).shows("No messages yet");
}

#[test]
fn a_long_message_is_folded_until_asked() {
    let long = format!("{}\n\nthe very end", "a line that goes on\n\n".repeat(60));
    let mut desk = Desk::new(WIDE, run(&at_work(), &[post(1, "say", json!({ "from": "scout", "text": long }))], json!({})));
    let folded = desk.rect("post-1")[3];
    assert!(folded < 260.0, "{folded}");
    desk.press("fold-1");
    assert!(desk.rect("post-1")[3] > 600.0);
}

#[test]
fn a_run_is_renamed_in_place() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press(&format!("{}-trigger", own("room-more")));
    desk.press("rename");
    desk.types("Spring");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "renameTeamRun", "runId": RUN, "name": "Spring" })]);
    assert!(!desk.there(&own("rename")));
}

#[test]
fn the_menu_puts_the_run_to_sleep_and_asks_before_switching_it_off() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    let menu = format!("{}-trigger", own("room-more"));
    desk.press(&menu);
    desk.press("off");
    desk.shows("Switch off Release?");
    assert!(desk.said().is_empty(), "nothing before the answer");
    desk.press(&own("switch-off-cancel"));
    assert!(desk.said().is_empty() && !desk.there(&own("switch-off")));
    desk.press(&menu);
    desk.press("off");
    desk.press(&own("switch-off"));
    assert_eq!(desk.said(), [json!({ "t": "forgetTeamRun", "runId": RUN })]);
    assert_eq!(desk.shown(), None);

    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press(&menu);
    desk.press("rest");
    assert_eq!(desk.said(), [json!({ "t": "stopTeamRun", "runId": RUN })]);
}

#[test]
fn a_run_that_cannot_be_reached_is_neither_closed_nor_forgotten() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.cut();
    let menu = format!("{}-trigger", own("room-more"));
    desk.press(&menu);
    desk.press("rest");
    assert_eq!(desk.shown(), Some("lead"));
    desk.press(&menu);
    desk.press("off");
    desk.press(&own("switch-off"));
    assert!(desk.said().is_empty());
    assert_eq!(desk.shown(), Some("lead"));
    assert!(desk.there(&own("switch-off")), "it is still asked");
}

#[test]
fn keys_are_given_to_the_whole_group_and_forgotten() {
    let mut desk = Desk::of(WIDE, run(&at_work(), &[], json!({})), &[session("lead", "lead", json!({ "secrets": ["OLD_KEY"] }))]);
    desk.press(&format!("{}-trigger", own("room-more")));
    desk.press("keys");
    desk.shows("OLD_KEY");
    desk.press("secret-name-0");
    desk.types("2BAD");
    desk.press("secret-value-0");
    desk.types("made-up");
    desk.press(&own("keys-give"));
    assert!(desk.said().is_empty(), "not a name");
    // a block of a .env fills the rows, whatever the field
    desk.press("secret-value-0");
    desk.rt.paste("export A_KEY=\"made up\"\n# a comment\nB_KEY=two");
    desk.draw();
    assert!(!desk.tree().contains("made up"), "a value is never shown");
    desk.press(&own("keys-give"));
    assert_eq!(desk.said(), [json!({ "t": "teamSecrets", "runId": RUN, "entries": [{ "name": "A_KEY", "value": "made up" }, { "name": "B_KEY", "value": "two" }] })]);
    desk.press("secret-forget-OLD_KEY");
    let said = desk.said();
    assert_eq!(said.len(), 3, "each session of the run: {said:?}");
    assert!(said.iter().all(|one| one["t"] == "forgetSecrets" && one["names"] == json!(["OLD_KEY"])));
}

#[test]
fn with_room_the_run_is_beside_and_a_tab_shows_something_else() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    assert!(desk.there(&format!("run-{RUN}")) && desk.there(&own("feed")));
    desk.press(&format!("{}-changes", own("room-work")));
    assert_eq!(desk.rt.state.state.desk.ui().panel("lead"), PanelView::Changes);
    assert!(!desk.there(&format!("run-{RUN}")) && desk.there(&own("feed")));
    let before = desk.rect(&own("room-work"))[0];
    desk.press(&own("split"));
    desk.key(Key::Left);
    assert!(desk.rect(&own("room-work"))[0] < before);
    assert!(desk.rt.state.state.desk.kept("splitShare").is_some());
}

#[test]
fn without_room_the_run_takes_the_place_of_the_conversation() {
    let mut desk = Desk::new(NARROW, run(&at_work(), &[], json!({})));
    assert!(desk.there(&own("feed")) && !desk.there(&format!("run-{RUN}")));
    desk.press(&format!("{}-flow", own("room-tabs")));
    assert!(!desk.there(&own("feed")) && desk.there(&format!("run-{RUN}")));
    assert!(desk.there("message"), "it is still written to");
}

#[test]
fn the_search_finds_words_in_messages_and_lines() {
    let feed = [
        post(1, "say", json!({ "from": "scout", "text": "the **Total** is wrong" })),
        post(2, "late", json!({ "members": ["qa"], "text": "30" })),
        post(3, "say", json!({ "from": "dev", "text": "a total again" })),
    ];
    let mut desk = Desk::new(WIDE, run(&at_work(), &feed, json!({})));
    desk.key(Key::Command('f'));
    desk.types("total");
    desk.shows("2 of 2");
    desk.key(Key::Enter);
    desk.shows("1 of 2");
    desk.key(Key::Escape);
    assert!(!desk.there(&own("search")));
    desk.key(Key::Command('f'));
    desk.types("past 30");
    desk.shows("1 of 1");
}

#[test]
fn a_room_scrolled_up_stays_there_and_one_at_its_end_follows() {
    let many =
        |count: u64| (1..=count).map(|id| post(id, "say", json!({ "from": if id % 2 == 0 { "dev" } else { "scout" }, "text": format!("message {id}") }))).collect::<Vec<_>>();
    let mut desk = Desk::new(WIDE, run(&at_work(), &many(80), json!({})));
    assert!(desk.there("post-80") && !desk.there("post-1"), "opened at its end");
    desk.runs(run(&at_work(), &many(81), json!({})));
    assert!(desk.there("post-81"));
    let [x, y, w, h] = desk.rect(&own("feed"));
    desk.rt.set_wheel_glide(false);
    desk.wait();
    desk.rt.wheel(x + w / 2.0, y + h / 2.0, 600.0);
    desk.wait();
    let seen = (1..=81).map(|id| format!("post-{id}")).find(|key| desk.there(key) && desk.rect(key)[1] >= y).expect("a post");
    let before = desk.rect(&seen)[1];
    assert!(desk.rect("post-81")[1] > y + h, "scrolled up");
    desk.up_to(&run(&at_work(), &many(82), json!({})));
    let after = desk.rect(&seen)[1];
    assert!((after - before).abs() < 2.0, "{seen} moved from {before} to {after}");
}

/// 2,000 messages, of which only those near what is seen are built.
#[test]
fn a_room_of_2000_messages_builds_only_what_is_near() {
    let feed: Vec<Value> = (1..=2000)
        .map(|id| post(id, "say", json!({ "from": if id % 2 == 0 { "dev" } else { "scout" }, "text": format!("Step **{id}** is done, see `src/part-{id}.ts` for @Builder.") })))
        .collect();
    let mut desk = Desk::new(WIDE, run(&at_work(), &feed, json!({})));
    let [x, y, w, h] = desk.rect(&own("feed"));
    desk.rt.set_wheel_glide(false);
    let mut worst = 0.0_f64;
    for _ in 0..120 {
        let from = Instant::now();
        desk.rt.wheel(x + w / 2.0, y + h / 2.0, 400.0);
        desk.rt.frame(1.0 / 60.0);
        worst = worst.max(from.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(!desk.there("post-2000"), "it scrolled");
    let drawn = desk.rt.elements().iter().filter(|one| one.key.as_deref().is_some_and(|key| key.starts_with("post-"))).count();
    assert!(drawn < 120, "{drawn} posts are built, not those near what is seen alone");
    // read by hand from an optimised build: a debug one, on a computer at work, has no time worth holding it to
    eprintln!("the slowest of 120 frames took {worst:.1} ms");
}

#[test]
fn a_device_is_only_offered_what_it_may_do() {
    let mut members = waiting_for_a_go();
    members[1] = member("dev", "interrupted", json!({}));
    let mut desk = Desk::new(WIDE, run(&members, &[], json!({})));
    let offered = |desk: &Desk| [own("halt"), "message".to_owned(), own("ask-next")].iter().map(|key| desk.there(key)).collect::<Vec<_>>();
    assert_eq!(offered(&desk), [true; 3]);
    let sessions: Vec<Value> = ["lead", "scout", "dev", "qa"].iter().map(|id| session(id, id, json!({}))).collect();
    let device = json!({ "id": "phone", "name": "Phone", "scope": { "messages": ["approveTeamMember"], "preferences": [], "full": false } });
    desk.hears(json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en" }, "device": device }));
    desk.runs(run(&members, &[], json!({})));
    // the go stays: it may give it
    assert_eq!(offered(&desk), [false; 3]);
    assert!(desk.there(&own("go")));
}

#[test]
fn what_is_quick_to_know_is_said_beside_the_crew() {
    let link = json!({ "url": "https://github.com/made/up/pull/12", "number": 12, "repo": "made/up", "title": "The total", "state": "open", "watched": true });
    let lead = session("lead", "lead", json!({ "worktree": { "branch": "feat/total", "base": "main", "path": "/work", "home": "/work" } }));
    let mut desk = Desk::of(WIDE, run(&at_work(), &[], json!({})), &[lead, session("dev", "dev", json!({ "pullRequests": [link] }))]);
    assert!(desk.there(&own("room-branch")) && desk.there("room-pr-dev-trigger") && !desk.there(&own("room-changes")));
    let file = json!({ "path": "a.ts", "status": "modified", "added": 3, "removed": 1, "binary": false, "patch": "" });
    desk.hears(json!({ "t": "changes", "sessionId": "lead", "changes": { "ok": true, "files": [file], "added": 3, "removed": 1, "touched": 1 } }));
    desk.press(&own("room-changes"));
    assert_eq!(desk.rt.state.state.desk.ui().panel("lead"), PanelView::Changes);
    desk.press("room-pr-dev-trigger");
    desk.shows("The total");
}

#[test]
fn a_pull_request_behind_more_opens_and_goes_back_to_the_list() {
    let pull = |number: u64, title: &str| json!([{ "url": format!("https://github.com/made/up/pull/{number}"), "number": number, "repo": "made/up", "title": title, "state": "open", "watched": true }]);
    let lead = session("lead", "lead", json!({ "worktree": { "branch": "feat/total", "base": "main", "path": "/work", "home": "/work" } }));
    let others = [lead, session("dev", "dev", json!({ "pullRequests": pull(12, "The total") })), session("scout", "scout", json!({ "pullRequests": pull(13, "The plan") }))];
    let solo = json!({ "id": "solo", "name": "solo", "cwd": "/work", "state": "wait", "createdAt": 1, "turns": 1 });
    let mut desk = Desk::of(WIDE, run(&at_work(), &[], json!({})), &[others.to_vec(), vec![solo]].concat());
    // another window beside: the chips after the first are folded
    desk.rt.update(|app, tx| app.show_beside("solo", tx));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.focus("lead")));
    desk.draw();
    assert!(!desk.there("room-pr-dev-trigger"));
    desk.press(&own("room-more-chips"));
    desk.press("room-pr-dev-trigger");
    desk.shows("The total");
    desk.press("room-pr-dev-unwatch-12");
    assert_eq!(desk.said(), [json!({ "t": "pullRequest", "sessionId": "dev", "url": "https://github.com/made/up/pull/12", "watched": false })]);
    desk.key(Key::Escape);
    desk.hides("The total");
    assert!(desk.there("room-pr-scout-trigger"), "back to the list");
    desk.key(Key::Escape);
    assert!(!desk.there("room-pr-scout-trigger"));
}

#[test]
fn a_dialog_in_another_window_leaves_the_keys_here_and_goes_with_its_window() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[post(1, "say", json!({ "from": "scout", "text": "Hello" }))], json!({})));
    let window = "session:scout";
    desk.rt.update(move |app, tx| {
        app.act(tx, |desk| desk.note_out(window, true));
        app.room.asked = Some(super::Over { run: RUN.to_owned(), window: Some(window.to_owned()), what: super::Asked::Keys(Box::default()) });
    });
    desk.draw();
    desk.key(Key::Command('f'));
    assert!(desk.there(&own("search")));
    desk.key(Key::Escape);
    assert!(!desk.there(&own("search")));
    assert!(desk.rt.state.room.asked.is_some(), "it is still open over there");
    desk.rt.update(move |app, tx| app.act(tx, |desk| desk.note_out(window, false)));
    assert!(desk.rt.state.room.asked.is_none(), "with what was typed in it");
}

#[test]
fn the_search_marks_what_a_script_wrote() {
    let lines = |word: &str| (0..60).map(|at| if at == 40 { format!("{word} here") } else { format!("line {at}") }).collect::<Vec<_>>().join("\n");
    let mut members = waiting_for_a_go();
    // its last run is told with how it ended, from its output as it came
    let last = format!("\n{}\n", lines("needle"));
    members[3]["script"]["output"] = json!(last);
    let feed = [post(1, "say", json!({ "from": "checks", "text": lines("thimble") })), post(2, "say", json!({ "from": "checks", "text": last.trim() }))];
    let mut desk = Desk::new(WIDE, run(&members, &feed, json!({})));
    for word in ["needle", "thimble"] {
        desk.key(Key::Command('f'));
        for letter in word.chars() {
            desk.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
            desk.wait();
        }
        desk.shows("1 of 1");
        let feed = desk.rect(&own("feed"));
        let (_, y) = desk.rt.find("found").unwrap_or_else(|| panic!("{word} is not marked"));
        assert!((feed[1]..feed[1] + feed[3]).contains(&y), "{word} is out of sight at {y}");
        desk.key(Key::Escape);
    }
}

/// A picture of a few points, as a file of a folder of its own.
fn shot(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("atrium-room-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("shot.png");
    std::fs::write(&file, ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap().png()).unwrap();
    file
}

impl Desk {
    /// The thumbnails waiting in the box, once `count` of them are ready: a picture is read on a thread of its own.
    fn pictures(&mut self, count: usize) {
        let end = Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.draw();
            let there = self.rt.elements().iter().filter(|one| !one.exiting && one.key.as_deref().is_some_and(|key| key.starts_with("file-off-"))).count();
            if there == count {
                return;
            }
            assert!(Instant::now() < end, "{there} pictures, not {count}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The lines of the list over the field.
    fn offered(&self) -> Vec<String> {
        fn walk(node: &Value, lines: &mut Vec<String>) {
            if node["role"] == "list-box-option" {
                lines.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, lines));
        }
        let mut lines = vec![];
        walk(&serde_json::from_str(&self.tree()).expect("a tree"), &mut lines);
        lines
    }
}

#[test]
fn what_is_dropped_on_the_group_box_is_shown_and_goes_with_the_message() {
    let file = shot("drop");
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    let field = desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("message")).expect("the field").path;
    let at = desk.rt.find(&field);
    desk.rt.drop_files(vec![file.clone()], at);
    desk.pictures(1);
    desk.press("message");
    desk.types("look");
    desk.press(&own("send"));
    let sent = desk.said();
    assert_eq!((sent[0]["text"].as_str(), sent[0]["images"].as_array().map(Vec::len)), (Some("look"), Some(1)), "{sent:?}");
    desk.pictures(0);
    // one that cannot leave keeps its words and its picture
    desk.rt.drop_files(vec![file.clone()], at);
    desk.pictures(1);
    desk.press("message");
    desk.types("again");
    desk.cut();
    desk.key(Key::Enter);
    assert!(desk.said().is_empty());
    desk.pictures(1);
    assert_eq!(desk.rt.state.message_box.text(RUN), "again");
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn a_picture_pasted_in_the_group_box_is_attached_and_its_plus_does_what_a_sessions_does() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.press("message");
    desk.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap()));
    desk.pictures(1);
    let plus = format!("add-{RUN}-trigger");
    desk.press(&plus);
    assert!(desk.there(&format!("add-{RUN}-files")));
    desk.press(&format!("add-{RUN}-mention"));
    assert_eq!(desk.rt.state.message_box.text(RUN), "@");
    desk.key(Key::Escape);
    desk.press(&plus);
    desk.press(&format!("add-{RUN}-commands"));
    assert_eq!(desk.rt.state.message_box.text(RUN), "/@");
}
#[test]
fn the_group_box_offers_its_agents_after_an_at_and_commands_after_a_slash() {
    let mut desk = Desk::new(WIDE, run(&at_work(), &[], json!({})));
    desk.hears(json!({ "t": "commands", "commands": [{ "name": "review" }] }));
    desk.press("message");
    desk.types("@Buil");
    assert_eq!(desk.offered().len(), 1, "{:?}", desk.offered());
    assert!(desk.offered()[0].starts_with("@Builder"), "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(desk.rt.state.message_box.text(RUN), "@Builder ");
    desk.types("/rev");
    assert_eq!(desk.offered().len(), 1, "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(desk.rt.state.message_box.text(RUN), "@Builder /review ");
}
