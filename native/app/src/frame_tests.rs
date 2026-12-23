//! The frame: its areas, the line that says whether the server is there, sessions side by side and windows of their own.

use crate::{Atrium, app};
use atrium_core::Part;
use atrium_core::net::link::{self, Link, News};
use atrium_core::protocol;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use std::time::{Duration, Instant};

/// The window on news the test gives, with a server that is not there behind the way out.
fn window(part: Option<Part>) -> (Runtime<Atrium>, UnboundedSender<News>) {
    let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
    let (send, news) = unbounded();
    let mut rt = app(Atrium::new(outbox, news, None, part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    (rt, send)
}

fn message(value: serde_json::Value) -> News {
    News::Message(Box::new(protocol::parse(&value.to_string()).expect("a message")))
}

/// Frames until the accessibility tree says `words`: news comes from a thread of its own.
fn says(rt: &mut Runtime<Atrium>, words: &str) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        rt.frame(1.0 / 60.0);
        let tree = rt.accessibility_json().to_string();
        if tree.contains(words) {
            return;
        }
        assert!(Instant::now() < until, "{words:?} is not said: {tree}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_window_has_four_places() {
    let (rt, _send) = window(None);
    // left, top, right, bottom
    let [list, feed, composer, panel] = ["list", "conversation", "composer", "mod"].map(|place| {
        let [x, y, w, h] = rt.presented(place).expect(place).0;
        [x, y, x + w, y + h]
    });
    assert!(list[2] <= feed[0] && feed[2] <= panel[0], "side by side: {list:?} {feed:?} {panel:?}");
    assert!(composer[1] < 800.0 && feed[3] <= composer[1], "the box under the conversation: {feed:?} {composer:?}");
    assert!(feed[3] - feed[1] > 500.0, "the conversation has the room: {feed:?}");
}

#[test]
fn a_line_says_whether_the_server_is_there() {
    let (mut rt, send) = window(None);
    says(&mut rt, "Connecting to the server");
    send.unbounded_send(message(json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] }))).unwrap();
    says(&mut rt, "connected");
    assert_eq!(rt.state.state.opened(), Some("a"), "the first session is opened");
    send.unbounded_send(News::Gone).unwrap();
    says(&mut rt, "The Atrium server is gone. Trying again.");
    send.unbounded_send(message(json!({ "t": "hello", "sessions": [] }))).unwrap();
    says(&mut rt, "connected");
}

#[test]
fn a_part_is_shown_alone() {
    for (part, name) in [(Part::Graph, "graph"), (Part::Terminal, "terminal"), (Part::Picture, "picture"), (Part::Diff, "diff")] {
        let (rt, _send) = window(Some(part));
        assert!(rt.find(name).is_some(), "{name}");
        assert!(rt.find("list").is_none() && rt.find("composer").is_none());
    }
}

fn session(id: &str) -> serde_json::Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait" })
}

fn log(id: &str) -> serde_json::Value {
    let events: Vec<_> = (1..=30).map(|seq| json!({ "seq": seq, "ev": { "k": "say", "who": "chef", "text": format!("## Part {seq} of {id}\n\n- one\n- two") } })).collect();
    json!({ "t": "log", "sessionId": id, "events": events })
}

/// Enough frames for measures, springs and glides to come to rest.
fn draw(rt: &mut Runtime<Atrium>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn hears(rt: &mut Runtime<Atrium>, value: serde_json::Value) {
    let news = message(value);
    rt.update(|app, tx| app.hear(news, tx));
    draw(rt);
}

/// Sessions "a" and "b" side by side, each with a long conversation.
fn side_by_side() -> Runtime<Atrium> {
    let (mut rt, _send) = window(None);
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    rt.update(|app, tx| app.show_beside("b", tx));
    hears(&mut rt, log("a"));
    hears(&mut rt, log("b"));
    rt
}

fn types(rt: &mut Runtime<Atrium>, box_: &str, words: &str) {
    let (x, y) = rt.find(box_).unwrap_or_else(|| panic!("{box_} is not drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(rt);
    for letter in words.chars() {
        rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
    }
    draw(rt);
}

#[test]
fn two_sessions_side_by_side_each_have_their_draft_and_their_scroll() {
    let mut rt = side_by_side();
    let [left, right] = ["s-a", "s-b"].map(|key| rt.presented(key).expect(key).0);
    assert!(left[0] + left[2] <= right[0] && left[2] > 250.0 && right[2] > 250.0, "side by side: {left:?} {right:?}");

    types(&mut rt, "s-a/composer/scroll/message", "for a");
    types(&mut rt, "s-b/composer/scroll/message", "for b");
    assert_eq!((rt.state.message_box.text("a"), rt.state.message_box.text("b")), ("for a", "for b"));

    let at_end = |rt: &Runtime<Atrium>| (rt.scroll_at_bottom("feed-a"), rt.scroll_at_bottom("feed-b"));
    assert_eq!(at_end(&rt), (Some(true), Some(true)));
    rt.set_wheel_glide(false);
    rt.wheel(left[0] + left[2] / 2.0, left[1] + left[3] / 2.0, 900.0);
    draw(&mut rt);
    assert_eq!(at_end(&rt), (Some(false), Some(true)), "one scrolls without the other");
    assert!(rt.find("s-a/feed/latest").is_some() && rt.find("s-b/feed/latest").is_none());
}

#[test]
fn the_search_opens_on_the_conversation_that_has_the_keyboard() {
    let mut rt = side_by_side();
    rt.key(KeyEvent { key: Key::Command('f'), mods: Mods::CMD });
    draw(&mut rt);
    assert!(rt.find("s-b/feed/find/query").is_some() && rt.find("s-a/feed/find/query").is_none());
    types(&mut rt, "s-b/feed/find/query", "of b");
    assert!(rt.find("s-b/feed/find/query").is_some(), "it stays open as it is typed in");
}

#[test]
fn what_was_typed_before_there_was_a_session_is_for_the_first_one() {
    let (mut rt, _send) = window(None);
    types(&mut rt, "message", "early");
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(rt.state.message_box.text("a"), "early");
}

#[test]
fn a_session_removed_beside_another_says_what_was_not_sent() {
    let mut rt = side_by_side();
    types(&mut rt, "s-b/composer/scroll/message", "half a message");
    hears(&mut rt, json!({ "t": "forgotten", "sessionId": "b" }));
    assert!(rt.find("s-b/composer/scroll/message").is_none());
    assert!(rt.accessibility_json().to_string().contains("That session was removed, with the text not sent."));
}

#[test]
fn a_second_window_shows_the_same_state_as_the_first() {
    let mut rt = side_by_side();
    rt.update(|_, tx| crate::screens::window::out::open("a", tx));
    draw(&mut rt);
    assert_eq!(rt.shared_window_keys(), ["session:a"]);
    let there = |rt: &mut Runtime<Atrium>, act: &dyn Fn(&mut Runtime<Atrium>)| rt.with_window("session:a", |other| act(other)).expect("the second window");

    // typed there, it is in the box here
    there(&mut rt, &|other| {
        draw(other);
        types(other, "message", "from the other window");
    });
    draw(&mut rt);
    assert_eq!(rt.state.message_box.text("a"), "from the other window");

    // said by the server, both draw it
    hears(&mut rt, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": "Seen in both" }));
    assert!(rt.accessibility_json().to_string().contains("Seen in both"));
    there(&mut rt, &|other| {
        draw(other);
        assert!(other.accessibility_json().to_string().contains("Seen in both"));
    });
}
