//! The card beside a row (`RowCard.tsx`): when it comes and goes, on the window's own clock, and what is answered in it.

use super::*;
use crate::screens::questions;

const CARD: &str = "row-card";
const LONG: &str = "The three pages load in half the time, and the tests of the shop are green.";

fn says(id: &str, since: u64, more: Value) -> Value {
    let mut said = session(id, since, json!({ "lastMessage": LONG }));
    for (key, value) in more.as_object().expect("an object") {
        said[key] = value.clone();
    }
    said
}

/// A session that asks to run a command.
fn wants(id: &str) -> Value {
    asks(id, &json!({ "detail": "npm publish" }))
}

/// "a" is open; the others are only in the list.
fn list(others: Vec<Value>) -> Served {
    let mut sessions = vec![session("a", 900, json!({}))];
    sessions.extend(others);
    let mut served = Served::new(sessions, json!({}));
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.show_alone("a")));
    served.settle();
    assert_eq!(served.window.opened(), Some("a"));
    served.asked();
    served
}

impl Served {
    /// The window's clock goes on this many milliseconds.
    fn pass(&mut self, ms: u32) {
        for _ in 0..ms / 10 {
            questions::tests::pass(0.01);
            self.window.rt.frame(0.01);
        }
    }

    fn point(&mut self, x: f32, y: f32) {
        self.window.rt.pointer_move(x, y);
        self.window.rt.frame(0.0);
    }

    /// The pointer comes on a row, this far from its start.
    fn over(&mut self, row: &str, x: f32) {
        let [left, top, _, height] = self.rect(row);
        self.point(left + x, top + height / 2.0);
    }

    fn away(&mut self) {
        self.point(1100.0, 700.0);
    }

    fn carded(&self) -> Option<String> {
        self.window.rt.state.sessions.card.shown().map(str::to_owned)
    }

    /// Points at the row until its card shows, its buttons answering.
    fn opens(&mut self, row: &str, session: &str) {
        self.over(row, 100.0);
        self.pass(900);
        assert_eq!(self.carded().as_deref(), Some(session));
        assert!(self.window.rt.presented(CARD).is_some());
    }

    fn reads(&self, words: &str) -> bool {
        self.window.rt.elements().iter().any(|element| !element.exiting && element.text.as_deref().is_some_and(|text| text.contains(words)))
    }

    fn button(&mut self, name: &str) {
        if let Err(why) = self.window.rt.try_click_by_role_in(CARD, "button", name) {
            panic!("{why}");
        }
    }

    fn all_sent(&mut self) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str(&text).expect("a message")).collect()
    }

    fn of_kind(&mut self, kind: &str) -> Vec<Value> {
        self.settle();
        self.all_sent().into_iter().filter(|message| message["t"] == kind).collect()
    }

    fn focused(&self) -> Option<String> {
        self.window.rt.elements().into_iter().find(|element| element.focused).and_then(|element| element.key)
    }
}

#[test]
fn a_card_comes_after_a_moment_and_goes_with_the_pointer() {
    let mut served = list(vec![wants("b")]);
    served.over("b", 100.0);
    served.pass(280);
    assert_eq!(served.carded(), None);
    served.pass(40);
    assert_eq!(served.carded().as_deref(), Some("b"));
    served.away();
    served.pass(140);
    assert_eq!(served.carded().as_deref(), Some("b"));
    served.pass(40);
    assert_eq!(served.carded(), None);
    assert_eq!(served.window.opened(), Some("a"));
}

#[test]
fn an_agent_that_asks_in_a_pipeline_is_answered_from_its_row() {
    let agent = |id: &str, member: &str| session(id, 100, json!({ "team": { "runId": "r", "teamId": "t", "name": "Release", "member": member } }));
    let run = json!({ "id": "r", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship", "leadSessionId": "l",
        "feed": [{ "id": 1, "at": 2, "kind": "say", "from": "m1", "text": "Half done." }],
        "members": [{ "memberId": "m1", "name": "Builder", "step": "started", "sessionId": "m" }] });
    let mut served = list(vec![agent("m", "m1"), agent("l", "lead")]);
    served.told(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    served.over("run:r", 100.0);
    served.pass(1000);
    assert_eq!(served.carded(), None, "what it said is no reason for a card");

    let mut asking = wants("m");
    (asking["team"], asking["title"]) = (json!({ "runId": "r", "teamId": "t", "name": "Release", "member": "m1" }), json!("Builder of Release"));
    served.told(&json!({ "t": "session", "session": asking }));
    served.away();
    served.pass(200);
    served.opens("run:r", "m");
    assert!(served.reads("Builder of Release"));
}

#[test]
fn a_long_command_says_how_much_of_it_is_below() {
    let long = (0..40).map(|n| format!("npm run step-{n}")).collect::<Vec<_>>().join("\n");
    let mut served = list(vec![asks("b", &json!({ "detail": long }))]);
    served.opens("b", "b");
    let below = |served: &Served| served.window.rt.state.questions.below("b");
    let first = below(&served);
    assert!(first > 10 && served.reads(&(t().composer.permission.lines_below)(first as f64)), "{first}");
    let (x, y) = served.middle("ask-b-detail");
    served.window.rt.wheel(x, y, -5000.0);
    served.pass(1000);
    assert_eq!(below(&served), 0);

    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    assert_eq!(below(&served), 0);
}

#[test]
fn it_says_how_many_other_permissions_wait() {
    let mut asking = wants("b");
    let mut other = asking["permissions"][0].clone();
    other["requestId"] = json!("r-2");
    asking["permissions"].as_array_mut().expect("a list").push(other);
    let mut served = list(vec![asking]);
    served.opens("b", "b");
    assert!(served.reads(&(t().composer.permission.more_pending)(1.0)));
}

#[test]
fn a_pointer_that_only_crosses_a_row_opens_nothing() {
    let mut served = list(vec![wants("b")]);
    served.over("b", 100.0);
    served.pass(200);
    served.away();
    served.pass(1000);
    assert_eq!(served.carded(), None);
}

#[test]
fn it_goes_to_the_next_row_at_once_but_stays_for_a_pointer_that_comes_to_it() {
    let mut served = list(vec![wants("b"), wants("c")]);
    served.opens("b", "b");
    served.over("c", 100.0);
    served.pass(60);
    assert_eq!(served.carded().as_deref(), Some("b"));
    served.pass(40);
    assert_eq!(served.carded().as_deref(), Some("c"));

    // toward the card, over another row
    served.over("b", 110.0);
    served.pass(300);
    assert_eq!(served.carded().as_deref(), Some("c"));
    let [left, top, ..] = served.rect(CARD);
    served.point(left + 40.0, top + 10.0);
    served.pass(2000);
    assert_eq!(served.carded().as_deref(), Some("c"), "the pointer is on it");
    served.away();
    served.pass(200);
    assert_eq!(served.carded(), None);
}

#[test]
fn a_session_that_asks_nothing_has_no_card_nor_one_that_asks_for_a_key() {
    let secret = json!({ "tool": "os-secret", "detail": "to read the tickets", "secrets": ["JIRA_KEY"] });
    let mut served = list(vec![says("b", 500, json!({ "unread": true })), asks("k", &secret)]);
    for row in ["a", "b", "k"] {
        served.over(row, 100.0);
        served.pass(1000);
        assert_eq!(served.carded(), None, "{row}");
        served.away();
        served.pass(200);
    }
}

#[test]
fn one_question_with_one_choice_is_answered_by_the_click_and_opens_nothing() {
    let mut served = list(vec![asks("b", &json!({ "tool": "AskUserQuestion", "questions": [question("Ship it?")] }))]);
    let before = served.focused();
    served.opens("b", "b");
    assert_eq!(served.focused(), before, "it never takes the keyboard by itself");
    served.button("Yes");
    assert_eq!(served.of_kind("reply"), [json!({ "t": "reply", "sessionId": "b", "requestId": "r-b", "answers": { "Ship it?": "Yes" } })]);
    assert_eq!(served.window.opened(), Some("a"));
    // the session goes on: nothing is asked any more
    served.told(&json!({ "t": "session", "session": says("b", 500, json!({ "state": "work" })) }));
    served.pass(100);
    assert_eq!(served.carded(), None);
}

#[test]
fn a_click_too_soon_answers_nothing() {
    let mut served = list(vec![asks("b", &json!({ "tool": "AskUserQuestion", "questions": [question("Ship it?")] }))]);
    served.over("b", 100.0);
    served.pass(350);
    served.button("Yes");
    assert_eq!(served.of_kind("reply"), Vec::<Value>::new());
}

#[test]
fn several_questions_are_answered_one_after_the_other() {
    let mut served = list(vec![asks("b", &json!({ "tool": "AskUserQuestion", "questions": [question("Ship it?"), question("Tell the team?")] }))]);
    served.opens("b", "b");
    served.button("Yes");
    served.pass(300);
    served.button("No");
    served.pass(300);
    assert_eq!(served.of_kind("reply"), Vec::<Value>::new());
    served.button(t().composer.question.send_answers);
    assert_eq!(served.of_kind("reply")[0]["answers"], json!({ "Ship it?": "Yes", "Tell the team?": "No" }));
}

#[test]
fn a_permission_is_refused_or_always_allowed_there() {
    for (name, decision) in [(t().composer.permission.no, "deny"), (t().composer.permission.always, "always")] {
        let mut served = list(vec![asks("b", &json!({ "detail": "npm publish" }))]);
        served.opens("b", "b");
        assert!(served.reads("npm publish"));
        served.button(name);
        assert_eq!(served.of_kind("answer"), [json!({ "t": "answer", "sessionId": "b", "requestId": "r-b", "decision": decision })]);
        assert_eq!(served.window.opened(), Some("a"));
    }
}

#[test]
fn the_keyboard_opens_it_goes_in_it_and_comes_back() {
    let mut served = list(vec![asks("b", &json!({ "tool": "AskUserQuestion", "questions": [question("Ship it?")] })), wants("c")]);
    assert_eq!(served.rows()[..3], ["b", "c", "a"], "what asks comes first");
    served.window.rt.click("a");
    served.settle();
    served.window.rt.update(|_, tx| tx.focus("list", false));
    served.settle();
    served.press(Key::Up);
    served.press(Key::Up);
    assert_eq!(served.window.rt.state.sessions.cursor.as_deref(), Some("b"));
    assert_eq!(served.carded().as_deref(), Some("b"), "at once");
    assert_eq!(served.focused().as_deref(), Some("list"));
    served.pass(1000);
    served.press(Key::Tab);
    served.pass(500);
    assert_eq!(served.carded().as_deref(), Some("b"), "the keyboard in it holds it");
    served.press(Key::Text("2".into()));
    assert_eq!(served.of_kind("reply")[0]["answers"], json!({ "Ship it?": "No" }));

    served.press(Key::Escape);
    assert_eq!((served.carded(), served.focused().as_deref()), (None, Some("list")));
    assert_eq!(served.window.opened(), Some("a"), "Escape closed the card alone");
    // a row without a card takes the one before away
    served.press(Key::Down);
    assert_eq!(served.carded().as_deref(), Some("c"));
    served.press(Key::Down);
    served.pass(200);
    assert_eq!(served.carded(), None);
}

#[test]
fn escape_closes_it_before_anything_else_wherever_the_keyboard_is() {
    let mut served = list(vec![wants("b")]);
    served.told(&json!({ "t": "session", "session": session("a", 900, json!({ "state": "work", "busySince": 900 })) }));
    served.window.rt.update(|_, tx| tx.focus_in("s-a", "message", false));
    served.settle();
    served.opens("b", "b");
    served.all_sent();
    served.press(Key::Escape);
    assert_eq!(served.carded(), None);
    assert_eq!(served.of_kind("interrupt"), Vec::<Value>::new());
    // the pointer is still on the row: it does not come back by itself
    served.over("b", 120.0);
    served.pass(1000);
    assert_eq!(served.carded(), None);
}

#[test]
fn a_scroll_of_the_list_closes_it_and_that_of_the_open_session_does_not() {
    let mut served = list((0..60).map(|n| wants(&format!("n{n}"))).collect());
    served.opens("n1", "n1");
    served.window.rt.wheel(900.0, 400.0, -200.0);
    served.pass(500);
    assert_eq!(served.carded().as_deref(), Some("n1"));
    let (x, y) = served.middle("n1");
    served.window.rt.wheel(x, y, -200.0);
    served.pass(300);
    assert_eq!(served.carded(), None);
    // the arrows that go on past the edge keep it
    served.window.rt.click("n5");
    served.window.rt.update(|_, tx| tx.focus("list", false));
    served.settle();
    for _ in 0..20 {
        served.press(Key::Down);
    }
    served.pass(600);
    assert_eq!(served.carded().as_deref(), Some("n25"));
    let ([_, row, ..], [_, top, _, height]) = (served.rect("n25"), served.rect(CARD));
    assert!((top - row).abs() < 1.0 || top + height >= 780.0, "beside its row: {top}, {row}");
}

#[test]
fn at_the_bottom_of_the_window_it_is_whole_beside_its_row() {
    let long = (0..80).map(|n| format!("Line {n} of what it said.\n\n")).collect::<String>();
    let mut served = list((0..60).map(|n| asks(&format!("n{n}"), &json!({ "detail": long }))).collect());
    let row = served.rows().into_iter().rfind(|row| served.window.rt.presented(row).is_some_and(|shown| shown.0[1] + shown.0[3] <= 790.0)).expect("a row at the bottom");
    served.opens(&row, &row);
    let ([left, _, wide, _], [x, y, w, h]) = (served.rect(&row), served.rect(CARD));
    assert!((x - (left + wide + 8.0)).abs() <= 1.0, "{x} beside {}", left + wide);
    assert!((w - 368.0).abs() < 1.0 && h <= 512.0 && y >= 12.0 && y + h <= 788.5, "{:?}", [x, y, w, h]);
    let [_, allow, _, height] = served.rect(&format!("ask-{row}-allow"));
    assert!(allow > y && allow + height <= y + h, "its buttons are always in sight");
}

#[test]
fn a_click_elsewhere_or_what_covers_the_list_closes_it() {
    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    served.window.rt.click("ask-b-detail");
    served.away();
    served.pass(1000);
    assert_eq!(served.carded().as_deref(), Some("b"), "a click in it holds it");
    served.window.rt.pointer_down(900.0, 300.0);
    served.window.rt.pointer_up(900.0, 300.0);
    served.settle();
    assert_eq!(served.carded(), None);

    served.opens("b", "b");
    served.window.rt.click("b");
    served.settle();
    assert_eq!((served.carded(), served.window.opened()), (None, Some("b")));

    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    served.settle();
    assert_eq!(served.carded(), None);

    // its session goes
    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    served.told(&json!({ "t": "hello", "sessions": [session("a", 900, json!({}))] }));
    assert_eq!(served.carded(), None);
}

#[test]
fn every_control_of_the_card_has_a_name() {
    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    let words = &t().composer.permission;
    assert!(served.window.rt.elements().iter().any(|element| element.key.as_deref() == Some(CARD) && element.label.as_deref() == Some("Title b")));
    for (role, name) in [("button", words.yes), ("button", words.no), ("button", words.always)] {
        assert_eq!(served.window.rt.find_all_by_role_in(CARD, role, name).len(), 1, "{role} {name}");
    }
}

#[test]
fn over_the_title_it_opens_as_over_the_rest_of_the_row() {
    let mut asking = wants("b");
    asking["title"] = json!("A title too long for the list, whatever the width it was dragged to");
    let mut served = list(vec![asking]);
    let [x, y, w, h] = served.rect("b-title");
    served.point(x + w / 2.0, y + h / 2.0);
    served.pass(900);
    assert_eq!(served.carded().as_deref(), Some("b"));
}

#[test]
fn what_is_opened_large_from_it_takes_its_place_and_closes() {
    use crate::screens::shared::media::{Kind, Original, Source, Viewed, open};
    let mut served = list(vec![wants("b")]);
    served.opens("b", "b");
    served.window.rt.update(|app, tx| {
        let film = Viewed {
            name: "film.mp4".into(),
            caption: String::new(),
            kind: Kind::Video,
            source: Source::Server("/files/film".into()),
            original: Original::Itself,
            back: "card-b".into(),
        };
        open(app, film, tx);
    });
    served.pass(100);
    assert_eq!(served.carded(), None);
    served.over("b", 120.0);
    served.pass(900);
    assert_eq!(served.carded(), None, "nor does it come back over what is shown");
    served.window.rt.click("viewer-close");
    served.pass(500);
    assert!(served.window.rt.presented("viewer-close").is_none());
}

#[test]
fn a_mention_is_offered_in_the_conversation_after_the_launcher_is_left_from_its_field() {
    let mut served = list(vec![says("b", 500, json!({ "title": "Vérification b" }))]);
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(snowkite_core::state::desk::NewSessionDraft::default()))));
    served.settle();
    served.window.rt.update(|_, tx| tx.focus(crate::screens::new_session::FIELD, false));
    served.settle();
    served.write("x");
    assert!(crate::screens::new_session::field(&served.window.rt.state).focused);
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.show_alone("a")));
    served.settle();
    served.window.rt.click("field-a");
    served.settle();
    served.write("va voir @Vér");
    served.settle();
    assert!(served.reads("@Vérification b"));
}

/// A name cut by its row runs to its end each time the pointer comes on the row, not the first time only.
#[test]
fn a_long_name_runs_each_time_its_row_is_pointed_at() {
    let mut served = list(vec![says("b", 500, json!({ "title": "The very long name of a session that no list of this window is wide enough to show" }))]);
    let phase = |served: &Served| served.window.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("b-title-words")).expect("its name").loop_phase;
    for time in ["first", "second"] {
        served.over("b", 60.0);
        served.pass(500);
        let early = phase(&served);
        served.pass(1500);
        let later = phase(&served);
        assert!(later.is_some_and(|at| at > 0.0 && at < 1.0) && later != early, "the {time} time: {early:?}, {later:?}");
        served.pass(40_000);
        served.away();
        served.pass(500);
    }
}
