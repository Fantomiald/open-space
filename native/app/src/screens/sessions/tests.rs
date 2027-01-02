use crate::testing::{Window, nowhere};
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::words::t;
use std::cell::Cell;
use std::sync::mpsc::Receiver;

mod card;

thread_local! {
    /// The time a test stands still at: two clicks are then right after another however slow the machine is.
    pub(super) static HELD: Cell<Option<f64>> = const { Cell::new(None) };
}

/// A session that waits, all of it read, with what `more` says instead.
fn session(id: &str, since: u64, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": format!("Title {id}"), "state": "wait", "turns": 3, "lastSeq": 5, "seenSeq": 5, "stateSince": since, "createdAt": since, "subagents": [], "permissions": [] });
    for (key, value) in more.as_object().expect("an object") {
        session[key] = value.clone();
    }
    session
}

/// However many sessions a backlog changes, the list is made again once: by the frame that draws it.
#[test]
fn a_backlog_of_sessions_makes_the_list_once_for_the_frame() {
    let mut window = shown(vec![session("a", 1, json!({})), session("b", 2, json!({}))]);
    let told = json!({ "t": "session", "session": session("c", 3, json!({})) });
    let told = snowkite_core::protocol::parse(&told.to_string()).expect("a message");
    window.rt.update(|app, tx| app.hear(News::Message(Box::new(told)), tx));
    assert_eq!(window.rt.state.sessions.lines.len(), 2, "not made while the news is being heard");
    window.frame();
    assert_eq!(window.rt.state.sessions.lines.len(), 3);
}

fn shown(sessions: Vec<Value>) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    window.hears(&json!({ "t": "hello", "sessions": sessions }));
    window
}

fn many(count: u64) -> Vec<Value> {
    (0..count).map(|n| session(&n.to_string(), 10_000 - n, json!({}))).collect()
}

#[test]
fn rows_are_named_and_in_the_order_of_the_browser_page() {
    let window = shown(vec![
        session("old", 100, json!({})),
        session("new", 200, json!({ "title": null })),
        session("works", 50, json!({ "state": "work" })),
        session("sleeps", 900, json!({ "resting": true })),
    ]);
    let states = &t().session.states;
    assert_eq!(
        window.names("list-box-option"),
        [format!("Title works, Name works, {}", states.work), format!("Name new, {}", states.wait), format!("Title old, Name old, {}", states.wait)]
    );
}

#[test]
fn only_the_visible_rows_are_mounted() {
    let window = shown(many(2300));
    let rows = window.names("list-box-option");
    assert!(rows.len() > 5 && rows.len() < 100, "{} rows mounted", rows.len());
    assert_eq!(rows[0], format!("Title 0, Name 0, {}", t().session.states.wait));
}

#[test]
fn the_arrows_then_enter_open_a_conversation() {
    let mut window = shown(many(3));
    assert_eq!(window.opened(), Some("0"));
    window.key(Key::Down, false);
    window.key(Key::Down, false);
    assert_eq!(window.opened(), Some("0"), "nothing opens before Enter");
    window.key(Key::Down, false);
    window.key(Key::Enter, false);
    assert_eq!(window.opened(), Some("2"), "the last row holds the keyboard");
    window.key(Key::Up, false);
    window.key(Key::Enter, false);
    assert_eq!(window.opened(), Some("1"));
}

#[test]
fn the_list_follows_the_keyboard_past_what_is_on_screen() {
    let mut window = shown(many(2300));
    for _ in 0..60 {
        window.key(Key::Down, false);
    }
    window.key(Key::Enter, false);
    assert_eq!(window.opened(), Some("60"));
    assert!(window.names("list-box-option").iter().any(|row| row.starts_with("Title 60, Name 60, ")));
    let [_, top, _, height] = window.rt.presented("60").expect("its row is drawn").0;
    assert!(top >= 0.0 && top + height <= 800.0, "on screen: {top}");
}

#[test]
fn the_keyboard_stays_on_its_session_when_the_list_moves() {
    let mut window = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))]);
    window.key(Key::Down, false);
    // "b" starts to work and goes to the top
    window.hears(&json!({ "t": "session", "session": session("b", 200, json!({ "state": "work", "busySince": 200 })) }));
    window.key(Key::Down, false);
    window.key(Key::Enter, false);
    assert_eq!(window.opened(), Some("a"));
}

#[test]
fn a_click_opens_a_conversation() {
    let mut window = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))]);
    assert_eq!(window.opened(), Some("b"));
    window.rt.click("a");
    assert_eq!(window.opened(), Some("a"));
}

#[test]
fn a_list_with_no_session_takes_the_keys_without_a_word() {
    let mut window = shown(vec![]);
    for key in [Key::Down, Key::Up, Key::Enter] {
        window.key(key, false);
    }
    assert_eq!(window.opened(), None);
    assert!(window.names("list-box-option").is_empty());
}

/// The window with a server of its own: what the window asks of the settings is what they become.
struct Served {
    window: Window,
    sent: Receiver<String>,
    preferences: Value,
}

impl Served {
    fn new(sessions: Vec<Value>, more: Value) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let mut served = Self { window: Window::new(outbox), sent, preferences: json!({}) };
        let mut hello = json!({ "t": "hello", "sessions": sessions });
        for (key, value) in more.as_object().expect("an object") {
            hello[key] = value.clone();
        }
        served.preferences = hello.get("preferences").cloned().unwrap_or(json!({}));
        served.told(&hello);
        served
    }

    fn told(&mut self, message: &Value) {
        let message = snowkite_core::protocol::parse(&message.to_string()).expect("a message");
        self.window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.window.frame();
        }
    }

    /// What was sent since, the settings asked for being those the server then tells.
    fn asked(&mut self) -> Vec<Value> {
        self.settle();
        let sent: Vec<Value> = self.sent.try_iter().map(|text| serde_json::from_str(&text).expect("a message")).collect();
        for message in sent.iter().filter(|message| message["t"] == "preferences") {
            for (key, value) in message["preferences"].as_object().expect("settings") {
                self.preferences[key] = value.clone();
            }
            let told = json!({ "t": "preferences", "preferences": self.preferences });
            self.told(&told);
        }
        // the logs, the changes, the repositories, the tools and the state of the branch are asked by the session's window, and the system's language is told once
        let window = |message: &Value| ["log", "changes", "git", "tools"].iter().any(|kind| message["t"] == *kind) || message["action"] == "refresh";
        sent.into_iter().filter(|message| !window(message) && (message["t"] != "preferences" || message["preferences"].get("language").is_none())).collect()
    }

    fn press(&mut self, key: Key) {
        self.window.key(key, false);
    }

    fn write(&mut self, words: &str) {
        for letter in words.chars() {
            self.window.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.settle();
    }

    fn rows(&self) -> Vec<String> {
        self.window.rt.state.sessions.lines.iter().map(|line| line.key.clone()).collect()
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.window.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0;
        (x + w / 2.0, y + h / 2.0)
    }

    fn drag(&mut self, from: &str, to: &str) {
        let ((x, y), (tx, ty)) = (self.middle(from), self.middle(to));
        self.window.rt.pointer_down(x, y);
        for step in 1..=6 {
            let part = step as f32 / 6.0;
            self.window.rt.pointer_move(x + (tx - x) * part, y + (ty - y) * part);
            self.window.rt.frame(1.0 / 60.0);
        }
        self.window.rt.pointer_up(tx, ty);
        self.settle();
    }

    fn tree(&self) -> String {
        self.window.rt.accessibility_json().to_string()
    }

    /// Opens the menu of the line the arrows are on, and picks the row that says `words` with the keys.
    fn pick(&mut self, path: &[&str]) {
        self.window.key(Key::Function(10), true);
        self.settle();
        self.choose(path);
    }

    /// In the menu that is open.
    fn choose(&mut self, path: &[&str]) {
        for (at, words) in path.iter().enumerate() {
            for turn in 0.. {
                assert!(turn < 30, "{words} is not in the menu: {}", self.tree());
                if self.window.rt.elements().into_iter().any(|element| element.focused && element.label.as_deref() == Some(*words)) {
                    break;
                }
                self.press(Key::Down);
            }
            self.press(if at + 1 < path.len() { Key::Right } else { Key::Enter });
            self.settle();
        }
    }
}

fn sections(placed: Value) -> Value {
    json!({ "preferences": { "listSections": { "sections": [{ "id": "one", "name": "One" }, { "id": "two", "name": "Two" }], "placed": placed } } })
}

fn three() -> Served {
    Served::new(vec![session("a", 300, json!({})), session("b", 200, json!({})), session("c", 100, json!({}))], sections(json!({ "c": "one" })))
}

const START: [&str; 6] = ["a", "b", "section:one", "c", "section:two", "empty:section:two"];

#[test]
fn a_session_dragged_into_another_section_goes_there_and_back() {
    let mut served = three();
    assert_eq!(served.rows(), START);
    served.drag("b", "section:two");
    served.asked();
    assert_eq!(served.rows(), ["a", "section:one", "c", "section:two", "b"]);
    assert_eq!(served.preferences["listSections"]["placed"], json!({ "b": "two", "c": "one" }));
    // onto a session in no section
    served.drag("b", "a");
    served.asked();
    assert_eq!(served.rows(), START);
    assert_eq!(served.window.opened(), Some("a"), "what was carried is not opened");
}

#[test]
fn a_session_goes_into_a_section_and_back_with_the_keys() {
    let mut served = three();
    let words = &t().session;
    served.press(Key::Down);
    served.pick(&[words.detail.file_in, "Two"]);
    served.asked();
    assert_eq!(served.rows(), ["a", "section:one", "c", "section:two", "b"]);
    // the arrows go on from there
    served.press(Key::Up);
    served.press(Key::Down);
    assert_eq!(served.window.rt.state.sessions.cursor.as_deref(), Some("b"));
    served.pick(&[words.detail.file_in, words.list.unsorted]);
    served.asked();
    assert_eq!(served.rows(), START);
}

#[test]
fn a_section_is_dragged_before_another_and_moved_back_with_the_keys() {
    let mut served = three();
    served.drag("section:two", "c");
    served.asked();
    assert_eq!(served.rows(), ["a", "b", "section:two", "empty:section:two", "section:one", "c"]);
    served.press(Key::Down);
    served.press(Key::Down);
    assert_eq!(served.window.rt.state.sessions.cursor.as_deref(), Some("section:two"));
    served.pick(&[t().session.list.section_down]);
    served.asked();
    assert_eq!(served.rows(), START);
}

#[test]
fn a_section_is_sorted_its_own_way_then_like_the_list_again() {
    let named = |id: &str, since: u64, name: &str| session(id, since, json!({ "name": name, "title": name }));
    let all = vec![named("a", 400, "Zoo"), named("b", 300, "Bar"), named("c", 200, "Zoo"), named("d", 100, "Bar")];
    let mut served = Served::new(all, sections(json!({ "c": "one", "d": "one" })));
    let words = &t().session.list;
    let by_state = ["a", "b", "section:one", "c", "d", "section:two", "empty:section:two"];
    assert_eq!(served.rows(), by_state);
    served.press(Key::Down);
    served.press(Key::Down);
    assert_eq!(served.window.rt.state.sessions.cursor.as_deref(), Some("section:one"));
    served.pick(&[words.sort_by, words.sorts.name]);
    assert_eq!(served.rows(), ["a", "b", "section:one", "d", "c", "section:two", "empty:section:two"]);
    assert!(served.there("section:one-sorted") && !served.there("section:two-sorted"), "only the one sorted apart says so");
    served.pick(&[words.sort_by, words.sorts.state]);
    assert!(!served.there("section:one-sorted"), "the same sort as the list is not apart");
    served.pick(&[words.sort_by, &(words.sort_as_list)(words.sorts.state)]);
    assert_eq!(served.rows(), by_state);
}

#[test]
fn a_drag_let_go_elsewhere_or_escaped_moves_nothing() {
    let mut served = three();
    let (x, y) = served.middle("b");
    let (to_x, to_y) = served.middle("section:two");
    served.window.rt.pointer_down(x, y);
    served.window.rt.pointer_move(x, y + 30.0);
    served.window.rt.pointer_move(to_x, to_y);
    served.press(Key::Escape);
    served.window.rt.pointer_up(to_x, to_y);
    assert_eq!(served.asked(), Vec::<Value>::new());
    served.drag("b", "conversation");
    assert_eq!(served.asked(), Vec::<Value>::new());
    assert_eq!((served.rows(), &served.window.rt.state.sessions.carried), (START.map(str::to_owned).to_vec(), &None));
}

#[test]
fn a_section_is_made_named_and_removed() {
    let mut served = Served::new(vec![session("a", 300, json!({}))], json!({}));
    let words = &t().session.list;
    // from the button above the list, reached with the arrows
    served.press(Key::Up);
    served.press(Key::Up);
    served.press(Key::Enter);
    served.settle();
    served.choose(&[words.new_section]);
    served.asked();
    let id = served.preferences["listSections"]["sections"][0]["id"].as_str().expect("a section").to_owned();
    assert_eq!(served.preferences["listSections"]["sections"][0]["name"], words.new_section);
    assert!(served.window.rt.presented("list-name").is_some(), "its name is asked at once");
    served.write("Billing");
    served.press(Key::Enter);
    served.asked();
    assert_eq!(served.preferences["listSections"]["sections"][0]["name"], "Billing");
    assert!(served.window.rt.presented("list-name").is_none());

    served.window.rt.click(&format!("section:{id}"));
    served.settle();
    served.pick(&[words.rename_section]);
    served.write("Invoices");
    served.press(Key::Escape);
    served.asked();
    assert_eq!(served.preferences["listSections"]["sections"][0]["name"], "Billing", "Escape keeps the name of before");

    served.pick(&[words.remove_section]);
    served.asked();
    assert_eq!(served.preferences["listSections"]["sections"][0]["name"], "Billing", "asked once more first");
    served.press(Key::Enter);
    served.settle();
    served.asked();
    assert_eq!(served.preferences["listSections"]["sections"], json!([]));
    assert_eq!(served.rows(), ["a"]);
}

#[test]
fn a_name_being_written_keeps_its_text_when_the_server_speaks() {
    let mut served = three();
    served.pick(&[t().session.detail.rename]);
    served.write("My own");
    served.told(&json!({ "t": "session", "session": session("a", 300, json!({ "title": "Said by the server", "state": "work", "busySince": 1 })) }));
    served.told(&json!({ "t": "session", "session": session("d", 900, json!({})) }));
    served.write(" name");
    served.press(Key::Enter);
    let asked = served.asked();
    assert_eq!(asked, [json!({ "t": "rename", "sessionId": "a", "name": "My own name" })]);
}

#[test]
fn a_name_that_cannot_be_sent_stays_in_its_field() {
    let mut served = three();
    served.pick(&[t().session.detail.rename]);
    served.write("Kept");
    served.window.rt.update(|app, tx| app.hear(News::Gone, tx));
    served.press(Key::Enter);
    assert_eq!(served.asked(), Vec::<Value>::new());
    assert!(served.tree().contains("Kept"), "{}", served.tree());
    served.told(&json!({ "t": "hello", "sessions": [session("a", 300, json!({})), session("b", 200, json!({}))] }));
    served.press(Key::Enter);
    assert!(served.asked().contains(&json!({ "t": "rename", "sessionId": "a", "name": "Kept" })));
}

#[test]
fn the_tree_gives_the_name_the_state_and_the_place_in_the_list() {
    let served = three();
    fn options(node: &Value, found: &mut Vec<Value>) {
        if node["role"] == "list-box-option" {
            found.push(node.clone());
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| options(child, found));
    }
    let mut found = vec![];
    options(&serde_json::from_str(&served.tree()).expect("a tree"), &mut found);
    let c = found.iter().find(|node| node["name"].as_str().is_some_and(|name| name.starts_with("Title c"))).expect("the third session");
    assert_eq!(c["name"], format!("Title c, Name c, {}", t().session.states.wait));
    assert_eq!((&c["position"], &found[0]["position"]), (&json!(3), &json!(1)), "{c}");
    assert!(served.tree().contains(r#""setSize":3"#));
}

fn asks(id: &str, prompt: &Value) -> Value {
    let mut whole = json!({ "requestId": format!("r-{id}"), "who": "chef", "tool": "Bash", "detail": "", "canAlways": true });
    for (key, value) in prompt.as_object().expect("an object") {
        whole[key] = value.clone();
    }
    session(id, 500, json!({ "state": "perm", "permissions": [whole] }))
}

fn question(text: &str) -> Value {
    json!({ "question": text, "header": "", "options": [{ "label": "Yes", "description": "" }, { "label": "No", "description": "" }], "multiSelect": false })
}

impl Served {
    /// The words of what a line asks, none when it asks nothing.
    fn asks(&self, key: &str) -> Option<String> {
        let ours = format!("{key}-asks-text");
        self.window.rt.elements().iter().find(|element| element.key.as_ref() == Some(&ours))?.text.clone()
    }

    /// The words of the buttons under a line.
    fn answers(&self, key: &str) -> Vec<String> {
        let list = &self.window.rt.state;
        super::answers_of(list, key).into_iter().map(|answer| answer.label).collect()
    }

    fn there(&self, key: &str) -> bool {
        self.window.rt.presented(key).is_some()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.window.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
    }

    fn wide(&mut self, width: f32) {
        self.window.rt.update(|app, _| app.sessions.width = Some(width));
        self.settle();
    }
}

fn colors(served: &Served) -> crate::theme::Colors {
    served.window.rt.state.look.theme.colors
}

#[test]
fn a_line_says_what_its_session_asks_and_nothing_else() {
    let mut served = Served::new(
        vec![
            asks("one", &json!({ "tool": "AskUserQuestion", "questions": [question("Which one?")] })),
            asks("two", &json!({ "tool": "AskUserQuestion", "questions": [question("Now?"), question("Where?")] })),
            asks("runs", &json!({ "detail": "npm test\n -- cart" })),
            asks("edits", &json!({ "tool": "Edit", "detail": "src/a.ts" })),
            asks("keys", &json!({ "secrets": ["STRIPE_KEY"] })),
            session("fails", 400, json!({ "state": "error", "lastSeq": 9, "lastMessage": "Refused." })),
            session("done", 300, json!({ "lastSeq": 9, "lastMessage": "It is **done**." })),
            session("read", 200, json!({ "lastMessage": "All read." })),
            session("mute", 100, json!({})),
        ],
        json!({}),
    );
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.show_alone("mute")));
    served.settle();
    let words = &t().session.list;
    let yes_or_no = [t().composer.permission.yes, t().composer.permission.no];
    let c = colors(&served);
    for width in [220.0, 480.0] {
        served.wide(width);
        let asks = |key: &str| served.asks(key).unwrap_or_default();
        assert_eq!(asks("one"), "Which one?");
        assert_eq!(asks("two"), "Now?");
        assert!(served.there("two-asks-more"));
        assert_eq!(asks("runs"), format!("{} npm test -- cart", words.wants_to_run));
        assert_eq!(asks("edits"), format!("{} src/a.ts", words.wants_to_edit));
        assert_eq!(asks("keys"), (words.wants_keys)(&["STRIPE_KEY".to_owned()]));
        for quiet in ["fails", "done", "read", "mute"] {
            assert_eq!(served.asks(quiet), None, "{quiet} says nothing more than its name");
        }
        assert_eq!(served.answers("one"), ["Yes", "No"]);
        assert_eq!(served.answers("two"), [words.answer]);
        assert_eq!(served.answers("runs"), [words.read_and_answer], "on two lines, it is read first");
        assert_eq!(served.answers("edits"), yes_or_no);
        assert!(served.answers("keys").is_empty() && served.answers("read").is_empty());
        for key in ["two", "runs", "keys", "edits"] {
            let ([x, _, w, _], [row, _, whole, _]) = (served.rect(&format!("{key}-asks")), served.rect(key));
            assert!(x + w <= row + whole - 15.0, "{key} at {width}: what it asks stays in its row");
        }
    }
    let ink = |key: &str| served.window.rt.elements().iter().find(|element| element.key.as_deref() == Some(key)).and_then(|element| element.text_color);
    assert_eq!(ink("one-asks-text"), Some(c.permission));
    assert!(served.tree().contains("npm test -- cart") && served.tree().contains("It is done."), "what it asks, or said last, is heard too");
}

/// "a" is open, "b" asks.
fn asked_beside(prompt: &Value) -> Served {
    let start = super::now();
    HELD.set(Some(start));
    let mut served = Served::new(vec![session("a", 900, json!({})), asks("b", prompt)], json!({}));
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.show_alone("a")));
    served.asked();
    served
}

#[test]
fn a_line_is_answered_by_a_click_or_from_the_keyboard() {
    let replies =
        |served: &mut Served| -> Vec<Value> { served.asked().into_iter().filter(|message| ["answer", "reply"].contains(&message["t"].as_str().unwrap_or_default())).collect() };
    let mut served = asked_beside(&json!({ "detail": "npm publish" }));
    let start = super::now();
    served.window.rt.click("b-part-1");
    assert!(replies(&mut served).is_empty(), "a click meant for what was there before answers nothing");
    HELD.set(Some(start + 1000.0));
    served.window.rt.click("b-part-1");
    served.window.rt.click("b-part-1");
    let sent = replies(&mut served);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!((&sent[0]["requestId"], &sent[0]["decision"]), (&json!("r-b"), &json!("allow")));
    assert_eq!(served.window.opened(), Some("a"), "the session is not opened");

    let mut served = asked_beside(&json!({ "tool": "AskUserQuestion", "questions": [question("Which one?")] }));
    HELD.set(Some(start + 3000.0));
    served.window.rt.update(|app, tx| {
        tx.focus("list", true);
        app.sessions.cursor = Some("b".to_owned());
    });
    served.settle();
    for key in [Key::Right, Key::Right, Key::Enter] {
        served.press(key);
    }
    let sent = replies(&mut served);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["answers"], json!({ "Which one?": "No" }));
}

#[test]
fn a_session_that_is_open_is_answered_there() {
    let mut served = asked_beside(&json!({ "detail": "npm publish" }));
    assert_eq!(served.answers("b").len(), 2);
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.show_alone("b")));
    served.settle();
    assert!(served.answers("b").is_empty() && served.asks("b").is_some());
}

fn studio(state: &str) -> Value {
    json!({ "machines": [{ "id": "m", "name": "Studio of the long corridor", "address": "studio.ts.net", "state": state, "addedAt": 1, "platform": "darwin" }] })
}

#[test]
fn a_session_whose_machine_is_away_says_so() {
    let there = vec![session("a", 300, json!({ "machine": "m", "lastMessage": "Halfway." }))];
    let served = Served::new(there.clone(), studio("online"));
    assert!(!served.there("a-offline"));
    let served = Served::new(there, studio("offline"));
    assert!(served.window.rt.presented("a-offline").is_some() && served.tree().contains(&format!("Studio of the long corridor, {}", t().session.machine.offline)));
    assert!(!served.there("a-machine"), "its line names it");
}

/// its name is on hover, and the title takes the room
#[test]
fn a_machine_is_an_icon_and_a_long_title_pushes_nothing_out() {
    let long = "A very long title that no list is wide enough for, however far its edge is dragged to the right of the window";
    let more = json!({ "title": long, "machine": "m", "tags": ["one", "two", "three", "four", "five"] });
    let mut served = Served::new(vec![session("b", 200, more)], studio("online"));
    for width in [220.0, 480.0] {
        served.wide(width);
        let [row, _, wide, _] = served.rect("b");
        let ([title, _, title_wide, _], [machine, _, machine_wide, _], [tags, _, tags_wide, _]) = (served.rect("b-title"), served.rect("b-machine"), served.rect("b-tags"));
        assert!(
            title_wide > 20.0 && title + title_wide <= machine && (machine_wide - crate::theme::sizes::ICON_XS).abs() < 1.0 && machine + machine_wide <= row + wide - 16.0,
            "at {width}"
        );
        assert!(tags + tags_wide <= row + wide - 16.0, "at {width}: the tags stay in the row");
    }
}

#[test]
fn the_machine_of_a_sleeping_session_is_an_icon_too() {
    let mut served = Served::new(vec![session("a", 300, json!({ "resting": true, "machine": "m", "title": "Checkout page of the shop" }))], studio("online"));
    served.window.rt.click("list-rest");
    for width in [220.0, 480.0] {
        served.wide(width);
        assert!((served.rect("a-machine")[2] - crate::theme::sizes::ICON_XS).abs() < 1.0, "{:?}", served.rect("a-machine"));
    }
}

#[test]
fn the_agents_of_a_session_come_right_under_its_name_when_nothing_else_does() {
    let more = |tags: Value| json!({ "state": "work", "tags": tags, "subagents": [{ "id": "s", "name": "Explore", "type": "x" }] });
    let mut served = Served::new(vec![session("a", 300, more(json!([]))), session("b", 200, more(json!(["one"])))], json!({}));
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.keep("listAgents", true.into())));
    served.settle();
    let under = |key: &str, above: &str| served.rect(&format!("{key}-agents"))[1] - (served.rect(above)[1] + served.rect(above)[3]);
    assert!((0.0..=5.0).contains(&under("a", "a-title")), "{}", under("a", "a-title"));
    assert!((0.0..=5.0).contains(&under("b", "b-tags")), "{}", under("b", "b-tags"));
}

#[test]
fn two_tags_are_written_then_how_many_more() {
    let tags = json!({ "tags": ["one", "two", "three", "four", "five"], "suggestedTag": "other" });
    let served = Served::new(vec![session("a", 300, tags), session("b", 200, json!({ "suggestedTag": "maybe" })), session("c", 100, json!({}))], json!({}));
    assert!(served.there("a-tags-0") && served.there("a-tags-1") && !served.there("a-tags-2") && served.there("a-tags-more"));
    assert!(served.window.names("image").contains(&"three, four, five".to_owned()), "{:?}", served.window.names("image"));
    assert!(served.window.names("image").contains(&"maybe ?".to_owned()));
    assert!(served.rect("c")[3] < served.rect("b")[3], "nothing to write: one line");
}

#[test]
fn a_branch_shows_until_a_pull_request_does() {
    let tree =
        json!({ "branch": "os/a", "base": "main", "root": "/w/a", "mainRoot": "/w", "home": "/w", "status": { "ahead": 2, "behind": 0, "files": 0, "dirty": 0, "head": "x" } });
    let links = json!([{ "url": "https://example.test/pull/1", "number": 1, "title": "One", "state": "open", "checks": "none" }]);
    let served = Served::new(vec![session("a", 300, json!({ "worktree": tree })), session("b", 200, json!({ "worktree": tree, "pullRequests": links }))], json!({}));
    let shown = |key: &str| served.window.rt.presented(key).is_some();
    assert_eq!((shown("branch-a-mark"), shown("branch-b-mark"), shown("b-pr")), (true, false, true));
    assert!(served.rect("branch-a-mark")[2] < 20.0, "its icon alone");
}

#[test]
fn a_section_folds_and_says_who_waits_in_it() {
    let mut served = three();
    served.window.rt.click("section:one");
    served.settle();
    assert_eq!(served.rows(), ["a", "b", "section:one", "section:two", "empty:section:two"]);
    served.told(&json!({ "t": "session", "session": session("c", 100, json!({ "lastSeq": 9, "state": "error" })) }));
    assert!(served.tree().contains(&(t().session.list.waiting_count)(1.0)));
    assert_eq!(served.window.rt.state.state.desk.kept("listFolded"), Some(&json!(["section:one"])));
    served.window.rt.click("section:one");
    served.settle();
    assert_eq!(served.rows(), START);
}

#[test]
fn what_waits_under_the_edge_is_said_and_shown() {
    let mut sessions: Vec<Value> = many(60);
    sessions.push(session("last", 1, json!({})));
    let mut served = Served::new(sessions, sections(json!({ "last": "two" })));
    assert!(served.window.rt.presented("list-below").is_some());
    let more = served.window.rt.state.sessions.seen.end;
    assert!(served.tree().contains(&(t().session.list.more_below)((61 + 2 - more - 2) as f64)) || more > 5, "{}", served.tree());
    served.told(&json!({ "t": "session", "session": session("last", 1, json!({ "lastSeq": 9 })) }));
    assert!(served.tree().contains(&(t().session.list.finished_below)(1.0)), "{}", served.tree());
    served.window.rt.click("list-below");
    for _ in 0..60 {
        served.window.rt.frame(1.0 / 60.0);
    }
    served.settle();
    assert!(served.window.rt.presented("last").is_some());
    assert!(served.window.rt.presented("list-below").is_none(), "nothing left under the edge");
}

#[test]
fn what_rests_is_folded_and_only_the_lines_in_sight_are_built() {
    let resting = (0..2300).map(|n| session(&n.to_string(), 10_000 - n, json!({ "resting": true }))).collect();
    let mut served = Served::new(resting, json!({}));
    assert!(served.window.rt.presented("0").is_none());
    served.window.rt.click("list-rest");
    served.settle();
    let rows = served.window.names("list-box-option");
    assert!(rows.len() > 3 && rows.len() < 100, "{}", rows.len());
    assert!(rows[0].starts_with("Title 0, "), "the latest first: {}", rows[0]);
    served.press(Key::Down);
    served.press(Key::Enter);
    assert_eq!(served.window.opened(), Some("0"));
}

#[test]
fn a_session_at_work_is_not_put_to_sleep_with_its_section() {
    let busy = session("b", 200, json!({ "state": "work", "busySince": 200 }));
    let mut served = Served::new(vec![session("a", 300, json!({})), busy, session("c", 100, json!({}))], sections(json!({ "a": "one", "b": "one", "c": "one" })));
    served.window.rt.click("section:one");
    served.settle();
    served.pick(&[t().session.list.rest_all]);
    let asked: Vec<Value> = served.asked().into_iter().filter(|message| message["t"] == "rest").collect();
    assert_eq!(asked.iter().map(|message| message["sessionId"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "c"], "folded or not");
}

#[test]
fn switching_off_asks_first_and_keeps_the_branch_unless_told() {
    let tree =
        json!({ "branch": "os/a", "base": "main", "root": "/w/a", "mainRoot": "/w", "home": "/w", "status": { "ahead": 2, "behind": 0, "files": 0, "dirty": 0, "head": "x" } });
    let mut served = Served::new(vec![session("a", 300, json!({ "worktree": tree })), session("b", 200, json!({}))], json!({}));
    served.pick(&[t().session.detail.switch_off]);
    assert_eq!(served.asked(), Vec::<Value>::new(), "nothing goes before an answer");
    served.press(Key::Escape);
    assert_eq!(served.asked(), Vec::<Value>::new());
    served.pick(&[t().session.detail.switch_off]);
    served.window.rt.click("switch-off-keep");
    assert!(served.asked().contains(&json!({ "t": "forget", "sessionId": "a", "branch": "keep" })));
}

#[test]
fn its_edge_makes_the_list_wider_and_a_double_press_gives_the_width_back() {
    let mut served = three();
    let (x, y) = served.middle("list-resize");
    served.window.rt.pointer_down(x, y);
    served.window.rt.pointer_move(x + 40.0, y);
    served.window.rt.frame(1.0 / 60.0);
    served.window.rt.pointer_move(x + 900.0, y);
    served.window.rt.pointer_up(x + 900.0, y);
    served.settle();
    assert_eq!(super::width(&served.window.rt.state), Some(480.0));
    // it went with the edge
    let (x, y) = served.middle("list-resize");
    served.window.rt.pointer_down(x, y);
    served.window.rt.pointer_up(x, y);
    served.window.rt.pointer_down(x, y);
    served.window.rt.pointer_up(x, y);
    served.settle();
    assert_eq!(super::width(&served.window.rt.state), None);
}

#[test]
fn a_drop_while_the_server_is_away_is_said_and_moves_nothing() {
    let mut served = three();
    served.window.rt.update(|app, tx| app.hear(News::Gone, tx));
    let before = served.window.rt.state.state.desk.ui().toasts.len();
    served.drag("b", "section:two");
    assert_eq!(served.asked(), Vec::<Value>::new());
    assert_eq!(served.rows(), START);
    assert!(served.window.rt.state.state.desk.ui().toasts.len() > before, "it is said");
}

#[test]
fn a_name_whose_session_or_section_goes_leaves_the_keys_to_the_window() {
    let mut served = three();
    served.pick(&[t().session.detail.rename]);
    served.told(&json!({ "t": "forgotten", "sessionId": "a" }));
    served.settle();
    assert_eq!(served.window.rt.state.sessions.naming.of, None);

    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.name_section(Some("one"))));
    served.settle();
    assert!(served.window.rt.presented("list-name").is_some());
    served.told(&json!({ "t": "preferences", "preferences": { "listSections": { "sections": [], "placed": {} } } }));
    served.settle();
    assert_eq!(served.window.rt.state.state.desk.ui().naming_section, None);

    // a section asked of a server that left before it answered
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.name_section(Some("never"))));
    served.window.rt.update(|app, tx| app.hear(News::Gone, tx));
    served.settle();
    assert_eq!(served.window.rt.state.state.desk.ui().naming_section, None);
}

#[test]
fn a_run_is_one_line_opened_on_its_lead_and_given_its_go() {
    let agent = |id: &str, member: &str| session(id, 100, json!({ "team": { "runId": "r", "teamId": "t", "name": "Release", "member": member } }));
    let run = json!({ "id": "r", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship", "leadSessionId": "l", "tags": ["ship"], "members": [
        { "memberId": "m1", "name": "Builder", "step": "started", "sessionId": "m" },
        { "memberId": "m2", "name": "Shipper", "step": "ready" },
    ] });
    let mut served = Served::new(vec![session("a", 900, json!({})), agent("m", "m1"), agent("l", "lead")], json!({}));
    served.told(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    served.settle();
    assert_eq!(served.rows(), ["run:r", "a"], "what asks for a go comes first");
    let names = served.window.names("list-box-option");
    assert!(names[0].starts_with("Release, ") && names[0].contains("Shipper"), "{names:?}");
    served.window.rt.click("run:r");
    served.settle();
    assert_eq!(served.window.opened(), Some("l"));
    HELD.set(Some(super::now() + 1000.0));
    served.press(Key::Right);
    served.press(Key::Enter);
    let asked: Vec<Value> = served.asked().into_iter().filter(|message| message["t"] == "approveTeamMember").collect();
    assert_eq!(asked, [json!({ "t": "approveTeamMember", "runId": "r", "memberId": "m2" })]);
}

#[test]
fn the_menu_of_a_run_renames_it_stops_it_and_switches_it_off() {
    let lead = session("l", 100, json!({ "state": "work", "team": { "runId": "r", "teamId": "t", "name": "Release", "member": "lead" } }));
    let run = json!({ "id": "r", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship", "leadSessionId": "l", "members": [] });
    let mut served = Served::new(vec![lead], json!({}));
    served.told(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    let words = &t().session.detail;
    let of_kind = |served: &mut Served, kind: &str| -> Vec<Value> { served.asked().into_iter().filter(|message| message["t"] == kind).collect() };

    served.press(Key::Down);
    served.pick(&[words.rename]);
    served.write("Ship it");
    served.press(Key::Enter);
    assert_eq!(of_kind(&mut served, "renameTeamRun"), [json!({ "t": "renameTeamRun", "runId": "r", "name": "Ship it" })]);

    served.pick(&[t().teams.run.stop]);
    assert_eq!(of_kind(&mut served, "haltTeamRun"), [json!({ "t": "haltTeamRun", "runId": "r" })]);

    served.pick(&[words.switch_off]);
    assert!(of_kind(&mut served, "forgetTeamRun").is_empty(), "asked first");
    served.window.rt.click("switch-off-r");
    assert_eq!(of_kind(&mut served, "forgetTeamRun"), [json!({ "t": "forgetTeamRun", "runId": "r" })]);
}

#[test]
fn a_run_says_what_the_agent_that_asks_wants_and_its_name() {
    let team = |member: &str| json!({ "runId": "r", "teamId": "t", "name": "Release", "member": member });
    let mut builder = asks("m", &json!({ "detail": "npm publish" }));
    (builder["team"], builder["title"]) = (team("m1"), json!("Builder of Release"));
    let lead = session("l", 100, json!({ "team": team("lead") }));
    let run = |feed: Value| json!({ "id": "r", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship", "leadSessionId": "l", "tags": ["ship"], "feed": feed, "members": [{ "memberId": "m1", "name": "Builder", "step": "started", "sessionId": "m" }] });
    let mut served = Served::new(vec![builder, lead.clone()], json!({}));
    served.told(&json!({ "t": "teams", "state": { "teams": [], "runs": [run(json!([]))] } }));
    served.settle();
    let lead_words: String = t().session.list.wants_to_run.char_indices().map(|(at, c)| if at == 0 { c.to_ascii_lowercase() } else { c }).collect();
    assert_eq!(served.asks("run:r"), Some(format!("Builder of Release: {lead_words} npm publish")));
    assert!(!served.there("run:r-tags"), "what it asks takes the place of the tags");

    // then its tags
    let mut works = session("m", 100, json!({ "state": "work" }));
    works["team"] = team("m1");
    served.told(&json!({ "t": "session", "session": works }));
    served.told(&json!({ "t": "teams", "state": { "teams": [], "runs": [run(json!([{ "id": 1, "at": 2, "kind": "say", "from": "m1", "text": "Half **done**." }]))] } }));
    served.settle();
    assert!(served.asks("run:r").is_none() && served.there("run:r-tags"));
    assert!(served.tree().contains("Builder: Half done."), "what was said last is still heard");
}

/// Lines change while the list glides: Rune draws what is there, not what was.
#[test]
fn lines_that_change_while_the_list_glides_are_drawn() {
    let mut served = Served::new(many(200), json!({}));
    let (x, y) = served.middle("list-body");
    for turn in 0..30_u64 {
        served.window.rt.wheel(x, y, -400.0);
        let more = if turn % 2 == 0 { json!({ "tags": ["one", "two"], "subagents": [{ "id": "s", "name": "Explore", "type": "x" }] }) } else { json!({}) };
        for id in turn * 5..turn * 5 + 12 {
            let told = json!({ "t": "session", "session": session(&id.to_string(), 10_000 - id, more.clone()) });
            let told = snowkite_core::protocol::parse(&told.to_string()).expect("a message");
            served.window.rt.update(|app, tx| app.hear(News::Message(Box::new(told)), tx));
        }
        for _ in 0..3 {
            served.window.rt.frame(1.0 / 60.0);
        }
    }
    assert!(served.window.rt.state.sessions.seen.start > 5, "it did glide");
}

fn told(served: &mut Served, id: &str, since: u64, more: Value) {
    served.told(&json!({ "t": "session", "session": session(id, since, more) }));
}

#[test]
fn a_session_marked_as_unread_goes_up_with_its_state_and_back_once_opened() {
    let start = super::now();
    HELD.set(Some(start));
    let mut served = Served::new(vec![session("a", 300, json!({})), session("b", 200, json!({})), session("c", 100, json!({}))], json!({}));
    served.press(Key::Down);
    served.pick(&[t().session.detail.mark_unread]);
    assert_eq!(served.asked(), [json!({ "t": "unread", "sessionId": "b" })]);
    assert_eq!(served.rows(), ["a", "b", "c"], "the server says it, not the window");
    told(&mut served, "b", 200, json!({ "unread": true }));
    assert_eq!(served.rows(), ["b", "a", "c"]);
    let names = served.window.names("list-box-option");
    assert!(names[0].ends_with(t().session.states.attention.finished), "{names:?}");

    served.window.rt.click("b");
    assert!(served.asked().contains(&json!({ "t": "seen", "sessionId": "b", "seq": 5 })));
    told(&mut served, "b", 200, json!({}));
    assert_eq!(served.rows(), ["b", "a", "c"], "it keeps its place while it is in front");
    served.window.rt.click("a");
    HELD.set(Some(start + 600.0));
    served.settle();
    assert_eq!(served.rows(), ["a", "b", "c"]);
}

#[test]
fn the_row_just_left_keeps_its_place_for_the_time_of_a_double_click() {
    let start = super::now();
    HELD.set(Some(start));
    let news = json!({ "lastSeq": 9 });
    let mut served = Served::new(vec![session("a", 900, json!({})), session("b", 200, news.clone()), session("c", 100, news)], json!({}));
    // the first is open: what waits is read by a click
    let read = json!({ "lastSeq": 9, "seenSeq": 9 });
    served.window.rt.click("c");
    told(&mut served, "c", 100, read.clone());
    served.window.rt.click("b");
    told(&mut served, "b", 200, read);
    let before = served.rows();
    assert_eq!(before, ["b", "c", "a"]);
    HELD.set(Some(start + 400.0));
    served.settle();
    assert_eq!(served.rows(), before, "both keep their place between the two clicks");
    HELD.set(Some(start + 600.0));
    served.settle();
    assert_eq!(served.rows(), ["b", "a", "c"], "then only the one in front");
}

#[test]
fn a_section_made_from_a_session_shows_the_list_its_name_is_written_in() {
    let mut served = three();
    served.window.rt.update(|app, tx| app.act(tx, |desk| desk.hide_list(true)));
    served.window.rt.update(|app, tx| {
        let menu = super::session_menu(app, "a");
        let rows = menu.entries.into_iter().filter_map(|entry| if let crate::screens::menus::Entry::Item(item) = entry { item.children } else { None });
        let new = rows.flatten().find(|item| item.key.as_deref() == Some("file-new")).and_then(|item| item.action).expect("the row that makes a section");
        new(app, tx);
    });
    assert!(!served.window.rt.state.state.desk.ui().list_hidden);
}

#[test]
fn what_comes_first_is_seen_from_the_top_of_the_list_and_moves_nothing_further_down() {
    let mut served = Served::new(many(60), json!({}));
    let frames = |served: &mut Served| {
        for _ in 0..60 {
            served.window.rt.frame(1.0 / 60.0);
        }
    };
    told(&mut served, "5", 9_995, json!({ "unread": true }));
    frames(&mut served);
    let top = |served: &Served, key: &str| served.window.rt.presented(key).map(|(rect, _)| rect[1]);
    let body = top(&served, "list-body").expect("the list");
    assert!(top(&served, "5").is_some_and(|y| y >= body - 0.5), "the row is above what is seen: {:?} < {body}", top(&served, "5"));

    let (x, y) = served.middle("list-body");
    served.window.rt.wheel(x, y, -600.0);
    frames(&mut served);
    let before = top(&served, "15").expect("a row in sight");
    told(&mut served, "40", 9_960, json!({ "unread": true }));
    frames(&mut served);
    let after = top(&served, "15").expect("still in sight");
    assert!((before - after).abs() < 1.0, "what is read does not move: {before}, {after}");
}
