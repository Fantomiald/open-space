//! What is above the field and under it, and the field folded under a panel.

use super::*;

fn plan(done: usize) -> Value {
    let step = |at: usize, text: &str| json!({ "text": text, "status": if at < done { "completed" } else if at == done { "in_progress" } else { "pending" } });
    json!({ "t": "log", "sessionId": "a", "events": [
        { "seq": 1, "at": 1.0, "ev": { "k": "start", "text": "go" } },
        { "seq": 2, "at": 1.0, "ev": { "k": "plan", "items": [step(0, "Read the code"), step(1, "Write the test"), step(2, "Fix it")] } },
    ] })
}

#[test]
fn the_plan_of_the_agent_is_a_line_that_opens_and_goes_once_done() {
    let mut desk = Desk::new(&[session("a", &json!({ "state": "work" })), session("b", &json!({}))]);
    desk.hears(&plan(1));
    let words = t().focus.steps;
    let name = format!("{words}, 1/3, Write the test");
    assert!(desk.window.names("button").contains(&name), "{:?}", desk.window.names("button"));
    assert!(!desk.tree().contains("Read the code"));
    desk.click("plan-a");
    assert!(desk.tree().contains("Read the code"), "open");
    // from the keyboard too
    desk.window.rt.update(|_, tx| tx.focus("plan-a", true));
    desk.window.frame();
    desk.key(Key::Text(" ".into()));
    assert!(!desk.tree().contains("Read the code"), "closed");
    let done = json!([{ "text": "Read the code", "status": "completed" }, { "text": "Write the test", "status": "completed" }]);
    desk.hears(&json!({ "t": "ev", "sessionId": "a", "seq": 3, "at": 2.0, "ev": { "k": "plan", "items": done } }));
    assert!(!desk.tree().contains(words));
}

#[test]
fn the_plan_leaves_its_place_to_what_is_left_to_do() {
    let left = json!([{ "id": "p", "text": "Tell the team" }]);
    let mut desk = Desk::new(&[session("a", &json!({ "pending": left }))]);
    desk.hears(&plan(1));
    assert!(!desk.window.names("button").iter().any(|name| name.starts_with(t().focus.steps)));
    desk.hears(&json!({ "t": "session", "session": session("a", &json!({ "pending": left, "state": "work" })) }));
    assert!(desk.window.names("button").iter().any(|name| name.starts_with(t().focus.steps)));
}

#[test]
fn a_session_signed_out_says_so_with_the_button_that_signs_in() {
    let account = json!({ "id": "", "name": "", "loggedIn": true, "expired": true });
    let words = &t().composer.composer;
    let mut desk = Desk::new(&[session("a", &json!({ "signedOut": true }))]);
    assert!(desk.tree().contains(words.signed_out_elsewhere));
    desk.hears(&json!({ "t": "accounts", "accounts": [account] }));
    assert!(desk.tree().contains(&(words.signed_out)(t().common.accounts.main)), "{}", desk.tree());
    desk.click("signed-out-a");
    assert_eq!(desk.sent(), [json!({ "t": "claudeLogin" })]);
    desk.hears(&json!({ "t": "session", "session": session("a", &json!({ "signedOut": true, "state": "work" })) }));
    assert!(!desk.tree().contains(&(words.signed_out)(t().common.accounts.main)), "at work again");
}

#[test]
fn a_session_of_a_machine_signed_out_is_told_where_to_sign_in() {
    let there = "ab12cd34_s";
    let mut desk = Desk::two();
    desk.hears(&json!({ "t": "machines", "machines": [{ "id": "ab12cd34", "name": "Studio", "state": "online" }] }));
    desk.hears(&json!({ "t": "machine", "id": "ab12cd34", "sessions": [session(there, &json!({ "machine": "ab12cd34", "signedOut": true }))], "hello": {} }));
    desk.at(there);
    assert!(desk.tree().contains(&(t().composer.composer.signed_out_there)("Studio")));
    assert!(desk.window.rt.find(&format!("signed-out-{there}")).is_none(), "nothing to press here");
}

/// "a" with its files in the place of the conversation.
fn under_a_panel(more: &Value) -> Desk {
    let mut desk = Desk::new(&[session("a", more), session("b", &json!({}))]);
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", snowkite_core::state::desk::PanelView::Inspect(snowkite_core::protocol::InspectView::Usage))));
    desk.window.rt.update(|_, tx| tx.blur());
    rests(&mut desk);
    desk
}

fn folded(desk: &Desk) -> bool {
    desk.window.rt.find("add-a-trigger").is_none()
}

/// Time goes by, longer than a click.
fn rests(desk: &mut Desk) {
    for _ in 0..40 {
        desk.window.rt.frame(1.0 / 60.0);
    }
}

#[test]
fn under_a_panel_the_field_is_one_line_until_it_has_the_keyboard() {
    let mut desk = under_a_panel(&json!({}));
    assert!(folded(&desk));
    let short = desk.window.rt.presented("composer").unwrap().0[3];
    desk.click("s-a/composer/scroll/message");
    assert!(!folded(&desk), "it opens");
    assert!(desk.window.rt.presented("composer").unwrap().0[3] > short + 20.0);
    desk.types("kept");
    desk.window.rt.update(|_, tx| tx.blur());
    rests(&mut desk);
    assert!(!folded(&desk), "something is written in it");
    assert_eq!(desk.text("a"), "kept");
    desk.window.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", snowkite_core::state::desk::PanelView::Thread)));
    desk.at("b");
    desk.window.frame();
    assert_eq!(desk.text("a"), "kept");
}

#[test]
fn a_click_that_opens_or_folds_the_field_is_not_lost() {
    let mut desk = under_a_panel(&json!({ "state": "work" }));
    assert!(folded(&desk));
    // Stop, in the line itself: the field opens under the pointer before it is let go
    let (x, y) = desk.window.rt.find("send-a").expect("the button");
    desk.window.rt.pointer_down(x, y);
    desk.window.frame();
    assert!(!folded(&desk));
    desk.window.rt.pointer_up(x, y);
    desk.window.frame();
    assert_eq!(desk.sent(), [json!({ "t": "interrupt", "sessionId": "a" })]);
    // a press elsewhere: it folds after, not under the pointer
    desk.window.rt.update(|_, tx| tx.blur());
    desk.window.frame();
    assert!(!folded(&desk), "a press may still be held");
    rests(&mut desk);
    assert!(folded(&desk));
}

#[test]
fn a_full_context_is_no_longer_said_once_it_is_being_compacted() {
    let full = json!({ "used": 950_000, "max": 1_000_000 });
    let with = |more: Value| {
        let mut one = session("a", &json!({ "context": full }));
        one.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({ "t": "session", "session": one })
    };
    let mut desk = Desk::new(&[session("a", &json!({ "context": full }))]);
    let there = |desk: &Desk| desk.window.rt.presented("compact-a").is_some();
    assert!(there(&desk), "{}", desk.tree());
    desk.hears(&with(json!({ "state": "work", "queued": [{ "id": "q", "text": "/compact Keep the decisions" }] })));
    assert!(!there(&desk), "asked for, after this turn");
    desk.hears(&with(json!({ "state": "work", "compacting": "manual" })));
    assert!(!there(&desk), "under way");
    desk.hears(&with(json!({})));
    assert!(there(&desk), "it ended without compacting");
}
