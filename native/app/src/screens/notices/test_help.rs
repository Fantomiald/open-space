use rune::{Cx, El, Env, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::News;
use snowkite_core::protocol;

use crate::Snowkite;
use crate::testing::nowhere;

pub fn runtime(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, width: f32, height: f32) -> Runtime<Snowkite> {
    let (outbox, news) = nowhere();
    let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), view, (width, height), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    rt
}

pub fn live(rt: &mut Runtime<Snowkite>, message: Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

pub fn a11y(rt: &Runtime<Snowkite>, key: &str) -> Value {
    fn find(node: &Value, key: &str) -> Option<Value> {
        if node["key"] == key {
            return Some(node.clone());
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    let tree = serde_json::from_str(&rt.accessibility_json().to_string()).expect("a tree");
    find(&tree, key).unwrap_or_else(|| panic!("{key} is not in the accessibility tree"))
}

pub fn click(rt: &mut Runtime<Snowkite>, key: &str) {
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

pub fn card_session(id: &str, state: &str, turns: u64) -> Value {
    json!({ "id": id, "name": id, "state": state, "turns": turns, "lastSeq": turns, "subagents": [], "permissions": [] })
}

pub fn arm_star(rt: &mut Runtime<Snowkite>, id: &str) {
    rt.update(|app, tx| {
        app.act(tx, |desk| {
            // the offer of a phone comes before the star: already answered
            desk.keep("phone-card", json!(true));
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
    live(rt, json!({ "t": "session", "session": card_session(id, "work", 0) }));
    live(rt, json!({ "t": "session", "session": card_session(id, "wait", 1) }));
}

pub fn look_star(rt: &mut Runtime<Snowkite>, id: &str) {
    rt.update(|app, tx| {
        let effects = app.state.mark_seen(id, true);
        app.apply(effects, tx);
    });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

pub fn show_star(rt: &mut Runtime<Snowkite>, id: &str) {
    arm_star(rt, id);
    look_star(rt, id);
}
