//! The questions of two sessions, one under the other as side by side in the window, on news the test gives. What is
//! answered is read as it would leave.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::protocol;

use super::{KeyRows, Questions, hear_limits, secret_rows};
use crate::theme::sizes;
use crate::{Panel, Snowkite};

thread_local! {
    /// it only moves when a test says so: a slow machine changes nothing
    static CLOCK: Cell<Instant> = Cell::new(Instant::now());
}

pub(super) fn clock() -> Instant {
    CLOCK.get()
}

/// For the tests of the other screens that show a request: time goes by for its buttons.
pub(crate) fn pass(seconds: f64) {
    CLOCK.set(CLOCK.get() + Duration::from_secs_f64(seconds));
}

/// What is written as an answer of one's own to the question at this place, of what the session asks.
pub(crate) fn own_answer(app: &Snowkite, id: &str, at: usize) -> String {
    let asked = &app.questions.asked[id];
    let question = &super::prompt(app, id, &asked.request).expect("a request").questions.as_ref().expect("questions")[at].question;
    asked.other.get(question).map(|edit| edit.text.clone()).unwrap_or_default()
}

thread_local! {
    /// the session that shows, none for both
    static SHOWN: Cell<Option<&'static str>> = const { Cell::new(None) };
}

const KEY: &str = "sk-made-up-1234567890";

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    col()
        .w_full()
        .h_full()
        .gap(8.0)
        .children(
            ["a", "b"]
                .into_iter()
                .filter(|id| SHOWN.get().is_none_or(|shown| shown == *id))
                .map(|id| col().key(format!("s-{id}")).w_full().child(Questions::of(app, id, cx)))
                .collect::<Vec<_>>(),
        )
        .child(secret_rows(app, "mod", cx))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, one) in more.as_object().expect("fields") {
        value[key] = one.clone();
    }
    value
}

fn session(id: &str, asks: &[Value]) -> Value {
    json!({ "id": id, "name": id, "title": format!("Task {id}"), "state": if asks.is_empty() { "work" } else { "perm" }, "cwd": "/w/garden", "permissions": asks })
}

fn command(request: &str, detail: &str, more: Value) -> Value {
    with(json!({ "requestId": request, "who": "chef", "tool": "Bash", "detail": detail, "canAlways": false }), more)
}

impl super::Questions {
    /// The lines of the command of a session that are still to be scrolled to.
    pub(crate) fn below(&self, id: &str) -> usize {
        self.asked.get(id).map_or(0, |asked| asked.below)
    }
}

fn question(text: &str, header: &str, labels: &[&str], several: bool) -> Value {
    let options: Vec<Value> = labels.iter().map(|label| json!({ "label": label, "description": format!("about {label}") })).collect();
    json!({ "question": text, "header": header, "options": options, "multiSelect": several })
}

fn questions(request: &str, list: &[Value]) -> Value {
    command(request, "", json!({ "tool": "AskUserQuestion", "questions": list }))
}

fn keys(names: &[&str], card: Value) -> Value {
    command("k1", "to read the tickets", json!({ "tool": "os-secret", "secrets": names, "keys": card }))
}

impl Bench {
    fn new(sessions: &[Value]) -> Self {
        Self::greeted(json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en" } }))
    }

    fn greeted(hello: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let size = (900., 1400.);
        let mut spec = AppSpec::<Snowkite>::without_init("Questions", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, waiting, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent };
        bench.says(hello);
        bench
    }

    /// Asked, and long enough ago for its buttons to answer.
    fn asked_by(sessions: &[Value]) -> Self {
        let mut bench = Self::new(sessions);
        bench.pass(0.5);
        bench
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    /// Time goes by, for what waits here.
    fn pass(&mut self, seconds: f64) {
        pass(seconds);
        self.draw();
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn told(&mut self, session: Value) {
        self.says(json!({ "t": "session", "session": session }));
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    fn press(&mut self, role: &str, name: &str) {
        if let Err(why) = self.rt.try_click_by_role(role, name) {
            panic!("{why}");
        }
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    fn paste(&mut self, words: &str) {
        self.rt.paste(words);
        self.draw();
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().contains(serde_json::to_string(words).expect("words").trim_matches('"'))
    }

    fn has(&self, role: &str, name: &str) -> bool {
        !self.rt.find_all_by_role(role, name).is_empty()
    }

    /// Whether a button answers: a disabled one is there and does nothing.
    fn off(&self, name: &str) -> bool {
        fn walk(node: &Value, name: &str) -> Option<bool> {
            if node["role"] == "button" && node["name"] == name {
                return Some(node["states"].as_array().is_some_and(|states| states.contains(&json!("disabled"))));
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, name))
        }
        let tree: Value = serde_json::from_str(&self.tree()).expect("a tree");
        walk(&tree, name).unwrap_or_else(|| panic!("no button {name:?} in {tree:#}"))
    }

    /// What was answered since the last time.
    fn answered(&self) -> Vec<Value> {
        const ANSWERS: [&str; 5] = ["answer", "reply", "secrets", "forgetSecrets", "limitAnswer"];
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| ANSWERS.iter().any(|kind| message["t"] == *kind)).collect()
    }
}

/// The guard every answer of the window shares is on the real clock.
fn past_the_shared_guard() {
    std::thread::sleep(Duration::from_millis(420));
}

#[test]
fn a_command_is_shown_whole_however_long() {
    let long = format!("echo {} && rm -r build", "x".repeat(10_000));
    let bench = Bench::new(&[session("a", &[command("r1", &long, json!({}))])]);
    assert!(bench.reads(&long));
    assert!(bench.has("group", "Permission requested for Bash"));
}

#[test]
fn a_prompt_that_just_appeared_answers_neither_enter_nor_a_click() {
    let mut bench = Bench::new(&[session("a", &[command("r1", "rm -r build", json!({}))])]);
    assert!(bench.off("Allow") && bench.off("Deny"));
    bench.key(Key::Enter);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    let [x, y, w, h] = bench.rt.presented("ask-a-allow").expect("the button").0;
    bench.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    bench.rt.pointer_up(x + w / 2.0, y + h / 2.0);
    bench.draw();
    assert!(bench.answered().is_empty());
    // nobody touches the window: it wakes by itself for its buttons
    assert!(bench.rt.next_wake().is_some_and(|wake| wake <= Duration::from_millis(400)));

    bench.pass(0.5);
    bench.press("button", "Allow");
    assert_eq!(bench.answered(), [json!({ "t": "answer", "sessionId": "a", "requestId": "r1", "decision": "allow" })]);
}

#[test]
fn a_request_put_aside_is_one_line_and_keeps_what_was_chosen() {
    let asks = |request: &str| session("a", &[questions(request, &[question("Which colors?", "", &["Red", "Blue"], true)])]);
    let mut bench = Bench::asked_by(&[asks("q1")]);
    bench.click("ask-a-option-1");
    bench.click("fold-q1");
    let [_, _, _, tall] = bench.rt.presented("s-a").expect("the line").0;
    assert!(tall <= 40.0 && bench.reads("Which colors?") && !bench.reads("about Red"), "{tall}");
    bench.key(Key::Text("1".into()));
    assert!(bench.answered().is_empty());
    bench.click("unfold-q1");
    bench.pass(0.5);
    bench.click("ask-a-send");
    assert!(bench.answered()[0].to_string().contains("Blue"));
    bench.click("fold-q1");
    bench.told(asks("q2"));
    assert!(bench.reads("about Red"));
}

#[test]
fn a_double_click_does_not_answer_the_request_that_follows() {
    let next = command("r2", "git push", json!({}));
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "ls", json!({})), next.clone()])]);
    assert!(bench.reads("and 1 more waiting"));
    bench.press("button", "Allow");
    bench.told(session("a", &[next]));
    assert!(bench.reads("git push") && bench.off("Allow"));
    let [x, y, w, h] = bench.rt.presented("ask-a-allow").expect("the button").0;
    bench.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    bench.rt.pointer_up(x + w / 2.0, y + h / 2.0);
    bench.draw();
    let answers = bench.answered();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["requestId"], "r1");
}

#[test]
fn two_questions_at_once_are_each_answered_to_their_own_session() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "ls", json!({}))]), session("b", &[command("r2", "pwd", json!({ "canAlways": true }))])]);
    bench.click("ask-b-always");
    past_the_shared_guard();
    bench.click("ask-a-deny");
    assert_eq!(
        bench.answered(),
        [json!({ "t": "answer", "sessionId": "b", "requestId": "r2", "decision": "always" }), json!({ "t": "answer", "sessionId": "a", "requestId": "r1", "decision": "deny" })]
    );
}

#[test]
fn an_answer_the_server_refuses_brings_the_buttons_back() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "ls", json!({}))])]);
    bench.press("button", "Deny");
    assert_eq!(bench.answered().len(), 1);
    assert!(bench.off("Allow") && bench.off("Deny"));
    assert!(bench.rt.next_wake().is_some_and(|wake| wake <= Duration::from_secs(3)));
    bench.pass(3.1);
    assert!(!bench.off("Allow"));
    past_the_shared_guard();
    bench.press("button", "Allow");
    assert_eq!(bench.answered()[0]["decision"], "allow");
}

#[test]
fn an_answer_that_cannot_leave_is_said_and_can_be_given_again() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "ls", json!({}))])]);
    bench.up.store(false, Ordering::SeqCst);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    bench.press("button", "Allow");
    assert!(bench.answered().is_empty());
    assert_eq!(bench.rt.state.state.desk.ui().toasts.len(), 1);
    assert!(!bench.off("Allow"), "nothing left: nothing to wait for");
}

#[test]
fn always_is_offered_with_what_it_allows_only_when_it_can() {
    let bench = Bench::new(&[
        session("a", &[command("r1", "npm test", json!({ "canAlways": true, "always": ["Bash(npm test:*)", "Read"] }))]),
        session("b", &[command("r2", "ls", json!({}))]),
    ]);
    assert_eq!(bench.rt.find_all_by_role("button", "Always this session").len(), 1);
    assert!(bench.reads("“Always” allows, until this session ends: Bash(npm test:*); Read."));
}

#[test]
fn a_permission_says_why_it_is_asked() {
    let bench = Bench::new(&[session("a", &[command("r1", "x", json!({ "tool": "mcp__open-space__switch_browser", "reason": "To sign in", "cause": "Rule: ask" }))])]);
    assert!(bench.has("group", "Permission requested for Switch browser"));
    assert!(bench.reads("To sign in") && bench.reads("Rule: ask"));
}

#[test]
fn a_change_of_a_file_shows_its_lines_and_all_of_them_on_demand() {
    let lines: Vec<String> = (0..50).map(|line| format!("+let line_{line} = {line};")).collect();
    let diff = json!({ "path": "/w/garden/a.rs", "created": false, "added": 50, "removed": 0, "hunks": [{ "oldStart": 1, "newStart": 1, "lines": lines }], "truncated": true });
    let mut bench = Bench::new(&[session("a", &[command("r1", "/w/garden/a.rs", json!({ "tool": "Edit", "diff": diff }))])]);
    assert!(bench.reads("Update(/w/garden/a.rs)"));
    assert!(bench.reads("line_39") && !bench.reads("line_40"));
    assert!(bench.reads("The rest of this diff is not kept."));
    bench.press("button", "… +10 lines (show all)");
    assert!(bench.reads("line_49"));
    bench.press("button", "Fold");
    assert!(!bench.reads("line_49"));
}

#[test]
fn one_question_is_answered_with_its_choice() {
    let mut bench = Bench::asked_by(&[session("a", &[questions("q1", &[question("Which one?", "Pick", &["Red", "Blue"], false)])])]);
    assert!(bench.has("form", "Questions from the session"));
    assert!(bench.reads("Task a asks you") && bench.reads("Which one?") && bench.reads("about Red"));
    assert!(bench.off("Answer"));
    bench.press("button", "Blue");
    assert!(bench.answered().is_empty(), "a choice is not an answer yet");
    bench.press("button", "Answer");
    assert_eq!(bench.answered(), [json!({ "t": "reply", "sessionId": "a", "requestId": "q1", "answers": { "Which one?": "Blue" } })]);
}

/// On a French keyboard the digits of the top row need Shift; Cmd, Ctrl and Alt are other shortcuts.
#[test]
fn a_digit_typed_with_shift_picks_its_choice() {
    let mut bench = Bench::asked_by(&[session("a", &[questions("q1", &[question("Which one?", "Pick", &["Red", "Blue"], false)])])]);
    for mods in [Mods { cmd: true, ..Mods::default() }, Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() }] {
        bench.rt.key(KeyEvent { key: Key::Text("2".into()), mods });
        bench.draw();
    }
    assert!(bench.off("Answer"), "nothing picked");
    bench.rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::SHIFT });
    bench.draw();
    bench.press("button", "Answer");
    assert_eq!(bench.answered()[0]["answers"], json!({ "Which one?": "Blue" }));
}

#[test]
fn an_answer_of_ones_own_takes_the_place_of_the_choice() {
    let mut bench = Bench::asked_by(&[session("a", &[questions("q1", &[question("Which one?", "Pick", &["Red", "Blue"], false)])])]);
    bench.key(Key::Text("1".into()));
    bench.key(Key::Text("3".into()));
    bench.types("4 greens");
    bench.key(Key::Enter);
    assert_eq!(bench.answered()[0]["answers"], json!({ "Which one?": "4 greens" }), "digits typed there are words");
}

#[test]
fn enter_in_an_answer_of_ones_own_waits_as_the_button_does() {
    let mut bench = Bench::new(&[session("a", &[questions("q1", &[question("Which one?", "Pick", &["Red"], false)])])]);
    bench.key(Key::Text("2".into()));
    bench.types("x");
    bench.key(Key::Enter);
    assert!(bench.answered().is_empty());
}

#[test]
fn several_questions_go_one_by_one_to_their_summary() {
    let list = [question("Colour?", "Colour", &["Red", "Blue"], false), question("Sizes?", "", &["S", "M", "L"], true)];
    let mut bench = Bench::asked_by(&[session("a", &[questions("q1", &list)])]);
    assert!(bench.has("tab", "Colour") && bench.has("tab", "Question 2") && bench.has("tab", "Send"));
    assert!(bench.reads("1 of 2") && bench.off("Previous"));
    bench.press("button", "Red");
    assert!(bench.reads("Colour?"), "the choice stays in view for a moment");
    bench.pass(0.3);
    assert!(bench.reads("Sizes?") && bench.reads("Several choices allowed"));
    bench.press("button", "Next");
    assert!(bench.reads("Your answers") && bench.reads("No answer") && bench.reads("1 question still unanswered"));
    assert!(bench.off("Send answers"));
    bench.key(Key::Left);
    bench.press("button", "S");
    bench.press("button", "L");
    bench.press("button", "M");
    bench.press("button", "L");
    bench.press("tab", "Send");
    assert!(bench.reads("Ready to send") && bench.reads("S, M"));
    bench.press("button", "Send answers");
    assert_eq!(bench.answered()[0]["answers"], json!({ "Colour?": "Red", "Sizes?": "S, M" }));
}

#[test]
fn a_form_of_a_server_can_be_declined() {
    let asks = with(questions("q1", &[question("Which one?", "Pick", &["Red"], false)]), json!({ "tool": "Calendar", "detail": "Pick a day", "declinable": true }));
    let mut bench = Bench::asked_by(&[session("a", &[asks])]);
    assert!(bench.reads("Calendar") && bench.reads("Pick a day"));
    bench.press("button", "Decline");
    assert_eq!(bench.answered(), [json!({ "t": "answer", "sessionId": "a", "requestId": "q1", "decision": "deny" })]);
}

#[test]
fn saved_keys_are_handed_over_once_or_for_good() {
    let card = json!({ "stored": [{ "name": "LINEAR", "scope": "all" }, { "name": "API", "scope": "account", "account": "Work" }], "canAlways": true });
    let mut bench = Bench::asked_by(&[session("a", &[keys(&[], card)])]);
    assert!(bench.reads("The session wants 2 saved keys") && bench.reads("To read the tickets"));
    assert!(bench.reads("LINEAR") && bench.reads("Everywhere") && bench.reads("Account Work"));
    bench.press("button", "Always for this project");
    assert_eq!(bench.answered(), [json!({ "t": "secrets", "sessionId": "a", "requestId": "k1", "entries": [], "stored": ["LINEAR", "API"], "always": true })]);
    bench.pass(3.1);
    bench.press("button", "This time");
    assert_eq!(bench.answered(), [json!({ "t": "secrets", "sessionId": "a", "requestId": "k1", "entries": [], "stored": ["LINEAR", "API"] })]);
    bench.pass(3.1);
    bench.press("button", "Refuse");
    assert_eq!(bench.answered(), [json!({ "t": "answer", "sessionId": "a", "requestId": "k1", "decision": "deny" })]);
}

#[test]
fn a_pasted_key_goes_to_the_server_and_nowhere_else() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [], "canSave": true, "project": "/w/garden" }))])]);
    assert!(bench.off("Give"));
    bench.click("ask-a-keys-0-value");
    bench.paste(KEY);
    assert!(!bench.off("Give"));
    bench.press("button", "Keep TOKEN for");
    bench.press("menuitemradio", "This project");

    let everywhere = |bench: &Bench| {
        let state = &bench.rt.state.state;
        let remembered: String = ["drafts", "layout", "windows"].iter().map(|key| state.remembered(key).to_string()).collect();
        let said = format!("{:?} {:?} {:?}", state.desk.ui(), state.accounts.log_lines(), bench.rt.state.questions);
        format!("{} {remembered} {said}", bench.tree())
    };
    assert!(!everywhere(&bench).contains(KEY));
    bench.press("button", "Give");
    let sent = bench.answered();
    assert_eq!(sent, [json!({ "t": "secrets", "sessionId": "a", "requestId": "k1", "entries": [{ "name": "TOKEN", "value": KEY, "scope": "project" }] })]);
    assert!(!everywhere(&bench).contains(KEY));

    // answered: nothing of it is kept
    bench.told(session("a", &[]));
    assert!(KeyRows::get(&bench.rt.state, "ask-a-keys").is_none() && bench.rt.state.questions.asked.is_empty());
}

#[test]
fn a_typed_key_is_not_read_out_nor_copied() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [] }))])]);
    bench.click("ask-a-keys-0-value");
    bench.types("hunter2");
    assert!(!bench.reads("hunter2"));
    assert!(!format!("{:?}", bench.rt.state.questions).contains("hunter2"));
    bench.key(Key::Enter);
    assert_eq!(bench.answered()[0]["entries"], json!([{ "name": "TOKEN", "value": "hunter2" }]));
}

#[test]
fn a_key_of_several_lines_stays_whole() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["P8"], json!({ "stored": [] }))])]);
    bench.click("ask-a-keys-0-value");
    bench.paste("-----BEGIN-----\r\nabcdef\r\n-----END-----\r\n");
    assert!(bench.reads("3 lines pasted") && !bench.reads("abcdef"));
    assert!(!format!("{:?}", bench.rt.state.questions).contains("abcdef"));
    bench.press("button", "Clear the pasted value");
    assert!(bench.off("Give") && !bench.reads("3 lines pasted"));
    bench.click("ask-a-keys-0-value");
    bench.paste("-----BEGIN-----\r\nabcdef\r\n-----END-----\r\n");
    bench.press("button", "Give");
    assert_eq!(bench.answered()[0]["entries"], json!([{ "name": "P8", "value": "-----BEGIN-----\nabcdef\n-----END-----" }]));
}

#[test]
fn a_block_of_an_env_file_fills_the_rows_at_once() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["ONE", "TWO"], json!({ "stored": [] }))])]);
    bench.click("ask-a-keys-0-value");
    bench.paste("# made up\nexport ONE='first'\nTWO=second\n");
    assert!(!bench.reads("first") && !bench.reads("second"));
    bench.press("button", "Give");
    assert_eq!(bench.answered()[0]["entries"], json!([{ "name": "ONE", "value": "first" }, { "name": "TWO", "value": "second" }]));
}

#[test]
fn a_saved_key_can_be_left_out() {
    let card = json!({ "stored": [{ "name": "LINEAR", "scope": "all" }, { "name": "OTHER", "scope": "project" }] });
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], card)])]);
    assert!(bench.reads("The session asks for 3 keys"));
    bench.press("button", "Do not give LINEAR");
    assert!(bench.has("button", "Give LINEAR"));
    bench.click("ask-a-keys-0-value");
    bench.paste(KEY);
    bench.press("button", "Give");
    assert_eq!(bench.answered()[0]["stored"], json!(["OTHER"]));
}

#[test]
fn a_linked_phone_may_only_refuse_a_key() {
    let mut bench = Bench::new(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [] }))])]);
    bench.says(json!({ "t": "deviceScope", "scope": { "messages": ["answer"], "preferences": [] } }));
    bench.pass(0.5);
    assert!(bench.reads("Keys are given from the computer.") && !bench.has("button", "Give"));
    bench.press("button", "Refuse");
    assert_eq!(bench.answered()[0]["decision"], "deny");
}

fn holding(more: Value) -> Value {
    with(session("a", &[]), more)
}

fn open_keys(bench: &mut Bench, name: &str) {
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_secrets(Some("a"), name)));
    bench.draw();
}

#[test]
fn the_window_of_keys_lists_forgets_and_gives() {
    let mut bench = Bench::new(&[holding(json!({ "secrets": ["ONE", "TWO"], "inheritedSecrets": ["TWO"] }))]);
    open_keys(&mut bench, "NEW");
    assert!(bench.has("dialog", "Keys of Task a") && bench.has("list", "Given to this session") && bench.has("list", "Inherited (project or everywhere)"));
    assert!(bench.off("Add") && !bench.has("button", "Manage in Settings › Keys"), "nothing is kept past the app: nothing to manage");
    bench.press("button", "Forget ONE");
    bench.press("button", "Forget all");
    bench.press("button", snowkite_core::words::t().common.sure.keys_yes);
    assert_eq!(bench.answered(), [json!({ "t": "forgetSecrets", "sessionId": "a", "names": ["ONE"] }), json!({ "t": "forgetSecrets", "sessionId": "a" })]);

    bench.click("session-keys-0-value");
    bench.paste(KEY);
    assert!(!bench.tree().contains(KEY));
    bench.key(Key::Enter);
    assert_eq!(bench.answered(), [json!({ "t": "secrets", "sessionId": "a", "entries": [{ "name": "NEW", "value": KEY }] })]);
    assert!(bench.off("Add") && !bench.reads("NEW"), "the rows start over");
}

#[test]
fn a_key_that_could_not_leave_stays_in_the_window_and_goes_when_it_closes() {
    let mut bench = Bench::new(&[holding(json!({}))]);
    open_keys(&mut bench, "NEW");
    // the name came typed: the value has the keyboard
    bench.paste(KEY);
    bench.up.store(false, Ordering::SeqCst);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    bench.press("button", "Add");
    assert!(bench.answered().is_empty() && !bench.off("Add"));
    bench.click("session-keys-leave");
    assert!(!bench.has("dialog", "Keys of Task a") && KeyRows::get(&bench.rt.state, "session-keys").is_none());
}

#[test]
fn saved_keys_are_managed_in_the_settings() {
    let mut bench = Bench::new(&[holding(json!({}))]);
    bench.says(json!({ "t": "keys", "state": { "storage": "keychain", "keys": [] } }));
    open_keys(&mut bench, "");
    bench.press("button", "Manage in Settings › Keys");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.settings_open && ui.secrets.is_none());
}

#[test]
fn a_place_draws_the_rows_it_gave_and_reads_them() {
    let mut bench = Bench::new(&[]);
    let names = ["ASKED".to_owned()];
    let mut rows = KeyRows::fixed(&names);
    (rows.kept, rows.add_label) = (names.to_vec(), Some("Add a variable".into()));
    rows.hints.insert("ASKED".into(), "Where to find it".into());
    bench.rt.update(|app, _| KeyRows::set(app, "mod", rows));
    bench.draw();
    assert!(bench.reads("Where to find it") && bench.reads("Already saved"));
    bench.press("button", "Add a variable");
    bench.click("mod-1-name");
    bench.types("EXTRA");
    bench.click("mod-1-value");
    bench.types("x");
    let entries = KeyRows::get(&bench.rt.state, "mod").expect("its rows").entries();
    assert_eq!(json!(entries), json!([{ "name": "ASKED", "value": "" }, { "name": "EXTRA", "value": "x" }]));
    bench.press("button", "Remove this row");
    assert_eq!(KeyRows::get(&bench.rt.state, "mod").expect("its rows").entries().len(), 1);
}

fn limited(direction: &str, more: Value) -> Bench {
    let paused = |id: &str| with(session(id, &[]), json!({ "state": "wait", "pausedUntil": 9e15 }));
    let preferences = json!({ "language": "en", "codexWorker": true, "geminiWorker": true });
    let accounts = json!([
        { "id": "", "name": "", "loggedIn": true },
        { "id": "two", "name": "Second", "loggedIn": true },
        { "id": "api", "name": "By key", "loggedIn": true, "api": { "provider": "anthropic" } },
        { "id": "out", "name": "Signed out", "loggedIn": false }
    ]);
    let question = with(json!({ "id": "q1", "account": "", "direction": direction, "resetsAt": null, "sessions": ["a", "b"] }), more);
    let hello = json!({ "t": "hello", "sessions": [paused("a"), paused("b")], "preferences": preferences, "workerStatus": { "codex": "ready", "gemini": "ready" }, "limitQuestions": [question] });
    let mut bench = Bench::greeted(hello.clone());
    bench.says(json!({ "t": "accounts", "accounts": accounts }));
    let hello = protocol::parse(&hello.to_string()).expect("a message");
    bench.rt.update(|app, _| hear_limits(app, &hello));
    bench.draw();
    bench
}

#[test]
fn at_a_limit_the_sessions_ticked_go_on_with_who_is_chosen() {
    let mut bench = limited("away", json!({}));
    assert!(bench.has("complementary", "Claude hit its limit") && bench.reads("2 sessions stopped. Which ones go on?"));
    for name in ["Codex", "Gemini", "Second", "By key", "Wait"] {
        assert!(bench.has("button", name), "{name}");
    }
    assert!(!bench.has("button", "Signed out") && !bench.has("button", "Main account"));
    bench.press("checkbox", "Task b");
    assert!(bench.reads("1 session waits."));
    bench.press("button", "Codex");
    bench.press("button", "By key");
    bench.press("button", "Wait");
    assert_eq!(
        bench.answered(),
        [
            json!({ "t": "limitAnswer", "questionId": "q1", "choice": "codex", "sessions": ["a"] }),
            json!({ "t": "limitAnswer", "questionId": "q1", "choice": "account:api", "sessions": ["a"] }),
            json!({ "t": "limitAnswer", "questionId": "q1", "choice": "wait" })
        ]
    );
    bench.press("checkbox", "Task a");
    assert!(bench.off("Codex") && !bench.off("Wait"));
    // answered elsewhere: the card goes
    let none = protocol::parse(r#"{"t":"limitQuestions","questions":[]}"#).expect("a message");
    bench.rt.update(|app, _| hear_limits(app, &none));
    bench.draw();
    assert!(!bench.has("complementary", "Claude hit its limit"));
}

#[test]
fn one_switched_off_is_not_offered_at_a_limit() {
    let mut bench = limited("away", json!({}));
    bench.says(json!({ "t": "preferences", "preferences": { "language": "en", "codexWorker": true, "geminiWorker": true, "relaysOff": ["codex", "account:two"] } }));
    assert!(!bench.has("button", "Codex") && !bench.has("button", "Second"));
    assert!(bench.has("button", "Go on with Gemini") && bench.has("button", "By key"), "{}", bench.rt.accessibility_json());
}

#[test]
fn an_account_claude_refuses_takes_over_no_session_at_a_limit() {
    let mut bench = limited("away", json!({}));
    let account = |id: &str, name: &str, expired: bool| json!({ "id": id, "name": name, "loggedIn": true, "expired": expired });
    bench.says(json!({ "t": "accounts", "accounts": [account("two", "Second", false), account("three", "Third", true)] }));
    assert!(bench.has("complementary", "Third is signed out") && !bench.has("complementary", "Claude hit its limit"), "one card at a time");
    bench.press("button", "Later");
    assert!(bench.has("complementary", "Claude hit its limit") && bench.has("button", "Second") && !bench.has("button", "Third"));
    bench.says(json!({ "t": "accounts", "accounts": [account("two", "Second", false), account("three", "Third", false)] }));
    assert!(bench.has("button", "Third"));
}

#[test]
fn once_the_limit_resets_they_go_back_or_stay() {
    let mut bench = limited("back", json!({ "agent": "codex" }));
    assert!(bench.has("complementary", "Codex is back") && bench.reads("2 sessions go on with Claude."));
    bench.press("button", "Back to Codex");
    bench.press("button", "Stay on Claude");
    let choices: Vec<Value> = bench.answered().into_iter().map(|message| message["choice"].clone()).collect();
    assert_eq!(choices, ["codex", "stay"]);
}

#[test]
fn nobody_to_take_over_asks_nothing() {
    let mut bench = limited("away", json!({ "agent": "codex" }));
    bench.says(json!({ "t": "workerStatus", "workers": {} }));
    bench.says(json!({ "t": "claude", "claude": { "found": false } }));
    assert!(!bench.reads("hit its limit"));
}

#[test]
fn what_was_typed_and_chosen_outlives_a_cut_with_the_server() {
    let sessions = [
        session("a", &[keys(&["TOKEN"], json!({ "stored": [{ "name": "LINEAR", "scope": "all" }] }))]),
        session("b", &[questions("q1", &[question("Which one?", "Pick", &["Red", "Blue"], false)])]),
    ];
    let mut bench = Bench::asked_by(&sessions);
    bench.press("button", "Do not give LINEAR");
    bench.press("button", "Blue");
    bench.click("ask-a-keys-0-value");
    bench.types("hunter2");
    bench.up.store(false, Ordering::SeqCst);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    bench.press("button", "Give");
    assert!(bench.answered().is_empty());
    bench.up.store(true, Ordering::SeqCst);
    bench.says(json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "en" } }));
    bench.pass(1.0);
    assert!(bench.answered().is_empty(), "nothing leaves by itself");
    bench.press("button", "Give");
    bench.press("button", "Answer");
    let answers = bench.answered();
    assert_eq!(answers[0]["entries"], json!([{ "name": "TOKEN", "value": "hunter2" }]));
    assert_eq!(answers[0].get("stored"), None);
    assert_eq!(answers[1]["answers"], json!({ "Which one?": "Blue" }));
}

#[test]
fn answers_begun_are_there_when_the_user_comes_back_and_forgotten_once_given() {
    let list = [question("Colour?", "Colour", &["Red", "Blue"], false), question("Sizes?", "Sizes", &["S", "M"], true), question("Name?", "Name", &["Ada"], false)];
    let asks = session("a", &[questions("q1", &list)]);
    SHOWN.set(Some("a"));
    let mut bench = Bench::asked_by(&[asks.clone(), session("b", &[])]);
    bench.press("button", "Blue");
    bench.pass(0.3);
    bench.press("button", "M");
    bench.click("ask-a-other");
    bench.types("XL");
    SHOWN.set(Some("b"));
    bench.pass(1.0);
    assert!(!bench.reads("Sizes?"));
    // it says something meanwhile, and the server is cut and back
    bench.told(with(asks.clone(), json!({ "title": "Renamed" })));
    bench.says(json!({ "t": "hello", "sessions": [asks.clone(), session("b", &[])], "preferences": { "language": "en" } }));
    SHOWN.set(Some("a"));
    bench.draw();
    bench.pass(0.5);
    assert!(bench.reads("Sizes?") && bench.reads("2 of 3") && bench.reads("XL"), "where they were: {}", bench.tree());
    bench.press("tab", "Send");
    assert!(bench.reads("Blue") && bench.reads("M, XL") && bench.reads("1 question still unanswered"), "{}", bench.tree());
    assert!(bench.answered().is_empty(), "nothing leaves by itself");
    bench.press("tab", "Name");
    bench.press("button", "Ada");
    bench.pass(0.3);
    bench.press("button", "Send answers");
    assert_eq!(bench.answered()[0]["answers"], json!({ "Colour?": "Blue", "Sizes?": "M, XL", "Name?": "Ada" }));
    bench.told(session("a", &[]));
    bench.told(session("a", &[questions("q2", &list)]));
    bench.pass(0.5);
    assert!(bench.reads("1 of 3") && !bench.reads("XL"), "another request starts anew");
}

#[test]
fn a_request_that_comes_back_on_screen_waits_again() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "ls", json!({}))])]);
    assert!(!bench.off("Allow"));
    bench.rt.update(|app, tx| super::appeared(app, "a", "r1", tx));
    bench.draw();
    assert!(bench.off("Allow"));
}

#[test]
fn a_base64_key_pasted_in_a_value_is_no_name_of_a_key() {
    // made up; what ends one is no `=` of a NAME=value line, on one line or cut in two
    for key in ["q7Zk3mP9xT2vB8nR4wL6yH1cJ5dF0gSaQeUiOpAsDfG=", "Zm9vYmFyMTIzNDU2Nzg5MA==", "Zm9vYmFy=\nMTIzNDU2=="] {
        let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [] }))])]);
        bench.click("ask-a-keys-0-value");
        bench.paste(key);
        assert!(key.split('\n').all(|line| !bench.reads(line.trim_end_matches('='))), "it is on screen as a name");
        bench.press("button", "Give");
        assert_eq!(bench.answered()[0]["entries"], json!([{ "name": "TOKEN", "value": key }]));
    }
}

#[test]
fn a_block_with_an_empty_value_still_fills_the_rows() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["ONE"], json!({ "stored": [] }))])]);
    bench.click("ask-a-keys-0-value");
    bench.paste("ONE=first\nTWO=");
    assert!(bench.reads("TWO") && bench.off("Give"));
}

#[test]
fn the_scope_shown_is_the_scope_sent_whatever_is_around_the_name() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [], "canSave": true, "project": "/w/garden" }))])]);
    bench.click("ask-a-keys-0-value");
    bench.paste("v1");
    bench.click("ask-a-keys-add");
    bench.click("ask-a-keys-1-name");
    bench.types("EXTRA ");
    bench.click("ask-a-keys-1-value");
    bench.paste("v2");
    bench.click("ask-a-keys-1-scope-trigger");
    bench.press("menuitemradio", "Everywhere");
    bench.press("button", "Give");
    assert_eq!(bench.answered()[0]["entries"][1], json!({ "name": "EXTRA", "value": "v2", "scope": "all" }));
}

fn revealed(bench: &Bench) -> bool {
    KeyRows::get(&bench.rt.state, "ask-a-keys").expect("rows").reveals(0)
}

#[test]
fn a_key_shows_only_while_its_eye_is_held() {
    let mut bench = Bench::asked_by(&[session("a", &[keys(&["TOKEN"], json!({ "stored": [] }))])]);
    let eye = "ask-a-keys-0-peek";
    assert!(bench.rt.find(eye).is_none(), "nothing to show");
    bench.click("ask-a-keys-0-value");
    bench.types("hunter2");
    assert!(!revealed(&bench), "hidden by default");
    let (x, y) = bench.rt.find(eye).expect("an eye");
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    bench.draw();
    assert!(revealed(&bench));
    bench.rt.pointer_up(x, y);
    bench.draw();
    assert!(!revealed(&bench), "let go");
    bench.rt.pointer_down(x, y);
    bench.draw();
    bench.rt.pointer_move(x, y + 200.0);
    bench.draw();
    assert!(!revealed(&bench), "the pointer left it");
    bench.rt.pointer_up(x, y + 200.0);
    bench.rt.pointer_move(x, y);
    bench.rt.pointer_down(x, y);
    bench.draw();
    bench.rt.window_focus(false);
    bench.draw();
    assert!(!revealed(&bench), "the window lost the keyboard");
    assert!(bench.answered().is_empty(), "the eye gives nothing");
}

#[test]
fn a_no_can_say_why() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "npm test", json!({}))])]);
    bench.press("button", "Deny and say why");
    bench.types("Use the script");
    bench.key(Key::Enter);
    assert_eq!(bench.answered(), [json!({ "t": "answer", "sessionId": "a", "requestId": "r1", "decision": "deny", "reason": "Use the script" })]);
}

#[test]
fn a_reason_given_up_brings_the_buttons_back() {
    let mut bench = Bench::asked_by(&[session("a", &[command("r1", "npm test", json!({}))])]);
    bench.press("button", "Deny and say why");
    assert!(!bench.has("button", "Allow"));
    bench.types("Use");
    bench.key(Key::Escape);
    assert!(bench.has("button", "Allow") && bench.answered().is_empty());
}
