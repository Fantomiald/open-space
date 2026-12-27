//! What is told to a screen reader: what starts to wait, and the order of the big areas.

use std::collections::BTreeSet;

use rune::{LiveRegion, Tx};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::queue::attention_queue;
use snowkite_core::state::{Change, store};
use snowkite_core::words::t;

use crate::{Place, Snowkite};

#[derive(Default)]
pub struct Access {
    known: Option<BTreeSet<String>>,
}

impl Place for Access {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if !matches!(change, Change::Store(store::Change::Sessions | store::Change::Session(_) | store::Change::Seen)) {
            return;
        }
        let queue: Vec<String> =
            attention_queue(app.state.store.sessions().iter().filter(|session| !session.hidden), app.state.store.seen()).into_iter().map(|item| item.session.id.clone()).collect();
        let known: BTreeSet<String> = queue.iter().cloned().collect();
        let previous = app.access.known.replace(known);
        let added: Vec<String> = match previous {
            Some(previous) => queue.into_iter().filter(|id| !previous.contains(id)).collect(),
            None => vec![],
        };
        let message = added
            .iter()
            .filter_map(|id| app.state.store.sessions().iter().find(|session| &session.id == id))
            .map(|session| (t().common.notices.waiting_for_you)(display_name(&session.name, session.title.as_deref())))
            .collect::<Vec<_>>()
            .join(". ");
        if !message.is_empty() {
            tx.announce(message, LiveRegion::Polite);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{Window, nowhere};
    use rune::{A11yAuditRule, Key, LiveRegion};
    use serde_json::{Value, json};
    use snowkite_core::net::link::News;
    use snowkite_core::protocol;
    use snowkite_core::words::t;

    fn hears(window: &mut Window, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        window.frame();
    }

    fn session(id: &str, state: &str) -> Value {
        json!({ "id": id, "name": format!("Adapter {id}"), "title": "Export", "state": state, "turns": 1, "lastSeq": if state == "wait" { 2 } else { 1 } })
    }

    fn window() -> Window {
        let (outbox, _) = nowhere();
        let mut window = Window::new(outbox);
        hears(
            &mut window,
            json!({
                "t": "hello",
                "sessions": [session("a", "work")],
                "mods": [{ "id": "demo", "name": "Demo", "folder": "/made-up/demo", "url": "http://127.0.0.1:9/mod" }]
            }),
        );
        window.rt.window_focus(true);
        window.frame();
        window
    }

    fn region(window: &Window) -> Option<&'static str> {
        let element = window.rt.elements().into_iter().find(|element| element.focused)?;
        if element.path.ends_with("/list") {
            Some("list")
        } else if element.path.contains("/feed") {
            Some("conversation")
        } else if element.path.contains("/composer") {
            Some("composer")
        } else if element.path.contains("/rail-") {
            Some("rail")
        } else {
            None
        }
    }

    #[test]
    fn the_big_areas_take_focus_in_reading_order() {
        let mut window = window();
        let mut order = vec![region(&window).expect("an area")];
        // an area may have controls before the next one: its head, its tabs
        for _ in 0..40 {
            window.key(Key::Tab, false);
            order.extend(region(&window));
        }
        order.dedup();
        assert_eq!(order[..5], ["list", "conversation", "composer", "rail", "list"]);
    }

    #[test]
    fn every_control_in_the_window_has_a_name() {
        let window = window();
        let unnamed: Vec<_> = window.rt.a11y_audit().into_iter().filter(|issue| issue.rule == A11yAuditRule::UnnamedControl).collect();
        assert!(unnamed.is_empty(), "{unnamed:#?}");
    }

    #[test]
    fn a_session_starting_to_wait_is_announced_once() {
        let (outbox, _) = nowhere();
        let mut window = Window::new(outbox);
        hears(&mut window, json!({ "t": "hello", "sessions": [session("a", "work"), session("b", "work")] }));
        assert!(window.rt.take_announcements().is_empty(), "the first backlog is not a new wait");

        hears(&mut window, json!({ "t": "session", "session": session("b", "wait") }));
        let said = window.rt.take_announcements();
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].0, (t().common.notices.waiting_for_you)("Export"));
        assert_eq!(said[0].1, LiveRegion::Polite);

        hears(&mut window, json!({ "t": "session", "session": session("b", "wait") }));
        assert!(window.rt.take_announcements().is_empty(), "the same wait is not said again");
    }
}
