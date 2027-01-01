use std::sync::mpsc::Receiver;
use std::time::Instant;

use rune::Runtime;
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::list::status::Status;
use snowkite_core::words::t;

use super::{KEY, Notch, SHADE, SHOULDER, Scale, Spot, View, WIDEST_EAR, pointed};
use crate::Snowkite;
use crate::testing::Window;

struct Desk {
    window: Window,
    sent: Receiver<String>,
}

fn session(id: &str, state: &str, more: &Value) -> Value {
    let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": null, "cwd": format!("/work/{id}"), "state": state, "turns": 1, "lastSeq": 1, "lastMessage": format!("Last words of {id}.") });
    for (key, value) in more.as_object().expect("an object") {
        session[key] = value.clone();
    }
    session
}

fn asks(id: &str, prompt: &Value) -> Value {
    let mut whole = json!({ "requestId": format!("r-{id}"), "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": false });
    for (key, value) in prompt.as_object().expect("an object") {
        whole[key] = value.clone();
    }
    session(id, "perm", &json!({ "permissions": [whole] }))
}

fn question(options: usize, multi: bool) -> Value {
    let options: Vec<Value> = (0..options).map(|at| json!({ "label": format!("Option {at}"), "description": "" })).collect();
    json!({ "question": "Which one?", "header": "", "options": options, "multiSelect": multi })
}

impl Desk {
    fn new(sessions: &[Value]) -> Self {
        snowkite_core::words::follow(Some("en"));
        let (outbox, _, sent) = Outbox::kept();
        let mut desk = Self { window: Window::new(outbox), sent };
        desk.hears(&json!({ "t": "hello", "onboarded": true, "sessions": sessions, "preferences": { "language": "en", "defaultFolder": "/work/a", "roots": ["/work"] } }));
        desk.window.rt.update(|app, _| {
            app.connected = true;
            app.notch.spot = Some(Spot { center: 600.0, top: 0.0, notch: Some((185.0, 32.0)) });
        });
        desk.settle();
        desk
    }

    fn settle(&mut self) {
        self.window.frame();
        for _ in 0..3 {
            self.there(|other| {
                other.frame(1.0 / 60.0);
                other.settle_all();
                other.frame(1.0);
            });
        }
        self.window.frame();
    }

    fn there<R>(&mut self, act: impl FnOnce(&mut Runtime<Snowkite>) -> R) -> Option<R> {
        self.window.rt.with_window(KEY, act)
    }

    fn hears(&mut self, value: &Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.settle();
    }

    fn becomes(&mut self, session: &Value) {
        self.hears(&json!({ "t": "session", "session": session }));
    }

    fn show(&mut self, view: View) {
        self.window.rt.update(|app, tx| super::show(app, view, tx));
        self.ready();
    }

    /// The moment a request that appeared holds its buttons is over.
    fn ready(&mut self) {
        self.settle();
        self.window.rt.update(|app, _| app.notch.held.clear());
        self.settle();
    }

    fn notch(&self) -> &Notch {
        &self.window.rt.state.notch
    }

    fn has(&mut self, key: &str) -> bool {
        self.there(|other| other.find(key).is_some()).expect("the notch")
    }

    fn says(&mut self, words: &str) -> bool {
        self.there(|other| other.accessibility_json().to_string().contains(words)).expect("the notch")
    }

    fn press(&mut self, key: &str) {
        self.there(|other| {
            let (x, y) = other.find(key).unwrap_or_else(|| panic!("no {key}"));
            other.pointer_down(x, y);
            other.pointer_up(x, y);
        });
        self.settle();
    }

    fn writes(&mut self, of: &str, words: &str) {
        self.window.rt.update(|app, _| app.notch.typed.entry(of.to_owned()).or_default().replace_text(words));
        self.settle();
    }

    fn sent(&self, kind: &str) -> Vec<Value> {
        self.sent.try_iter().map(|message| serde_json::from_str::<Value>(&message).expect("a message")).filter(|message| message["t"] == kind).collect()
    }
}

#[test]
fn a_new_request_shows_by_itself_and_is_allowed_from_there() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    assert_eq!(desk.notch().view, View::Closed);
    desk.becomes(&asks("a", &json!({})));
    assert_eq!(desk.notch().view, View::Ask("a".into()));
    assert!(desk.says("npm test"));
    // a click that was meant for something else answers nothing
    desk.press("notch-allow");
    assert!(desk.sent("answer").is_empty());
    desk.ready();
    desk.press("notch-allow");
    let sent = desk.sent("answer");
    assert_eq!((sent.len(), &sent[0]["requestId"]), (1, &json!("r-a")), "{sent:?}");
    // twice is once
    desk.press("notch-allow");
    assert!(desk.sent("answer").is_empty());
    desk.becomes(&session("a", "work", &json!({})));
    assert_eq!(desk.notch().view, View::Closed);
}

#[test]
fn what_was_there_at_the_start_does_not_jump_out() {
    let mut desk = Desk::new(&[asks("a", &json!({}))]);
    assert_eq!(desk.notch().view, View::Closed);
    let read = desk.window.rt.with_window(super::BEHIND, |other| {
        other.frame(1.0 / 60.0);
        other.accessibility_json().to_string()
    });
    assert!(read.expect("the one behind").contains("1 agent is waiting for you"));
}

#[test]
fn it_opens_by_itself_for_what_the_settings_say() {
    let work = session("a", "work", &json!({ "turns": 1 }));
    let ended = session("a", "wait", &json!({ "turns": 2, "lastSeq": 9 }));
    for (opens, asked, done) in [("never", false, false), ("asks", true, false), ("all", true, true)] {
        let start = || {
            let mut desk = Desk::new(&[session("z", "work", &json!({})), work.clone()]);
            desk.hears(&json!({ "t": "preferences", "onboarded": true, "preferences": { "language": "en", "notch": true, "notchOpens": opens } }));
            desk
        };
        let mut desk = start();
        desk.becomes(&asks("a", &json!({})));
        assert_eq!(desk.notch().view == View::Ask("a".into()), asked, "{opens}");
        let mut desk = start();
        desk.becomes(&ended);
        assert_eq!(desk.notch().view == View::Talk("a".into()), done, "{opens}");
        if done {
            // it closes by itself: nobody read it
            desk.window.rt.update(super::close);
            desk.settle();
            assert!(desk.says("") && super::lines(&desk.window.rt.state).iter().any(|line| line.id == "a"));
        }
    }
}

#[test]
fn closed_it_counts_each_state_and_only_a_pill_leaves_while_the_user_is_in_snowkite() {
    let ended = session("d", "wait", &json!({ "turns": 2, "lastSeq": 9 }));
    let all = [asks("a", &json!({})), session("b", "error", &json!({ "error": "Lost" })), ended, session("e", "work", &json!({})), session("f", "work", &json!({}))];
    let mut desk = Desk::new(&all);
    let behind = |desk: &mut Desk| {
        let read = desk.window.rt.with_window(super::BEHIND, |other| {
            other.frame(1.0 / 60.0);
            (other.accessibility_json().to_string(), other.find("notch-kite").is_some())
        });
        read.expect("the one behind")
    };
    let (read, logo) = behind(&mut desk);
    assert!(logo && read.contains("1 agent is waiting for you, 1 agent stopped, 1 agent is done, 2 agents at work"), "{read}");
    let four = desk.notch().ear;
    // it ends where the notch does, however many it counts
    let [x, _, width, _] = desk.window.rt.with_window(super::BEHIND, |other| other.presented("notch").expect("it").0).unwrap();
    assert_eq!((width, x + width), (185.0 + four, 185.0 + WIDEST_EAR + SHOULDER));
    assert!(four > 100.0 && four < WIDEST_EAR);
    desk.window.rt.window_focus(true);
    desk.settle();
    assert_eq!((desk.notch().ear, behind(&mut desk).1), (four, true));
    desk.window.rt.update(|app, _| app.notch.spot = Some(Spot::at_top(0.0, 0.0, 1200.0)));
    desk.settle();
    assert_eq!((desk.notch().ear, behind(&mut desk).1), (0.0, false));
    desk.window.rt.window_focus(false);
    desk.settle();
    assert_eq!((desk.notch().ear, behind(&mut desk).1), (four, true));
}

#[test]
fn it_stays_closed_while_the_user_is_in_snowkite() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.window.rt.window_focus(true);
    desk.settle();
    desk.becomes(&asks("a", &json!({})));
    assert_eq!(desk.notch().view, View::Closed);
    desk.window.rt.window_focus(false);
    desk.settle();
    desk.becomes(&asks("a", &json!({ "requestId": "another" })));
    assert_eq!(desk.notch().view, View::Ask("a".into()));
}

#[test]
fn it_does_not_open_and_close_by_turns_under_a_still_pointer() {
    let mut desk = Desk::new(&[asks("a", &json!({})), asks("b", &json!({}))]);
    desk.there(|other| {
        other.pointer_move(12.0, 16.0);
        other.frame(1.0 / 60.0);
    });
    desk.settle();
    assert_eq!(desk.notch().view, View::List);
    // its window moved its sides, not the pointer: it is not left at once
    assert!(desk.notch().folds_at.is_none_or(|at| at > Instant::now() + 2 * super::LEFT));
    desk.window.rt.update(super::close);
    for _ in 0..4 {
        desk.window.rt.update(|app, _| app.notch.turns_at = app.notch.turns_at.map(|_| Instant::now()));
        desk.settle();
        assert_eq!(desk.notch().view, View::Closed);
    }
}

#[test]
fn a_request_shows_by_itself_once() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.becomes(&asks("a", &json!({})));
    assert_eq!(desk.notch().view, View::Ask("a".into()));
    desk.window.rt.update(super::close);
    desk.settle();
    desk.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
    desk.becomes(&asks("a", &json!({})));
    assert_eq!(desk.notch().view, View::Closed);
}

#[test]
fn what_the_user_left_in_snowkite_is_no_news() {
    let prompt = |id: &str| json!({ "requestId": id, "who": "chef", "tool": "Bash", "detail": "npm test", "canAlways": false });
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.window.rt.window_focus(true);
    desk.settle();
    desk.becomes(&session("a", "perm", &json!({ "permissions": [prompt("one"), prompt("two")] })));
    desk.window.rt.window_focus(false);
    desk.settle();
    desk.becomes(&session("a", "perm", &json!({ "permissions": [prompt("two")] })));
    assert_eq!(desk.notch().view, View::Closed);
    desk.becomes(&session("a", "perm", &json!({ "permissions": [prompt("three")] })));
    assert_eq!(desk.notch().view, View::Ask("a".into()));
}

#[test]
fn an_end_shows_by_itself_once() {
    let ended = |turns: u32, last: u32| session("a", "wait", &json!({ "turns": turns, "lastSeq": last }));
    let mut desk = Desk::new(&[session("z", "work", &json!({})), session("a", "work", &json!({}))]);
    desk.hears(&json!({ "t": "preferences", "onboarded": true, "preferences": { "language": "en", "notch": true, "notchOpens": "all" } }));
    desk.window.rt.window_focus(true);
    desk.settle();
    desk.becomes(&ended(2, 9));
    desk.window.rt.update(|app, tx| {
        let effects = app.state.mark_seen("a", true);
        app.apply(effects, tx);
    });
    // it ended in the window the user is in: seen at once, it never was news
    desk.window.rt.update(|app, _| app.notch.told.clear());
    desk.window.rt.window_focus(false);
    desk.settle();
    desk.becomes(&ended(2, 10));
    assert_eq!(desk.notch().view, View::Closed);
    desk.becomes(&session("a", "work", &json!({ "turns": 2, "lastSeq": 11 })));
    desk.becomes(&ended(2, 12));
    assert_eq!(desk.notch().view, View::Talk("a".into()));
}

/// What cannot be read whole, or needs more than a click, is never answered from here.
#[test]
fn what_is_long_secret_or_manifold_opens_snowkite() {
    let words = &t().common.notch;
    let long = "x".repeat(400);
    let cases = [
        (json!({ "secrets": ["API_KEY"] }), "wants_keys"),
        (json!({ "detail": long }), "wants_whole"),
        (json!({ "detail": "ls\nrm -rf build" }), "wants_whole"),
        (json!({ "detail": "" }), "wants_whole"),
        (json!({ "tool": "Edit", "detail": "a.rs", "diff": { "path": "a.rs", "hunks": [] } }), "wants_whole"),
        (json!({ "questions": [question(2, true)] }), "wants_several"),
        (json!({ "questions": [question(2, false), question(2, false)] }), "wants_several"),
        (json!({ "questions": [question(5, false)] }), "wants_several"),
    ];
    for (prompt, why) in cases {
        let mut desk = Desk::new(&[asks("a", &prompt)]);
        desk.show(View::Ask("a".into()));
        assert!(desk.has("notch-there") && !desk.has("notch-allow") && !desk.has("notch-option-0"), "{prompt}");
        let said = match why {
            "wants_keys" => "Needs a key",
            "wants_whole" => "read in full",
            _ => "several questions",
        };
        assert!(desk.says(said), "{prompt}");
        desk.press("notch-there");
        assert_eq!(desk.notch().view, View::Closed);
    }
    assert!(!words.open.is_empty());
}

#[test]
fn a_question_is_answered_by_a_choice_or_in_ones_own_words() {
    let asked = asks("a", &json!({ "tool": "AskUserQuestion", "questions": [question(2, false)] }));
    let mut desk = Desk::new(std::slice::from_ref(&asked));
    desk.show(View::Ask("a".into()));
    desk.press("notch-option-1");
    assert!(desk.sent("reply")[0].to_string().contains("Option 1"));

    let mut desk = Desk::new(&[asked]);
    desk.show(View::Ask("a".into()));
    desk.writes("a", "  neither ");
    desk.press("notch-reply-send");
    let sent = desk.sent("reply")[0].to_string();
    assert!(sent.contains("\"neither\""), "{sent}");
}

#[test]
fn a_message_goes_to_the_agent_and_one_that_cannot_leave_stays() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.show(View::List);
    desk.press("notch-row-a");
    assert_eq!(desk.notch().view, View::Talk("a".into()));
    assert!(desk.says("Last words of a."));
    desk.writes("a", "go on");
    desk.press("notch-reply-send");
    assert_eq!(desk.sent("send")[0]["text"], "go on");
    assert_eq!(desk.notch().typed.get("a").map_or("", |edit| &edit.text), "");
    let long = "x".repeat(snowkite_core::state::thread::composer::MAX_TEXT + 1);
    desk.writes("a", &long);
    desk.press("notch-reply-send");
    assert!(desk.sent("send").is_empty());
    assert_eq!(desk.notch().typed["a"].text.len(), long.len());
}

#[test]
fn a_session_starts_in_the_folder_picked() {
    let mut desk = Desk::new(&[session("a", "wait", &json!({})), session("b", "wait", &json!({ "stateSince": 5 }))]);
    desk.show(View::List);
    desk.press("notch-new");
    desk.press("notch-folder-/work/b");
    desk.writes("", "Fix the button");
    desk.press("notch-task-send");
    let sent = desk.sent("create");
    assert_eq!((&sent[0]["options"]["cwd"], &sent[0]["options"]["text"]), (&json!("/work/b"), &json!("Fix the button")), "{sent:?}");
    assert_eq!(desk.notch().view, View::List);
}

#[test]
fn long_names_and_many_agents_stay_inside() {
    let name = "A name that goes on and on and never seems to end, whatever the width it is given".repeat(3);
    let all: Vec<Value> = (0..40).map(|at| session(&format!("s{at}"), "work", &json!({ "name": name, "title": name, "lastMessage": "word ".repeat(400) }))).collect();
    let mut desk = Desk::new(&all);
    desk.show(View::List);
    assert!(desk.says("40 agents at work"));
    assert!((200.0..420.0).contains(&desk.notch().height), "{}", desk.notch().height);
    desk.show(View::Talk("s0".into()));
    assert!((120.0..420.0).contains(&desk.notch().height), "{}", desk.notch().height);
}

#[test]
fn it_opens_under_the_pointer_and_closes_once_left() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    // the middle of the notch, where nothing is drawn while it is closed
    desk.there(|other| {
        assert_eq!(other.presented("notch-whole").map(|(_, opacity)| opacity), Some(0.0));
        let (x, y) = other.find("notch").expect("the notch");
        other.pointer_move(x, y);
        other.frame(1.0 / 60.0);
    });
    desk.settle();
    assert_eq!(desk.notch().view, View::List);
    desk.window.rt.update(|app, tx| {
        pointed(app, false, tx);
        app.notch.folds_at = Some(Instant::now());
    });
    desk.settle();
    assert_eq!(desk.notch().view, View::Closed);
}

#[test]
fn under_the_pointer_it_is_always_the_list_and_a_line_leads_to_its_answer() {
    let secret = asks("b", &json!({ "secrets": ["STRIPE_KEY"] }));
    let mut desk = Desk::new(&[asks("a", &json!({})), secret]);
    desk.window.rt.update(|app, tx| pointed(app, true, tx));
    desk.ready();
    assert_eq!(desk.notch().view, View::List);
    assert!(desk.has("notch-row-a") && desk.has("notch-row-b"));
    desk.press("notch-row-a");
    assert!(desk.has("notch-allow"));
    desk.press("notch-back");
    assert_eq!(desk.notch().view, View::List);
    // nothing to give from here: straight to Snowkite
    desk.press("notch-row-b");
    assert_eq!((&desk.notch().view, desk.window.opened()), (&View::Closed, Some("b")));
}

#[test]
fn it_is_as_large_as_the_settings_say() {
    let all: Vec<Value> = (0..40).map(|at| session(&format!("s{at}"), "work", &json!({}))).collect();
    let mut sizes = vec![];
    for size in ["small", "medium", "large"] {
        let mut desk = Desk::new(&all);
        desk.hears(&json!({ "t": "preferences", "onboarded": true, "preferences": { "language": "en", "notch": true, "notchSize": size } }));
        desk.show(View::List);
        let [_, _, width, height] = desk.there(|other| other.presented("notch").expect("it").0).unwrap();
        sizes.push((width as i32, height as i32));
    }
    assert!(sizes.is_sorted() && sizes[0].0 == 380 && sizes[1].0 == 440 && sizes[2].0 == 540, "{sizes:?}");
    assert!(sizes[0].1 < sizes[1].1 && sizes[1].1 < sizes[2].1, "{sizes:?}");
}

#[test]
fn a_session_that_goes_leaves_nothing_open() {
    let mut desk = Desk::new(&[session("a", "wait", &json!({}))]);
    desk.show(View::Talk("a".into()));
    desk.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!(desk.notch().view, View::Closed);
}

#[test]
fn without_the_server_it_says_so() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.window.rt.update(|app, tx| app.hear(News::Gone, tx));
    desk.show(View::List);
    assert!(desk.says("not answering"));
}

#[test]
fn it_is_round_the_notch_or_a_pill_in_the_middle() {
    let round = Spot::round([0.0, 0.0, 663.0, 32.0], [848.0, 0.0, 664.0, 32.0], 32.0).unwrap();
    assert_eq!(round, Spot { center: 755.5, top: 0.0, notch: Some((185.0, 32.0)) });
    // closed it ends where the notch does, whatever its width: the icons of the menu bar start there
    for ear in [0.0, 38.0, WIDEST_EAR] {
        let ((x, _), (width, _)) = round.frame(round.size(ear, Scale::default()));
        assert_eq!(x + f64::from(width), 848.0, "ear {ear}");
    }
    assert_eq!(round.size(0.0, Scale::default()).0, 185.0);
    assert_eq!(Spot::round([0.0, 0.0, 700.0, 24.0], [700.0, 0.0, 700.0, 24.0], 24.0), None);
    let pill = Spot::at_top(1920.0, 0.0, 1000.0);
    assert_eq!((pill.center, pill.notch), (2420.0, None));
    let ((x, _), (width, _)) = pill.frame((100.0, 30.0));
    assert_eq!((x, width), (2370.0, 100.0));
    let ((x, _), (width, _)) = round.frame((Scale::default().open + 2.0 * SHADE, 300.0));
    assert_eq!(x + f64::from(width) / 2.0, round.center);
}

/// Its window covers no more than what it shows, for the clicks beside it, and its sides only move while it is empty.
#[test]
fn the_window_moves_its_sides_only_while_it_is_empty() {
    let spot = Spot { center: 600.0, top: 0.0, notch: Some((185.0, 32.0)) };
    let mut notch = Notch { ear: 80.0, ..Notch::default() };
    let now = Instant::now();
    let closed = (185.0 + 80.0 + SHOULDER, 32.0);
    assert_eq!((notch.step(spot, now), notch.drawn), (Some(closed), false));
    assert_eq!(notch.step(spot, now), None);

    (notch.view, notch.height) = (View::List, 200.0);
    let open = notch.step(spot, now).expect("a size");
    assert_eq!((open.0, notch.drawn), (Scale::default().open + 2.0 * SHADE, false));
    assert!(open.1 > 200.0 + 32.0);
    let later = now + super::DRAWN;
    assert_eq!((notch.step(spot, later), notch.drawn), (None, true));
    // then as tall as what it shows
    notch.step(spot, later);
    assert_eq!(notch.step(spot, later + super::FOLDS), Some((open.0, 32.0 + 200.0 + SHADE)));

    notch.view = View::Closed;
    let left = later + super::FOLDS;
    assert_eq!((notch.step(spot, left), notch.drawn), (None, true));
    let folded = left + super::FOLDS;
    assert_eq!((notch.step(spot, folded), notch.drawn), (None, false));
    assert_eq!((notch.step(spot, folded + super::DRAWN), notch.drawn), (Some(closed), false));
}

#[test]
fn a_pipeline_is_one_line_with_its_agents_inside() {
    let of = |member: &str, state: &str, more: &Value| {
        let mut one = session(member, state, more);
        one["team"] = json!({ "runId": "run", "teamId": "t", "teamName": "Release", "member": member });
        one
    };
    let sessions = [of("lead", "wait", &json!({})), of("dev", "work", &json!({ "lastMessage": "I write the tests." })), of("qa", "wait", &json!({}))];
    let mut desk = Desk::new(&sessions);
    let run = json!({ "id": "run", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "lead", "leadName": "Lena", "feed": [], "members": [
        { "memberId": "dev", "name": "Builder", "step": "started", "sessionId": "dev" },
        { "memberId": "qa", "name": "Reviewer", "step": "done", "sessionId": "qa" },
        { "memberId": "ship", "name": "Shipper", "step": "waiting", "sessionId": null },
    ] });
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    let all = super::lines(&desk.window.rt.state);
    assert_eq!(all.iter().map(|line| (line.id, line.name)).collect::<Vec<_>>(), [("run", "Release")]);
    assert_eq!((all[0].speaker(), all[0].agents.len()), (Some("Builder"), 4));
    desk.show(View::List);
    assert!(desk.says("Builder: I write the tests."));
    desk.press("notch-row-run");
    assert!(["Lena", "Builder", "Reviewer", "Shipper"].iter().all(|name| desk.says(name)));

    // whoever asks, it stays the same line
    let mut asking = asks("qa", &json!({}));
    asking["team"] = json!({ "runId": "run", "teamId": "t", "teamName": "Release", "member": "qa" });
    desk.becomes(&asking);
    assert_eq!(desk.notch().view, View::Talk("run".into()));
    assert!(desk.has("notch-allow"));
}

#[test]
fn what_the_agents_of_a_pipeline_open_stays_in_its_line() {
    let opened = |id: &str, by: &str, state: &str| session(id, state, &json!({ "spawnedBy": by }));
    let mut lead = session("lead", "wait", &json!({}));
    lead["team"] = json!({ "runId": "run", "teamId": "t", "teamName": "Release", "member": "lead" });
    let sessions = [lead, opened("one", "lead", "work"), opened("two", "one", "work"), session("mine", "work", &json!({})), opened("other", "mine", "work")];
    let mut desk = Desk::new(&sessions);
    let run = json!({ "id": "run", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "lead", "leadName": "Lena", "feed": [], "members": [] });
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    let ids = |desk: &Desk| {
        let mut ids: Vec<String> = super::lines(&desk.window.rt.state).iter().map(|line| line.id.to_owned()).collect();
        ids.sort();
        ids
    };
    assert_eq!(ids(&desk), ["mine", "other", "run"]);
    let state = |desk: &Desk| super::line(&desk.window.rt.state, "run").expect("the run").status;
    assert_eq!(state(&desk), Some(Status::Working));

    // one of them asks: the pipeline does, and it is answered from its line
    let mut asking = asks("two", &json!({}));
    asking["spawnedBy"] = json!("one");
    desk.becomes(&asking);
    assert_eq!((ids(&desk), state(&desk)), (vec!["mine".to_owned(), "other".to_owned(), "run".to_owned()], Some(Status::Permission)));
    desk.show(View::Talk("run".into()));
    assert!(desk.says("Name two") && desk.has("notch-allow"));

    // one that broke says it once nobody works there any more
    let broken = session("two", "error", &json!({ "spawnedBy": "one", "error": "It broke." }));
    desk.becomes(&broken);
    assert_eq!(state(&desk), Some(Status::Working));
    desk.becomes(&opened("one", "lead", "closed"));
    assert_eq!(state(&desk), Some(Status::Error));
    assert_eq!(super::line(&desk.window.rt.state, "run").expect("the run").error(), Some("It broke."));
}

#[test]
fn who_has_nothing_going_on_is_left_out() {
    let idle = session("b", "wait", &json!({ "turns": 0 }));
    let mut desk = Desk::new(&[session("a", "work", &json!({})), idle.clone()]);
    desk.show(View::List);
    assert!(desk.has("notch-row-a") && !desk.has("notch-row-b"));
    let mut desk = Desk::new(&[idle]);
    assert_eq!(desk.notch().ear, 38.0);
    desk.show(View::List);
    assert!(desk.says("No agent at work"));
}

/// What it showed fades: gone at once, it would leave a black box behind.
#[test]
fn what_it_showed_does_not_vanish_at_once() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.show(View::List);
    let open = desk.there(|other| other.presented("notch").expect("it").0[3]).unwrap();
    desk.window.rt.update(super::close);
    let (tall, page) = desk
        .there(|other| {
            other.frame(1.0 / 60.0);
            other.frame(1.0 / 60.0);
            (other.presented("notch").expect("it").0[3], other.accessibility_json().to_string().len())
        })
        .unwrap();
    assert!(tall > 32.0 && tall <= open && page > 0);
    desk.settle();
    assert_eq!(desk.there(|other| other.presented("notch").expect("it").0[3]), Some(32.0));
}

/// One frame after the other, with the pointer that moves in one of them as it does over the real one.
fn glides(desk: &mut Desk, opens: bool, moves_at: usize) -> Vec<[f32; 4]> {
    desk.there(|other| other.update(|app, tx| if opens { pointed(app, true, tx) } else { super::close(app, tx) }));
    let mut seen = vec![];
    for frame in 0..120 {
        desk.window.frame();
        desk.there(|other| {
            if frame == moves_at {
                let (x, y) = other.find("notch").expect("the notch");
                other.pointer_move(x, y);
                other.pointer_move(x + 1.0, y);
            }
            other.frame(1.0 / 60.0);
            seen.push(other.presented("notch").expect("it is drawn").0);
        });
    }
    seen
}

/// The pointer that opens it goes on moving: in the very frame it starts, it stayed as small as closed, all black.
#[test]
fn it_opens_and_closes_whole_whenever_the_pointer_moves() {
    for at in 0..8 {
        let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
        for opens in [true, false, true] {
            let [_, _, width, height] = *glides(&mut desk, opens, if opens { at } else { usize::MAX }).last().expect("a frame");
            let wants = if opens { (Scale::default().open, 32.0 + desk.notch().height) } else { (185.0 + desk.notch().ear, 32.0) };
            assert!((width - wants.0).abs() < 1.0 && (height - wants.1).abs() < 1.0, "moved at {at}, opens {opens}: {width} by {height} instead of {wants:?}");
        }
    }
}

/// A number that comes or goes while it closes moves nothing: it is as wide as it says once it is closed.
#[test]
fn it_closes_without_a_jump_when_its_numbers_change() {
    let mut desk = Desk::new(&[asks("a", &json!({})), session("b", "work", &json!({})), session("c", "error", &json!({ "error": "Cut" }))]);
    glides(&mut desk, true, usize::MAX);
    let message = json!({ "t": "session", "session": session("a", "work", &json!({})) });
    desk.window.rt.update(|app, tx| app.hear(News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message"))), tx));
    let before = desk.there(|other| other.presented("notch").expect("it is drawn").0[2]).expect("the notch");
    let seen = glides(&mut desk, false, usize::MAX);
    assert!((seen[0][2] - before).abs() < 20.0, "{before} then {}", seen[0][2]);
    assert!((seen.last().expect("a frame")[2] - 185.0 - desk.notch().ear).abs() < 1.0);
}

/// The closed one stays behind: nothing of it may stick out, at any size and with every number there is.
#[test]
fn open_it_covers_the_closed_one_at_every_frame() {
    let spot = Spot { center: 600.0, top: 0.0, notch: Some((185.0, 32.0)) };
    for size in ["small", "medium", "large"] {
        for ear in [38.0, 92.0, 150.0, WIDEST_EAR] {
            let notch = Notch { ear, scale: Scale::of(&serde_json::from_value(json!(size)).expect("a size")), ..Notch::default() };
            let closed = notch.shape(spot, 0.0, 32.0);
            for step in 0..=20 {
                let shape = notch.shape(spot, step as f32 / 20.0, 32.0);
                assert!(shape.inward >= 0.0 && shape.inward <= closed.inward + 0.01, "{size}, {ear}: {shape:?}");
                assert!(shape.inward + shape.width >= closed.inward + closed.width - 0.01, "{size}, {ear}: {shape:?} ends before {closed:?}");
            }
        }
    }
}

/// Read at once because it was on the screen, it still says it is done, until it is opened from there or for too long.
#[test]
fn what_ended_stays_done_for_a_while_even_read() {
    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    let mut now = 0.0;
    desk.window.rt.update(|_, tx| now = tx.unix_ms() as f64);
    let ended = |ago: f64| session("a", "wait", &json!({ "turns": 2, "lastSeq": 4, "seenSeq": 4, "stateSince": now - ago }));
    let counts = |desk: &Desk| super::counts(&super::lines(&desk.window.rt.state)).into_iter().map(|(status, count, _)| (status, count)).collect::<Vec<_>>();
    desk.becomes(&ended(1_000.0));
    desk.window.rt.update(|app, tx| {
        let effects = app.state.mark_seen("a", true);
        app.apply(effects, tx);
    });
    desk.settle();
    assert_eq!(counts(&desk), [(Status::Finished, 1)]);
    desk.show(View::Talk("a".into()));
    desk.window.rt.update(super::close);
    desk.settle();
    assert_eq!(counts(&desk), [], "opened from there");

    let mut desk = Desk::new(&[session("a", "work", &json!({}))]);
    desk.becomes(&ended(660_000.0));
    desk.window.rt.update(|app, tx| {
        let effects = app.state.mark_seen("a", true);
        app.apply(effects, tx);
    });
    desk.settle();
    assert_eq!(counts(&desk), [], "too long ago");
}
