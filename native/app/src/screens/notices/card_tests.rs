use atrium_core::state::desk::SettingsSection;
use rune::{Cx, El, Runtime, el};
use serde_json::{Value, json};

use super::test_help::{a11y, click, runtime, show_star};
use crate::Atrium;

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, Some("1.2.3".to_owned()), cx).unwrap_or_else(el))
}

fn view_without_update(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, None, cx).unwrap_or_else(el))
}

fn late_view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    if app.connected { view(app, cx) } else { el() }
}

fn reduced_view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    cx.reduced_motion(true);
    late_view(app, cx)
}

fn element(rt: &Runtime<Atrium>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn"))
}

#[test]
fn a_ready_update_comes_before_the_star_and_later_clears_the_armed_turn() {
    let mut rt = runtime(view, 1200.0, 900.0);
    show_star(&mut rt, "a");
    let words = &atrium_core::words::t().common;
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
fn said(rt: &mut Runtime<Atrium>, message: Value) {
    let text = message.to_string();
    rt.update(|app, tx| app.hear_all(atrium_core::net::link::news(&text), tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn drawn(rt: &Runtime<Atrium>, key: &str) -> bool {
    rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
}

/// The offer of a phone was never answered.
fn offer_phone(rt: &mut Runtime<Atrium>) {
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
