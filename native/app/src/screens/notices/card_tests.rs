use atrium_core::net::link::News;
use atrium_core::protocol;
use rune::{Cx, El, Env, Runtime, el};
use serde_json::{Value, json};

use crate::Atrium;
use crate::testing::nowhere;

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    el().absolute(0.0, 0.0).w_full().h_full().child(super::cards_with_ready(app, Some("1.2.3".to_owned()), cx).unwrap_or_else(el))
}

fn runtime(width: f32) -> Runtime<Atrium> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Atrium::new(outbox, news, None, None), view, (width, 900.0), Env { system_dark: true, scale: 1.0 });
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

fn session(id: &str, state: &str, turns: u64) -> Value {
    json!({ "id": id, "name": id, "state": state, "turns": turns, "lastSeq": turns, "subagents": [], "permissions": [] })
}

fn show_finished(rt: &mut Runtime<Atrium>) {
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.keep(
                "star-prompt",
                json!({
                    "days": ["2026-12-20", "2026-12-21", "2026-12-22"],
                    "finished": ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"],
                    "later": 0,
                    "postponed": 0,
                    "over": false
                }),
            )
        });
    });
    live(rt, json!({ "t": "hello", "sessions": [] }));
    live(rt, json!({ "t": "session", "session": session("a", "work", 0) }));
    live(rt, json!({ "t": "session", "session": session("a", "wait", 1) }));
    rt.update(|app, tx| {
        let effects = app.state.mark_seen("a", true);
        app.apply(effects, tx);
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_ready_update_comes_before_the_star_and_later_clears_the_armed_turn() {
    let mut rt = runtime(1200.0);
    show_finished(&mut rt);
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
    let mut wide = runtime(900.0);
    show_finished(&mut wide);
    let [x, _, width, height] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (900.0 - 16.0 - 320.0, 320.0));
    let [_, y, _, _] = wide.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!(y + height, 900.0 - 16.0);

    let mut narrow = runtime(600.0);
    show_finished(&mut narrow);
    let [x, _, width, _] = narrow.elements().into_iter().find(|one| one.key.as_deref() == Some("update-card")).expect("the card").rect;
    assert_eq!((x, width), (8.0, 600.0 - 16.0));
}
