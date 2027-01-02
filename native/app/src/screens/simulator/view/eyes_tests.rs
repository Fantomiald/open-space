//! The panel with what `eyes` hands it: the film started from the menu, given to the message box, its time while the
//! device floats, the session asked to name what has no name.

use std::time::{Duration, Instant, UNIX_EPOCH};

use rune::Key;
use serde_json::{Value, json};
use snowkite_core::rules::simulator::SIMULATOR_LANE;
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::t;

use crate::screens::shared::media::testing::Server;
use crate::screens::simulator::eyes::tests::{Desk, device};

fn film(phase: &str, since: u64) -> Value {
    json!({ "film": { "phase": phase, "since": since as f64 } })
}

fn made() -> Value {
    json!({ "video": { "id": "v1", "ms": 14_400, "size": 8 } })
}

/// The keyboard goes to `key`, and presses it.
fn enter(desk: &mut Desk, key: &str) {
    let to = key.to_owned();
    desk.rt.update(move |_, tx| tx.focus(to, true));
    desk.settled();
    desk.key(Key::Enter);
}

fn until(desk: &mut Desk, what: &str, done: impl Fn(&Desk) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(desk) {
        assert!(Instant::now() < end, "never {what}: {}", desk.tree());
        std::thread::sleep(Duration::from_millis(5));
        desk.rt.frame(1.0 / 60.0);
    }
    desk.settled();
}

fn shows(desk: &mut Desk, view: PanelView) {
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", view)));
    desk.settled();
}

#[test]
fn a_film_started_from_the_menu_then_stopped_is_attached_to_the_message_of_its_session() {
    let words = &t().session.simulator.film;
    let named: String = words.name.bytes().map(|byte| if byte.is_ascii_alphanumeric() { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect();
    let server = Server::start(&[("/simulator/a/film?v=v1", b"the film"), (&format!("/upload?name={named}.mp4"), br#"{ "id": "up-1", "size": 8 }"#)]);
    let mut desk = Desk::new(Some(server.link()), device(json!({})));
    enter(&mut desk, "simulator-more-a-trigger");
    assert_eq!(desk.node("simulator-film-start").expect("in the menu")["name"], words.start);
    // under Rotate, as on the page
    desk.key(Key::Down);
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "kind": "film" })]);
    desk.device(film("on", 1000));
    desk.tap("simulator-more-a-trigger");
    assert!(!desk.there("simulator-film-start"), "one film at a time");
    desk.key(Key::Escape);
    enter(&mut desk, "simulator-film-stop");
    assert_eq!(desk.said(), [json!({ "kind": "cut" })]);
    desk.device(made());
    assert_eq!(desk.node("simulator-film-attach").expect("a button")["name"], words.attach);
    enter(&mut desk, "simulator-film-attach");
    until(&mut desk, "attached", |desk| desk.rt.state.message_box.attached("a").1.is_some());
    assert_eq!(desk.rt.state.message_box.attached("a").1, Some(vec!["up-1".to_owned()]));
}

#[test]
fn the_session_is_asked_in_its_message_box_to_name_what_has_no_name() {
    let words = &t().session.simulator.elements;
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-elements-a");
    let element = json!({ "type": "Image", "role": "x", "label": "", "value": "", "named": false, "enabled": true, "x": 0.25, "y": 0.5, "width": 0.1, "height": 0.1 });
    desk.says(json!({ "t": "simulatorElements", "sessionId": "a", "udid": "U1", "elements": [element] }));
    assert_eq!(desk.node("simulator-elements-ask").expect("a button")["name"], words.ask_session);
    enter(&mut desk, "simulator-elements-ask");
    let asked = (words.ask)("Notes", &(words.place)(words.roles.image, 25.0, 50.0), "VoiceOver");
    assert_eq!(desk.rt.state.message_box.text("a"), asked, "written, not sent");
}

#[test]
fn the_list_of_elements_is_closed_when_the_panel_comes_back() {
    let mut desk = Desk::new(None, device(json!({})));
    enter(&mut desk, "simulator-elements-a");
    assert!(desk.there("simulator-elements-list-a"));
    shows(&mut desk, PanelView::Thread);
    shows(&mut desk, PanelView::Simulator);
    assert!(!desk.there("simulator-elements-list-a"));
}

#[test]
fn the_film_of_a_device_that_floats_says_its_time_and_is_stopped_and_played() {
    let words = &t().session.simulator.film;
    let server = Server::start(&[("/simulator/a/film?v=v1", b"film")]);
    let mut desk = Desk::new(Some(server.link()), device(json!({})));
    desk.rt.set_wall_time(UNIX_EPOCH + Duration::from_secs(1_797_791_414));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_pip("a", SIMULATOR_LANE)));
    shows(&mut desk, PanelView::Simulator);
    desk.device(film("on", 1_797_791_400_000));
    assert!(desk.there("simulator-away-a-back"), "its panel says where it is");
    assert_eq!(desk.node("simulator-filming").expect("its time")["name"], words.filming);
    assert!(desk.reads("0:14"));
    enter(&mut desk, "simulator-film-stop");
    assert_eq!(desk.said(), [json!({ "kind": "cut" })]);
    desk.device(made());
    enter(&mut desk, "simulator-film-play-a");
    assert!(desk.there("simulator-player-a"), "in its panel, over the notice");
    desk.key(Key::Escape);
    assert!(!desk.there("simulator-player-a"));
}

fn over(desk: &mut Desk) -> (f32, f32) {
    let (x, y) = desk.rt.find("simulator-panel-a-stage").expect("its screen");
    desk.rt.pointer_move(x, y);
    desk.settled();
    (x, y)
}

fn pointed(pick: bool, element: &Value) -> Value {
    json!({ "t": "pointedElement", "sessionId": "a", "lane": SIMULATOR_LANE, "pick": pick, "element": element })
}

#[test]
fn an_element_of_the_screen_is_outlined_then_shown_to_the_agent_without_touching_the_device() {
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-point");
    let (x, y) = over(&mut desk);
    assert_eq!(desk.said(), [json!({ "kind": "point", "x": 0.5, "y": 0.5, "pick": false })]);
    let found = json!({ "label": "Pay", "box": { "x": 0.4, "y": 0.4, "width": 0.2, "height": 0.2 } });
    desk.says(pointed(false, &found));
    assert!(desk.rt.find("pointed").is_some(), "outlined");
    desk.rt.pointer_down(x, y);
    desk.rt.pointer_up(x, y);
    desk.settled();
    let sent = desk.said();
    assert!(sent.iter().all(|action| action["kind"] == "point"), "no touch");
    assert_eq!(sent.last(), Some(&json!({ "kind": "point", "x": 0.5, "y": 0.5, "pick": true })));
    let mut shown = found;
    shown["text"] = json!("Intro\n\n```json\n{\"label\":\"Pay\"}\n```");
    desk.says(pointed(true, &shown));
    let quotes = desk.rt.state.state.thread.quotes.of("a");
    assert_eq!(quotes.iter().map(|quote| quote.element.as_deref()).collect::<Vec<_>>(), [Some("Pay")]);
    assert!(desk.rt.find("pointing").is_none(), "one at a time");
}

#[test]
fn pointing_is_given_up_with_escape_and_says_when_nothing_is_there() {
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-point");
    desk.key(Key::Escape);
    over(&mut desk);
    assert!(desk.said().is_empty());
    desk.tap("simulator-point");
    desk.says(pointed(true, &Value::Null));
    assert!(desk.rt.state.state.desk.ui().toasts.iter().any(|toast| toast.text == t().session.simulator.pointed_nothing));
    assert!(desk.rt.state.state.thread.quotes.of("a").is_empty());
}

#[test]
fn a_scroll_while_pointing_forgets_what_was_outlined_and_asks_again() {
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-point");
    let (x, y) = over(&mut desk);
    desk.says(pointed(false, &json!({ "label": "Pay", "box": { "x": 0.4, "y": 0.4, "width": 0.2, "height": 0.2 } })));
    desk.said();
    desk.rt.wheel_xy(x, y, 0.0, -40.0);
    desk.settled();
    assert!(desk.rt.find("pointed").is_none());
    assert_eq!(desk.said().last(), Some(&json!({ "kind": "point", "x": 0.5, "y": 0.5, "pick": false })));
}
