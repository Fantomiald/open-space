use atrium_core::net::link::News;
use atrium_core::protocol::{self, Session};
use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};

use super::update_action;
use crate::Atrium;
use crate::testing::nowhere;

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    update_action(app, cx)
}

fn runtime() -> Runtime<Atrium> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Atrium::new(outbox, news, None, None), view, (800.0, 600.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn live(rt: &mut Runtime<Atrium>, message: Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn shown(update: Value) -> Runtime<Atrium> {
    let mut rt = runtime();
    live(&mut rt, json!({ "t": "hello", "sessions": [] }));
    live(&mut rt, json!({ "t": "appUpdate", "update": update }));
    rt
}

fn a11y(rt: &Runtime<Atrium>, key: &str) -> Value {
    fn find(node: &Value, key: &str) -> Option<Value> {
        if node["key"] == key {
            return Some(node.clone());
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("a tree");
    find(&tree, key).unwrap_or_else(|| panic!("{key} is not in the accessibility tree"))
}

fn click(rt: &mut Runtime<Atrium>, key: &str) {
    let element = rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn"));
    let [x, y, width, height] = element.rect;
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

#[test]
fn checking_keeps_the_button_busy() {
    let rt = shown(json!({ "state": "checking" }));
    let button = a11y(&rt, "update-check");
    assert_eq!(button["name"], atrium_core::words::t().settings.prefs.update.check);
    assert!(button.to_string().contains("busy"), "{button}");
}

#[test]
fn a_failed_check_says_retry_and_keeps_the_reason() {
    let rt = shown(json!({ "state": "failed", "text": "network down" }));
    let button = a11y(&rt, "update-check");
    let words = &atrium_core::words::t().settings.prefs.update;
    assert_eq!(button["name"], words.retry);
    assert_eq!(button["description"], (words.failed)("network down"));
}

#[test]
fn downloading_has_a_named_progress_and_a_percent() {
    let rt = shown(json!({ "state": "downloading", "version": "1.2.3", "percent": 42 }));
    let words = &atrium_core::words::t().settings.prefs.update;
    let progress = a11y(&rt, "update-progress");
    assert_eq!(progress["role"], "progress-indicator");
    assert_eq!(progress["name"], (words.app_downloading)("1.2.3"));
    assert_eq!(a11y(&rt, "update-percent")["name"], (atrium_core::words::t().common.percent)(42.0));
}

#[test]
fn restart_warns_before_cutting_short_a_busy_session() {
    let mut rt = shown(json!({ "state": "ready", "version": "1.2.3" }));
    live(&mut rt, json!({ "t": "session", "session": { "id": "a", "name": "Ada", "state": "work" } }));
    click(&mut rt, "update-restart");
    let words = &atrium_core::words::t().settings.prefs.update;
    let dialog = a11y(&rt, "update-warning-dialog");
    assert_eq!(dialog["name"], words.restart_question);
    assert!(rt.accessibility_json().to_string().contains(&(words.restart_busy)(1.0, "Ada")));
    click(&mut rt, "update-warning-cancel");
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("update-warning-dialog")));
}

fn busy_session(extra: Value) -> Session {
    let mut session = json!({ "id": "s", "name": "Lina", "cwd": "/w", "state": "wait", "turns": 1, "permissions": [], "subagents": [], "lastSeq": 1 });
    for (key, value) in extra.as_object().expect("an object") {
        session[key] = value.clone();
    }
    serde_json::from_value(session).expect("a session")
}

/// finds the sessions with a turn under way
#[test]
fn restart_busy_sessions_with_a_turn_under_way() {
    for state in ["closed", "error", "wait"] {
        assert!(!super::busy(&busy_session(json!({ "state": state }))), "{state}");
    }
    for state in ["starting", "work", "perm"] {
        assert!(super::busy(&busy_session(json!({ "state": state }))), "{state}");
    }
}

/// counts the sub-agents, the background commands and the planned wake-ups as work too
#[test]
fn restart_busy_sessions_with_other_work() {
    assert!(super::busy(&busy_session(json!({ "subagents": [{ "id": "t1", "name": "Bob", "type": "Explore" }] }))));
    assert!(super::busy(&busy_session(json!({ "background": [{ "id": "b1", "description": "npm run dev" }] }))));
    assert!(super::busy(&busy_session(json!({ "scheduled": 1 }))));
}
