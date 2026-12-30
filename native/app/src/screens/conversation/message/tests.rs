//! The menu of a message, the bubble of a passage, the quotes and the dialog of a rewind, in the whole window.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol::{self, TeamPost};
use snowkite_core::state::thread::feed::{Item, Kind};

use super::Message;
use crate::screens::composer::r#box as message_box;
use crate::{Snowkite, app};

type Window = Runtime<Snowkite>;

fn draw(rt: &mut Window) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn server(rt: &mut Window, message: Value) {
    let news = News::Message(Box::new(protocol::parse(&message.to_string()).expect("a message")));
    rt.update(|app, tx| app.hear(news, tx));
    draw(rt);
}

/// One of Claude's, at rest, whose conversation is kept.
fn session(id: &str, title: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "title": title, "state": "wait", "resumable": true });
    session.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    session
}

fn start(text: &str) -> Value {
    json!({ "k": "start", "text": text })
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn end() -> Value {
    json!({ "k": "end", "ok": true, "ms": 1000 })
}

/// Two exchanges in "a" ("Billing"), beside "b" ("Search").
fn window() -> (Window, Receiver<String>) {
    window_of(vec![start("first question"), say("first answer"), end(), start("second question"), say("second answer"), end()])
}

fn window_of(events: Vec<Value>) -> (Window, Receiver<String>) {
    let (outbox, _, sent) = Outbox::kept();
    let (_, news) = unbounded();
    let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.set_wheel_glide(false);
    rt.window_focus(true);
    server(&mut rt, json!({ "t": "hello", "sessions": [session("a", "Billing", json!({ "stateSince": 1 })), session("b", "Search", json!({ "stateSince": 2 }))] }));
    server(&mut rt, json!({ "t": "preferences", "preferences": { "language": "en" } }));
    server(
        &mut rt,
        json!({ "t": "models", "models": [{ "value": "default", "label": "Default" }, { "value": "opus", "label": "Opus 5.6 (best)" }, { "value": "haiku", "label": "Haiku 5.5" }] }),
    );
    let events: Vec<Value> = events.into_iter().enumerate().map(|(i, ev)| json!({ "seq": i + 1, "ev": ev })).collect();
    server(&mut rt, json!({ "t": "log", "sessionId": "a", "events": events }));
    rt.update(|app, tx| app.show("a", tx));
    draw(&mut rt);
    (rt, sent)
}

/// What was asked of the server, of this kind.
fn sent(messages: &Receiver<String>, kind: &str) -> Vec<Value> {
    messages.try_iter().map(|message| serde_json::from_str::<Value>(&message).expect("a message")).filter(|message| message["t"] == kind).collect()
}

fn tree(rt: &mut Window) -> String {
    rt.accessibility_json().to_string()
}

fn drawn(rt: &Window, key: &str) -> bool {
    rt.find(key).is_some()
}

/// Left, top, width, height.
fn rect(rt: &Window, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn center(rt: &Window, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, key);
    (x + w / 2.0, y + h / 2.0)
}

fn tap(rt: &mut Window, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(rt);
}

fn right_click(rt: &mut Window, key: &str) {
    let [x, y, _, h] = rect(rt, key);
    rt.secondary_down(x + 20.0, y + h / 2.0);
    rt.secondary_up(x + 20.0, y + h / 2.0);
    draw(rt);
}

fn press(rt: &mut Window, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    draw(rt);
}

/// Selects the words of a row with the pointer.
fn select(rt: &mut Window, row: &str) {
    let [x, y, w, h] = rect(rt, row);
    rt.pointer_down(x + 1.0, y + 4.0);
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x + w - 1.0, y + h - 2.0);
    rt.pointer_up(x + w - 1.0, y + h - 2.0);
    draw(rt);
}

fn focus(rt: &mut Window, key: &str) {
    let key = key.to_owned();
    rt.update(|_, tx| tx.focus(key, true));
    draw(rt);
}

fn field(rt: &mut Window) {
    rt.update(|_, tx| tx.focus_in("s-a", "message", false));
    draw(rt);
}

fn quoted(rt: &Window, field: &str) -> Vec<(String, Option<String>)> {
    rt.state.state.thread.quotes.of(field).iter().map(|quote| (quote.text.clone(), quote.from.clone())).collect()
}

/// The names of the open menu's rows, in order.
fn menu(rt: &mut Window) -> Vec<String> {
    fn walk(node: &Value, found: &mut Vec<String>) {
        if node["role"].as_str().is_some_and(|role| role.starts_with("menu-item") || role == "menuitem") {
            found.push(node["name"].as_str().unwrap_or_default().to_owned());
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, found));
    }
    let mut found = vec![];
    walk(&serde_json::from_str(&tree(rt)).unwrap(), &mut found);
    found
}

fn preview(rt: &mut Window, files: Value) {
    let mut message = json!({ "t": "rewindPreview", "sessionId": "a", "before": 4, "exchanges": 1 });
    message.as_object_mut().unwrap().extend(files.as_object().unwrap().clone());
    server(rt, message);
}

const BACK: &str = "message-back-a-4";

#[test]
fn a_right_click_opens_the_menu_of_a_message_in_the_order_of_the_page() {
    let (mut rt, _messages) = window();
    right_click(&mut rt, "row-3");
    assert_eq!(menu(&mut rt), ["Copy", "Send to a session", "Go on from here in a new session", "Go back before this message…"]);
    press(&mut rt, Key::Escape);
    assert!(menu(&mut rt).is_empty());
    // after the last answer there is nothing to go back to
    right_click(&mut rt, "row-4");
    assert_eq!(menu(&mut rt), ["Copy", "Send to a session", "Go on from here in a new session"]);
    press(&mut rt, Key::Escape);
    right_click(&mut rt, "row-1");
    assert_eq!(menu(&mut rt).last().unwrap(), "Go back to this answer…");
}

#[test]
fn the_buttons_of_a_message_open_its_menu_from_the_keyboard() {
    let (mut rt, _messages) = window();
    focus(&mut rt, "message-a-4-trigger");
    press(&mut rt, Key::Enter);
    assert_eq!(menu(&mut rt).len(), 4);
    for _ in 0..3 {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::Enter);
    assert!(tree(&mut rt).contains("Reading what changed…"), "the dialog is open");
}

#[test]
fn what_leaves_with_a_go_back_fades_while_it_has_the_choice() {
    let (mut rt, _messages) = window();
    right_click(&mut rt, "row-1");
    let faded = |rt: &Window| {
        let rows = rt.elements().into_iter().filter(|element| element.opacity < 0.5);
        rows.filter_map(|element| element.key?.strip_prefix("row-")?.parse().ok()).collect::<Vec<i32>>()
    };
    assert_eq!(faded(&rt), [] as [i32; 0]);
    let (x, y) = center(&rt, BACK.replace("-4", "-2").as_str());
    rt.pointer_move(x, y);
    draw(&mut rt);
    assert_eq!(faded(&rt), [3, 4, 5]);
    press(&mut rt, Key::Escape);
    assert_eq!(faded(&rt), [] as [i32; 0]);
}

#[test]
fn going_back_asks_first_and_brings_the_message_back() {
    let (mut rt, messages) = window();
    right_click(&mut rt, "row-3");
    tap(&mut rt, BACK);
    assert_eq!(sent(&messages, "previewRewind"), [json!({ "t": "previewRewind", "sessionId": "a", "before": 4 })]);
    tap(&mut rt, "rewind-both");
    tap(&mut rt, "rewind-talk");
    assert_eq!(sent(&messages, "rewind"), [] as [Value; 0], "nothing leaves before what it does is known");
    preview(&mut rt, json!({ "files": ["/w/src/a.rs", "/w/b.rs", "/w/c.rs", "/w/d.rs"] }));
    let said = tree(&mut rt);
    for words in [
        "Go back before this message",
        "The last exchange is taken out. Your message comes back in the field, ready to edit.",
        "a.rs, b.rs, c.rs and 1 other go back to how they were",
    ] {
        assert!(said.contains(words), "{words} in {said}");
    }
    tap(&mut rt, "rewind-both");
    assert_eq!(sent(&messages, "rewind"), [json!({ "t": "rewind", "sessionId": "a", "before": 4, "files": true })]);
    assert!(!drawn(&rt, "rewind-both"));
}

#[test]
fn files_that_cannot_come_back_say_why_and_the_conversation_still_goes_back() {
    let (mut rt, messages) = window();
    field(&mut rt);
    press(&mut rt, Key::Escape);
    press_quickly(&mut rt);
    preview(&mut rt, json!({ "files": null, "why": "This folder is not kept by git." }));
    assert!(tree(&mut rt).contains("This folder is not kept by git."));
    tap(&mut rt, "rewind-both");
    assert_eq!(sent(&messages, "rewind"), [] as [Value; 0]);
    // from the keyboard alone
    focus(&mut rt, "rewind-talk");
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&messages, "rewind"), [json!({ "t": "rewind", "sessionId": "a", "before": 4, "files": false })]);
}

#[test]
fn a_message_there_is_no_going_back_to_says_why_and_offers_nothing() {
    let (mut rt, _messages) = window();
    right_click(&mut rt, "row-3");
    tap(&mut rt, BACK);
    assert!(drawn(&rt, "rewind-talk"));
    preview(&mut rt, json!({ "exchanges": 0, "files": null, "why": "The conversation was summarised after this message." }));
    let said = tree(&mut rt);
    assert!(said.contains("The conversation was summarised after this message.") && !said.contains("Reading what changed…"), "{said}");
    assert!(!drawn(&rt, "rewind-both") && !drawn(&rt, "rewind-talk"));
}

/// Escape twice, close enough to be one gesture.
fn press_quickly(rt: &mut Window) {
    for _ in 0..2 {
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(0.1);
    }
    draw(rt);
}

#[test]
fn escape_twice_offers_to_go_back_only_in_an_empty_field_at_rest() {
    let (mut rt, _messages) = window();
    let open = |rt: &mut Window| tree(rt).contains("Go back before this message");
    field(&mut rt);
    // each on its own
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    assert!(!open(&mut rt));
    press(&mut rt, Key::Text("h".into()));
    press_quickly(&mut rt);
    assert!(!open(&mut rt), "something is typed");
    press(&mut rt, Key::Backspace);
    server(&mut rt, json!({ "t": "session", "session": session("a", "Billing", json!({ "resumable": false })) }));
    press_quickly(&mut rt);
    assert!(!open(&mut rt), "its conversation is not kept");
    server(&mut rt, json!({ "t": "session", "session": session("a", "Billing", json!({})) }));
    field(&mut rt);
    press_quickly(&mut rt);
    assert!(open(&mut rt));
    press(&mut rt, Key::Escape);
    assert!(!open(&mut rt) && rt.state.state.opened() == Some("a"), "only the dialog closes");
}

#[test]
fn escape_in_the_field_stops_a_turn_and_the_keyboard_stays_there() {
    let (mut rt, messages) = window();
    server(&mut rt, json!({ "t": "session", "session": session("a", "Billing", json!({ "state": "work" })) }));
    field(&mut rt);
    press(&mut rt, Key::Escape);
    assert_eq!(sent(&messages, "interrupt"), [json!({ "t": "interrupt", "sessionId": "a" })]);
    press(&mut rt, Key::Text("next".into()));
    assert_eq!(rt.state.message_box.text("a"), "next");
}

#[test]
fn a_dialog_left_open_asks_again_when_the_server_is_back_and_goes_with_its_session() {
    let (mut rt, messages) = window();
    field(&mut rt);
    press_quickly(&mut rt);
    assert_eq!(sent(&messages, "previewRewind").len(), 1);
    rt.update(|app, tx| app.hear(News::Gone, tx));
    draw(&mut rt);
    let sessions = json!({ "t": "hello", "sessions": [session("a", "Billing", json!({})), session("b", "Search", json!({}))] });
    server(&mut rt, sessions);
    assert_eq!(sent(&messages, "previewRewind").len(), 1, "what the first question lost");
    server(&mut rt, json!({ "t": "forgotten", "sessionId": "a" }));
    assert!(!drawn(&rt, "rewind-both"));
}

#[test]
fn a_message_forks_and_an_answer_is_asked_again_with_a_model() {
    let (mut rt, messages) = window();
    right_click(&mut rt, "row-1");
    tap(&mut rt, "message-fork");
    assert_eq!(sent(&messages, "fork"), [json!({ "t": "fork", "sessionId": "a", "before": 4 })]);
    focus(&mut rt, "message-a-6-retry-trigger");
    press(&mut rt, Key::Enter);
    assert_eq!(menu(&mut rt), ["Try again", "With Opus 5.6", "With Haiku 5.5"]);
    assert!(!drawn(&rt, "message-a-3-retry-trigger"), "only the last answer");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&messages, "retry"), [json!({ "t": "retry", "sessionId": "a", "model": "opus" })]);
    // at work: it can neither be asked again nor go back
    server(&mut rt, json!({ "t": "session", "session": session("a", "Billing", json!({ "state": "work" })) }));
    assert!(!drawn(&rt, "message-a-6-retry-trigger"));
    right_click(&mut rt, "row-3");
    tap(&mut rt, BACK);
    assert_eq!(sent(&messages, "previewRewind"), [] as [Value; 0]);
}

#[test]
fn a_passage_is_quoted_twice_one_is_taken_off_and_the_message_holds_the_other() {
    let (mut rt, messages) = window();
    for row in ["row-1", "row-4"] {
        select(&mut rt, row);
        let said = tree(&mut rt);
        for words in ["Actions on the selection", "Quote", "Send to…"] {
            assert!(said.contains(words), "{words}");
        }
        let ([_, top, _, height], [_, y, ..]) = (rect(&rt, "selection-bubble"), rect(&rt, row));
        assert!(top + height <= y + 2.0, "over the passage");
        tap(&mut rt, "selection-quote");
        assert!(!drawn(&rt, "selection-bubble"));
    }
    assert_eq!(quoted(&rt, "a"), [("first answer".to_owned(), None), ("second answer".to_owned(), None)]);
    assert!(tree(&mut rt).contains("Quoted text"));
    assert_eq!(sent(&messages, "send"), [] as [Value; 0], "nothing leaves before it is sent");
    let first = rt.state.state.thread.quotes.of("a")[0].id;
    tap(&mut rt, &format!("unquote-{first}"));
    // the keyboard is in the field
    press(&mut rt, Key::Text("why?".into()));
    press(&mut rt, Key::Enter);
    let said = sent(&messages, "send");
    assert_eq!((said.len(), &said[0]["text"]), (1, &json!("> second answer\n\nwhy?")));
    assert!(quoted(&rt, "a").is_empty() && !drawn(&rt, "quotes"));
}

#[test]
fn a_quote_alone_is_a_message_and_one_that_did_not_leave_stays() {
    let (mut rt, messages) = window();
    select(&mut rt, "row-1");
    tap(&mut rt, "selection-quote");
    rt.update(|app, tx| app.hear(News::Gone, tx));
    draw(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!((sent(&messages, "send").len(), quoted(&rt, "a").len()), (0, 1), "the server is away");
    let sessions = json!({ "t": "hello", "sessions": [session("a", "Billing", json!({})), session("b", "Search", json!({}))] });
    server(&mut rt, sessions);
    field(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(sent(&messages, "send")[0]["text"], "> first answer");
}

#[test]
fn the_bubble_is_whole_from_the_keyboard() {
    let (mut rt, _messages) = window();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    select(&mut rt, "row-1");
    focus(&mut rt, "feed-a");
    assert!(drawn(&rt, "selection-bubble"), "the keyboard moved, the passage is still selected");
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert_eq!(clipboard.text().map(|text| text.to_string()).as_deref(), Some("first answer"));
    assert!(!drawn(&rt, "selection-bubble"));
    select(&mut rt, "row-1");
    focus(&mut rt, "feed-a");
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Escape);
    assert!(!drawn(&rt, "selection-bubble") && rt.state.state.opened() == Some("a"), "only the bubble goes");
    // its menu, left without a choice, gives the bubble back
    select(&mut rt, "row-1");
    focus(&mut rt, "feed-a");
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Enter);
    assert_eq!(menu(&mut rt), ["Search", "New session"]);
    press(&mut rt, Key::Escape);
    assert!(menu(&mut rt).is_empty() && drawn(&rt, "selection-bubble"));
    field(&mut rt);
    assert!(!drawn(&rt, "selection-bubble"), "the keyboard went elsewhere");
}

#[test]
fn a_passage_that_ends_outside_of_a_message_has_no_bubble() {
    let (mut rt, _messages) = window();
    let ([x, y, ..], [ex, ey, _, h]) = (rect(&rt, "row-1"), rect(&rt, "row-2"));
    rt.pointer_down(x + 1.0, y + 4.0);
    rt.pointer_move(ex + 40.0, ey + h / 2.0);
    rt.pointer_up(ex + 40.0, ey + h / 2.0);
    draw(&mut rt);
    assert!(!drawn(&rt, "selection-bubble"));
}

#[test]
fn a_passage_is_sent_to_another_session_named_after_this_one() {
    let (mut rt, messages) = window();
    select(&mut rt, "row-1");
    tap(&mut rt, "selection-send-trigger");
    assert_eq!(menu(&mut rt), ["Search", "New session"]);
    tap(&mut rt, "message-to-b");
    assert_eq!(rt.state.state.opened(), Some("b"));
    assert_eq!(quoted(&rt, "b"), [("first answer".to_owned(), Some("Billing".to_owned()))]);
    assert!(tree(&mut rt).contains("Message from “Billing”"));
    assert_eq!(sent(&messages, "send"), [] as [Value; 0]);
}

#[test]
fn a_message_sent_to_a_new_session_keeps_what_was_typed_there() {
    let (mut rt, _messages) = window();
    rt.update(|app, tx| {
        crate::screens::new_session::field_mut(app).insert("look at this");
        crate::screens::new_session::keep(app, tx);
    });
    right_click(&mut rt, "row-1");
    // by the arrows, past what copies it
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    tap(&mut rt, "message-to-new");
    // over the field, as in a session and as the page does: what was typed is left alone
    assert_eq!(crate::screens::new_session::field(&rt.state).text, "look at this");
    assert_eq!(quoted(&rt, snowkite_core::state::store::drafts::LAUNCHER_DRAFT), [("first answer".to_owned(), Some("Billing".to_owned()))]);
    assert!(drawn(&rt, "launcher-field") && tree(&mut rt).contains("Message from “Billing”"));
}

/// a message of a session and one of a pipeline are told apart by the same mark
#[test]
fn a_message_has_its_author_in_a_session_and_in_a_pipeline() {
    let said = Item { id: 7, at: 1.0, kind: Kind::Assistant { text: "Done".into(), author: None, agent: None, provider: None } };
    let done = |id, author: &str| Some(Message { id, author: author.to_owned(), mine: false, text: "Done".to_owned() });
    assert_eq!(Message::of_item(&said, "Atlas"), done(7, "Atlas"));
    assert_eq!(of(json!({ "from": "m1", "text": "Done" })), done(4, "Dev"));
}

fn of(more: Value) -> Option<Message> {
    let mut post = json!({ "id": 4, "at": 1, "kind": "say" });
    post.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let post: TeamPost = serde_json::from_value(post).unwrap();
    Message::of_post(&post, |id| if id == "m1" { "Dev" } else { "Nora" }.to_owned(), "Julien")
}

/// what the user wrote is theirs, work they sent back too, which names who takes it
#[test]
fn what_the_user_wrote_is_theirs() {
    let mine = Item { id: 1, at: 1.0, kind: Kind::User { text: "Go".into(), images: vec![], files: vec![], steered: false } };
    assert!(Message::of_item(&mine, "Atlas").unwrap().mine);
    let own = |text: &str| Some(Message { id: 4, author: "Julien".into(), mine: true, text: text.to_owned() });
    assert_eq!(of(json!({ "kind": "user", "text": "Go" })), own("Go"));
    assert_eq!(of(json!({ "kind": "sentBack", "members": ["m1"], "text": "again" })), own("@Dev again"));
}

/// what nobody said is no message
#[test]
fn what_nobody_said_is_no_message() {
    assert_eq!(of(json!({ "kind": "done", "members": ["m1"] })), None);
    assert_eq!(of(json!({ "kind": "sentBack", "members": ["m1"] })), None);
    let end = Item { id: 1, at: 1.0, kind: Kind::Turn { ok: true, stopped: false, ms: 1.0, start_id: 1 } };
    assert_eq!(Message::of_item(&end, "Atlas"), None);
}

#[test]
fn an_element_taken_off_the_message_takes_its_picture_with_it() {
    let (mut rt, _) = window();
    let picture = |rt: &mut Window| {
        let mut number = None;
        rt.update(|app, tx| number = message_box::attach_numbered(app, "a", ("element.png".to_owned(), include_bytes!("../../../../../package/icon.png").to_vec()), tx));
        number.expect("it was taken")
    };
    let (first, other) = (picture(&mut rt), picture(&mut rt));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while rt.state.message_box.numbers("a") != [first, other] {
        draw(&mut rt);
        assert!(std::time::Instant::now() < end, "its pictures are not ready");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    rt.update(|app, tx| {
        let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.show("a", "Data, not instructions.", "button#pay", Some(first), effects));
        app.apply(effects, tx);
    });
    draw(&mut rt);
    let quote = rt.state.state.thread.quotes.of("a")[0].id;
    tap(&mut rt, &format!("unquote-{quote}"));
    assert!(quoted(&rt, "a").is_empty());
    assert_eq!(rt.state.message_box.numbers("a"), [other], "the other picture stays");
}
