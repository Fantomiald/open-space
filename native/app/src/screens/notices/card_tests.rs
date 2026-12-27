use rune::{Cx, El, Runtime, el};
use serde_json::{Value, json};
use snowkite_core::state::desk::SettingsSection;

use super::test_help::{a11y, click, runtime, show_star};
use crate::Snowkite;

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, Some("1.2.3".to_owned()), cx).unwrap_or_else(el))
}

fn view_without_update(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, None, cx).unwrap_or_else(el))
}

fn late_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    if app.connected { view(app, cx) } else { el() }
}

fn reduced_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    cx.reduced_motion(true);
    late_view(app, cx)
}

fn element(rt: &Runtime<Snowkite>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn"))
}

#[test]
fn a_ready_update_comes_before_the_star_and_later_clears_the_armed_turn() {
    let mut rt = runtime(view, 1200.0, 900.0);
    show_star(&mut rt, "a");
    let words = &snowkite_core::words::t().common;
    let card = a11y(&rt, "update-card");
    assert_eq!(card["role"], "complementary");
    assert_eq!(card["name"], words.app_card.title);
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")));
    click(&mut rt, "update-card-later");
    assert_eq!(rt.state.state.desk.kept("update-card").and_then(Value::as_str), Some("1.2.3"));
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("update-card")));
    assert!(rt.elements().iter().all(|one| one.key.as_deref() != Some("star-card")), "dismissing clears the finished turn being looked at");
}

#[test]
fn the_card_has_the_pages_width_and_bottom_right_geometry() {
    let mut wide = runtime(view, 900.0, 900.0);
    show_star(&mut wide, "a");
    let [x, _, width, height] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (900.0 - 16.0 - 320.0, 320.0));
    let [_, y, _, _] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!(y + height, 900.0 - 16.0);

    let mut narrow = runtime(view, 600.0, 900.0);
    show_star(&mut narrow, "a");
    let [x, _, width, _] = narrow.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (8.0, 600.0 - 16.0));
}

#[test]
fn card_gaps_and_actions_follow_the_focus_family() {
    let mut rt = runtime(view, 900.0, 900.0);
    show_star(&mut rt, "a");
    let card = element(&rt, "update-card");
    assert_eq!(card.layout.expect("card layout").gap, [6.0, 6.0]);
    let actions = element(&rt, "update-card-actions").layout.expect("actions layout");
    assert_eq!(actions.gap, [8.0, 8.0]);
    assert_eq!(actions.wrap, rune::FlexWrap::Wrap);
}

#[test]
fn the_card_rises_for_220ms_and_does_not_move_with_reduced_motion() {
    let mut moving = runtime(late_view, 900.0, 900.0);
    moving.update(|app, tx| {
        app.connected = true;
        tx.animated();
    });
    moving.frame(0.01);
    let first = element(&moving, "update-card");
    assert!(first.opacity < 1.0, "the entrance starts transparent: {}", first.opacity);
    moving.frame(0.1);
    assert!(element(&moving, "update-card").opacity < 1.0, "the entrance lasts 220 ms, not one frame");
    moving.frame(0.14);
    let last = element(&moving, "update-card");
    assert_eq!(last.opacity, 1.0);
    assert!(first.rect[1] > last.rect[1], "the card rises into place: {} then {}", first.rect[1], last.rect[1]);
    assert!(first.rect[1] - last.rect[1] <= 8.01, "the rise is 8 px at most");

    let mut still = runtime(reduced_view, 900.0, 900.0);
    still.update(|app, tx| {
        app.connected = true;
        tx.animated();
    });
    still.frame(0.01);
    let first = element(&still, "update-card");
    assert_eq!(first.opacity, 1.0, "reduced motion has no entrance fade");
    still.frame(0.25);
    assert_eq!(first.rect, element(&still, "update-card").rect, "reduced motion has no rise");
}

/// The window as a server speaks to it: the messages as they come from the link.
fn said(rt: &mut Runtime<Snowkite>, message: Value) {
    let text = message.to_string();
    rt.update(|app, tx| app.hear_all(snowkite_core::net::link::news(&text), tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn drawn(rt: &Runtime<Snowkite>, key: &str) -> bool {
    rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
}

/// The offer of a phone was never answered.
fn offer_phone(rt: &mut Runtime<Snowkite>) {
    rt.update(|app, tx| app.act(tx, |desk| desk.keep("phone-card", json!(false))));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_question_of_a_usage_limit_is_asked_and_goes_once_answered_elsewhere() {
    let mut rt = runtime(view, 1200.0, 900.0);
    let paused = json!({ "id": "a", "name": "Iris", "state": "wait", "turns": 1, "lastSeq": 1, "pausedUntil": 9e15, "subagents": [], "permissions": [] });
    let question = json!({ "id": "q1", "account": "", "direction": "away", "resetsAt": null, "sessions": ["a"] });
    said(
        &mut rt,
        json!({ "t": "hello", "sessions": [paused], "preferences": { "language": "en", "codexWorker": true }, "workerStatus": { "codex": "ready" }, "limitQuestions": [question.clone()] }),
    );
    assert!(drawn(&rt, "limit-card"), "asked at the greeting");
    said(&mut rt, json!({ "t": "limitQuestions", "questions": [] }));
    assert!(!drawn(&rt, "limit-card"));
    said(&mut rt, json!({ "t": "limitQuestions", "questions": [question] }));
    assert!(drawn(&rt, "limit-card"), "asked while the window is open");
}

#[test]
fn a_computer_with_no_phone_linked_is_told_of_it_once_a_finished_turn_was_looked_at() {
    for answer in ["phone-card-close", "phone-card-open"] {
        let mut rt = runtime(view_without_update, 1200.0, 900.0);
        show_star(&mut rt, "a");
        offer_phone(&mut rt);
        assert!(drawn(&rt, "phone-card"), "before the star");
        click(&mut rt, answer);
        assert_eq!(rt.state.state.desk.kept("phone-card").and_then(Value::as_bool), Some(true));
        assert!(!drawn(&rt, "phone-card"));
        let ui = rt.state.state.desk.ui();
        assert_eq!(ui.settings_open && ui.settings_section == SettingsSection::Devices, answer == "phone-card-open");
    }
    let mut rt = runtime(view_without_update, 1200.0, 900.0);
    said(&mut rt, json!({ "t": "devices", "state": { "devices": [{ "id": "d1", "name": "Phone" }] } }));
    show_star(&mut rt, "a");
    offer_phone(&mut rt);
    assert!(!drawn(&rt, "phone-card") && drawn(&rt, "star-card"), "one is linked already");
}

fn refused(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "loggedIn": true, "expired": true })
}

fn accounts(rt: &mut Runtime<Snowkite>, accounts: &[Value]) {
    said(rt, json!({ "t": "accounts", "accounts": accounts }));
}

fn reads(rt: &Runtime<Snowkite>, words: &str) -> bool {
    rt.accessibility_json().to_string().contains(words)
}

/// Two sessions stopped on the account Work, one on that of this computer, one elsewhere on a Work of its own, and one
/// that waits for a permission.
fn stopped() -> Vec<Value> {
    let on = |id: &str, more: Value| {
        let mut session = json!({ "id": id, "name": id, "state": "wait", "turns": 1, "lastSeq": 1, "signedOut": true, "subagents": [], "permissions": [] });
        for (key, one) in more.as_object().expect("fields") {
            session[key] = one.clone();
        }
        session
    };
    vec![
        on("a", json!({ "account": "work" })),
        on("b", json!({ "account": "work" })),
        on("c", json!({})),
        on("m:d", json!({ "account": "work", "machine": "m" })),
        on("e", json!({ "account": "work", "signedOut": false, "state": "perm", "permissions": [{ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "ls" }] })),
    ]
}

#[test]
fn an_account_claude_refuses_is_said_with_the_sessions_it_stopped_and_its_button() {
    let mut rt = runtime(view, 1200.0, 900.0);
    said(&mut rt, json!({ "t": "hello", "sessions": stopped(), "preferences": { "language": "en" } }));
    assert!(!drawn(&rt, "signed-out-card"));
    accounts(&mut rt, &[json!({ "id": "", "name": "", "loggedIn": true }), refused("work", "Work")]);
    let card = a11y(&rt, "signed-out-card");
    assert_eq!((&card["role"], &card["name"]), (&json!("complementary"), &json!("Work is signed out")));
    assert!(reads(&rt, "2 sessions are stopped and go on as soon as you sign in again."), "{}", rt.accessibility_json());
    assert_eq!(a11y(&rt, "signed-out-card-sign-in")["name"], "Sign in again");
    // the server says why it did not work, then the account is back
    let mut failed = refused("work", "Work");
    failed["failed"] = json!("The browser said no");
    accounts(&mut rt, &[failed]);
    assert!(reads(&rt, "The browser said no") && drawn(&rt, "signed-out-card"));
    accounts(&mut rt, &[json!({ "id": "work", "name": "Work", "loggedIn": true })]);
    assert!(!drawn(&rt, "signed-out-card"));
}

#[test]
fn an_account_signed_out_put_off_is_said_again_only_the_next_time() {
    let mut rt = runtime(view_without_update, 1200.0, 900.0);
    said(&mut rt, json!({ "t": "hello", "sessions": stopped(), "preferences": { "language": "en" } }));
    let both = [refused("", ""), refused("work", "Work")];
    accounts(&mut rt, &both);
    assert!(reads(&rt, "One session is stopped and goes on"), "that of this computer first");
    click(&mut rt, "signed-out-card-later");
    assert_eq!(a11y(&rt, "signed-out-card")["name"], "Work is signed out", "then the next one");
    click(&mut rt, "signed-out-card-close");
    assert!(!drawn(&rt, "signed-out-card"));
    accounts(&mut rt, &both);
    assert!(!drawn(&rt, "signed-out-card"), "still put off");
    accounts(&mut rt, &[json!({ "id": "", "name": "", "loggedIn": true }), refused("work", "Work")]);
    accounts(&mut rt, &both);
    assert!(drawn(&rt, "signed-out-card") && !reads(&rt, "Work is signed out"), "refused again since: said again");
}
