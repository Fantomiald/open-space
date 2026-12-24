use atrium_core::net::link::News;
use atrium_core::protocol::{self, SessionOptions};
use atrium_core::state::desk::ToastKind;
use rune::Key;
use serde_json::{Value, json};

use crate::testing::{Window, nowhere};

fn live(window: &mut Window, message: Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    window.frame();
}

fn element(window: &Window, key: &str) -> rune::ElementInfo {
    window.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn click(window: &mut Window, key: &str) {
    let [x, y, width, height] = element(window, key).rect;
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    window.rt.pointer_move(x, y);
    window.rt.pointer_down(x, y);
    window.rt.pointer_up(x, y);
    window.frame();
}

fn focused(window: &Window) -> Option<String> {
    window.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key)
}

fn a11y(window: &Window, key: &str) -> Value {
    fn find(node: &Value, key: &str) -> Option<Value> {
        if node["key"] == key {
            return Some(node.clone());
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    let tree = serde_json::from_str(&window.rt.accessibility_json().to_string()).expect("a tree");
    find(&tree, key).unwrap_or_else(|| panic!("{key} is not in the accessibility tree"))
}

fn has_state(node: &Value, state: &str) -> bool {
    node["states"].as_array().is_some_and(|states| states.iter().any(|each| each == state))
}

fn trust_window(provider: Option<&str>) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    live(&mut window, json!({ "t": "hello", "sessions": [] }));
    window.rt.update(|app, tx| {
        let options: SessionOptions = serde_json::from_value(json!({ "cwd": "/work/x", "provider": provider })).expect("options");
        app.act(tx, |desk| desk.create(options, None));
    });
    window.frame();
    live(
        &mut window,
        json!({
            "t": "trustNeeded",
            "cwd": "/work/x",
            "code": {
                "hooks": ["npm run hook"],
                "mcpServers": ["docs"],
                "settings": [".claude/settings.json"],
                "instructions": true
            }
        }),
    );
    window
}

#[test]
fn trust_lists_every_kind_of_code_and_starts_restricted_by_default() {
    let window = trust_window(None);
    assert_eq!(window.names("list-item"), ["npm run hook", "docs", ".claude/settings.json"]);
    let words = &atrium_core::words::t().composer.trust;
    let buttons = window.names("button");
    assert!(buttons.iter().any(|name| name == words.cancel), "{buttons:?}");
    assert!(buttons.iter().any(|name| name == words.trust_folder), "{buttons:?}");
    assert!(buttons.iter().any(|name| name == words.start_restricted), "{buttons:?}");
    assert_eq!(focused(&window).as_deref(), Some("trust-restricted"), "the safe answer has the keyboard, not trust");
    assert!(window.rt.state.state.desk.ui().trust.is_some(), "nothing is answered before the user chooses");
    assert_eq!(window.opened(), None, "no session starts while the question is open");
}

#[test]
fn escape_refuses_trust_without_starting_the_folder() {
    let mut window = trust_window(None);
    window.key(Key::Escape, false);
    assert!(window.rt.state.state.desk.ui().trust.is_none());
    assert!(!window.rt.state.state.desk.ui().awaiting_new);
    assert_eq!(window.opened(), None);
}

#[test]
fn restricted_answer_closes_the_trust_question() {
    let mut window = trust_window(Some("acp-goose"));
    click(&mut window, "trust-restricted");
    assert!(window.rt.state.state.desk.ui().trust.is_none());
    assert!(window.rt.state.state.desk.ui().awaiting_new);
}

fn toast_window(kind: ToastKind, words: &str) -> Window {
    let (outbox, _news) = nowhere();
    let mut window = Window::new(outbox);
    window.rt.update(|app, tx| app.act(tx, |desk| desk.toast(kind, words)));
    window.frame();
    window
}

#[test]
fn a_toast_is_announced_and_kept_in_the_logs() {
    let window = toast_window(ToastKind::Info, "copied");
    let toast = a11y(&window, "toast-1");
    assert_eq!(toast["role"], "status");
    assert_eq!(toast["name"], "copied");
    assert!(has_state(&toast, "live-polite"), "{toast}");
    assert!(window.rt.state.state.accounts.log_lines().iter().any(|line| line.text == "copied"), "the toast stays in Settings > Logs");
}

#[test]
fn an_error_is_an_alert_with_words_not_only_a_colour() {
    let window = toast_window(ToastKind::Error, "broken");
    let toast = a11y(&window, "toast-1");
    assert_eq!(toast["role"], "alert");
    assert_eq!(toast["name"], "broken");
    assert!(has_state(&toast, "live-assertive"), "{toast}");
}

#[test]
fn a_toast_stays_while_the_pointer_is_on_it() {
    let mut window = toast_window(ToastKind::Info, "copied");
    let [x, y, width, height] = element(&window, "toast-1").rect;
    window.rt.pointer_move(x + width / 2.0, y + height / 2.0);
    window.frame();
    window.rt.frame(6.0);
    assert_eq!(window.rt.state.state.desk.ui().toasts.len(), 1, "hover pauses its timer");
    window.rt.pointer_move(0.0, 0.0);
    window.rt.frame(0.1);
    window.rt.frame(5.0);
    assert!(window.rt.state.state.desk.ui().toasts.is_empty(), "leaving resumes the timer");
}

#[test]
fn clicking_a_toast_dismisses_it() {
    let mut window = toast_window(ToastKind::Info, "copied");
    click(&mut window, "toast-1");
    assert!(window.rt.state.state.desk.ui().toasts.is_empty());
}
