use rune::{Cx, El, Runtime, el};
use serde_json::{Value, json};
use snowkite_core::protocol::Session;

use super::test_help::{a11y, click, live, runtime};
use super::update_action;
use crate::Snowkite;

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(update_action(app, cx)).child(<super::Notices as crate::Place>::overlay(app, cx).unwrap_or_else(el))
}

fn shown(update: Value) -> Runtime<Snowkite> {
    let mut rt = runtime(view, 800.0, 600.0);
    live(&mut rt, json!({ "t": "hello", "sessions": [] }));
    live(&mut rt, json!({ "t": "appUpdate", "update": update }));
    rt
}

#[test]
fn checking_keeps_the_button_busy() {
    let rt = shown(json!({ "state": "checking" }));
    let button = a11y(&rt, "update-check");
    assert_eq!(button["name"], snowkite_core::words::t().settings.prefs.update.check);
    assert!(button.to_string().contains("busy"), "{button}");
}

#[test]
fn a_failed_check_says_retry_and_keeps_the_reason() {
    let rt = shown(json!({ "state": "failed", "text": "network down" }));
    let button = a11y(&rt, "update-check");
    let words = &snowkite_core::words::t().settings.prefs.update;
    assert_eq!(button["name"], words.retry);
    assert_eq!(button["description"], (words.failed)("network down"));
}

#[test]
fn downloading_has_a_named_progress_and_a_percent() {
    let rt = shown(json!({ "state": "downloading", "version": "1.2.3", "percent": 42 }));
    let words = &snowkite_core::words::t().settings.prefs.update;
    let progress = a11y(&rt, "update-progress");
    assert_eq!(progress["role"], "progress-indicator");
    assert_eq!(progress["name"], (words.app_downloading)("1.2.3"));
    assert_eq!(a11y(&rt, "update-percent")["name"], (snowkite_core::words::t().common.percent)(42.0));
}

#[test]
fn restart_warns_before_cutting_short_a_busy_session() {
    let mut rt = shown(json!({ "state": "ready", "version": "1.2.3" }));
    live(&mut rt, json!({ "t": "session", "session": { "id": "a", "name": "Ada", "state": "work" } }));
    click(&mut rt, "update-restart");
    let words = &snowkite_core::words::t().settings.prefs.update;
    let dialog = a11y(&rt, "update-warning-dialog");
    assert_eq!(rt.elements().iter().filter(|one| one.key.as_deref() == Some("update-warning-dialog")).count(), 1, "the warning has one render owner");
    assert_eq!(dialog["name"], words.restart_question);
    assert!(rt.accessibility_json().to_string().contains(&(words.restart_busy)(1.0, "Ada")));
    click(&mut rt, "update-warning-cancel");
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("update-warning-dialog")));
}

#[test]
fn checking_uses_the_native_updater() {
    let mut rt = shown(json!({ "state": "upToDate" }));
    click(&mut rt, "update-check");
    let words = &snowkite_core::words::t().settings.prefs.update;
    let button = a11y(&rt, "update-check");
    assert_eq!(button["name"], words.retry);
    assert_eq!(button["description"], (words.failed)("dev build"));
}

#[test]
fn a_failed_native_restart_does_not_stay_busy() {
    let mut rt = shown(json!({ "state": "ready", "version": "1.2.3" }));
    rt.update(super::restart);
    assert!(!rt.state.notices.restarting, "a no-op install must not leave the button disabled");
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

#[test]
fn restart_warns_before_losing_a_file_not_saved() {
    let mut rt = shown(json!({ "state": "ready", "version": "1.2.3" }));
    live(&mut rt, json!({ "t": "session", "session": { "id": "a", "name": "Ada", "state": "wait" } }));
    rt.update(|app, _| {
        let ((), _) = app.state.edit(|state, effects| state.workspace.files.type_in("a", "src/menu.ts", "changed", effects));
    });
    click(&mut rt, "update-restart");
    assert!(rt.accessibility_json().to_string().contains("menu.ts"));
}
