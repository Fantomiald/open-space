//! Going back in a conversation, going on from it elsewhere, the versions of its last answer, and the place it is left at.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rune::{Key, Mods};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, Outbox};
use snowkite_core::state::rewind::OwnMessage;

use super::{Window, at_end, bounds, draw, drawn, live, log, long, partial, press, say, server, start, tap, tree, wheel, window_on};

fn window(events: Vec<Value>) -> (Window, Receiver<String>) {
    let (outbox, _, sent) = Outbox::kept();
    (window_on(outbox, events), sent)
}

/// What was asked of the server, of this kind.
fn sent(messages: &Receiver<String>, kind: &str) -> Vec<Value> {
    messages.try_iter().map(|message| serde_json::from_str::<Value>(&message).expect("a message")).filter(|message| message["t"] == kind).collect()
}

fn session(rt: &mut Window, id: &str, more: Value) {
    let mut session = json!({ "id": id, "name": id, "title": "Work", "state": "wait", "resumable": true });
    session.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    server(rt, json!({ "t": "session", "session": session }));
}

fn end() -> Value {
    json!({ "k": "end", "ok": true, "ms": 1000 })
}

fn cut(from: u64, to: u64) -> Value {
    json!({ "k": "cut", "why": "rewind", "from": from, "to": to, "exchanges": 1, "files": 2 })
}

fn exchanges() -> Vec<Value> {
    vec![start("first question"), say("first answer"), end(), start("second question"), say("second answer"), end()]
}

/// Goes back before the second question, as the menu does, and what the server then says.
fn go_back(rt: &mut Window) {
    rt.update(|app, tx| {
        let message = app.state.items("a").iter().filter_map(OwnMessage::of).next_back();
        let (sent, effects) = app.state.go_back("a", 4, true, message);
        assert!(sent);
        app.apply(effects, tx);
    });
    live(rt, 7, cut(4, 6));
    session(rt, "a", json!({ "rewound": { "cut": 7 } }));
}

#[test]
fn going_back_leaves_a_line_that_undoes_it_until_the_next_message() {
    let (mut rt, messages) = window(exchanges());
    session(&mut rt, "a", json!({}));
    go_back(&mut rt);
    let said = tree(&mut rt);
    assert!(said.contains("1 exchange taken out, 2 files back to how they were"), "{said}");
    assert!(said.contains("first answer") && !said.contains("second answer"));
    assert_eq!(rt.state.message_box.text("a"), "second question", "ready to be edited");
    tap(&mut rt, "undo-7");
    assert_eq!(sent(&messages, "undoRewind"), [json!({ "t": "undoRewind", "sessionId": "a" })]);
    assert_eq!(rt.state.message_box.text("a"), "");
    live(&mut rt, 8, json!({ "k": "uncut", "of": 7 }));
    session(&mut rt, "a", json!({}));
    let said = tree(&mut rt);
    assert!(said.contains("second answer") && !said.contains("taken out"), "{said}");

    // once the user goes on from there, it can no longer be undone, and nothing says it was
    go_back_again(&mut rt);
    assert!(drawn(&rt, "undo-9"));
    session(&mut rt, "a", json!({}));
    assert!(!drawn(&rt, "undo-9") && !tree(&mut rt).contains("taken out"));
}

fn go_back_again(rt: &mut Window) {
    live(rt, 9, cut(1, 8));
    session(rt, "a", json!({ "rewound": { "cut": 9 } }));
}

#[test]
fn what_is_typed_when_the_message_comes_back_stays_and_the_undo_does_not_touch_it() {
    let (mut rt, _messages) = window(exchanges());
    session(&mut rt, "a", json!({}));
    rt.update(|_, tx| tx.focus_in("s-a", "message", false));
    draw(&mut rt);
    for letter in "half".chars() {
        press(&mut rt, Key::Text(letter.to_string()), Mods::default());
    }
    assert_eq!(rt.state.message_box.text("a"), "half", "the field has the keyboard");
    go_back(&mut rt);
    assert_eq!(rt.state.message_box.text("a"), "half\n\nsecond question");
    // the field has the keyboard, at its end
    press(&mut rt, Key::Text("!".into()), Mods::default());
    assert_eq!(rt.state.message_box.text("a"), "half\n\nsecond question!");
    tap(&mut rt, "undo-7");
    assert_eq!(rt.state.message_box.text("a"), "half\n\nsecond question!");
}

#[test]
fn an_undo_brings_nothing_new_and_moves_nothing_that_is_read() {
    let mut events = long(40);
    events.extend([start("last question"), say("last answer"), end()]);
    let (mut rt, _messages) = window(events);
    session(&mut rt, "a", json!({}));
    wheel(&mut rt, 1500.0);
    let row = (0..40).map(|i| format!("row-{i}")).find(|key| drawn(&rt, key) && bounds(&rt, key)[1] > bounds(&rt, "conversation")[1]).expect("a row");
    let at = bounds(&rt, &row);
    live(&mut rt, 44, cut(41, 43));
    session(&mut rt, "a", json!({ "rewound": { "cut": 44 } }));
    assert_eq!(bounds(&rt, &row), at);
    live(&mut rt, 45, json!({ "k": "uncut", "of": 44 }));
    session(&mut rt, "a", json!({}));
    assert_eq!(bounds(&rt, &row), at);
    assert!(!at_end(&rt), "a message of the user's that comes back was not sent now");
    assert!(!tree(&mut rt).contains("new message"), "{}", tree(&mut rt));
}

#[test]
fn what_came_and_was_cut_is_no_longer_counted_as_new() {
    let (mut rt, _messages) = window(long(40));
    wheel(&mut rt, 1500.0);
    live(&mut rt, 41, say("one"));
    live(&mut rt, 42, say("two"));
    assert!(tree(&mut rt).contains("2 new messages"), "{}", tree(&mut rt));
    live(&mut rt, 43, cut(42, 42));
    assert!(tree(&mut rt).contains("1 new message"), "{}", tree(&mut rt));
}

#[test]
fn a_new_session_from_a_message_names_the_one_it_goes_on_from_and_opens_it() {
    let (mut rt, _messages) = window(vec![json!({ "k": "forked", "from": "b", "name": "Iris" }), start("on"), say("yes")]);
    assert!(tree(&mut rt).contains("Goes on from “Iris”, the files were left as they are"), "{}", tree(&mut rt));
    tap(&mut rt, "forked-1");
    assert_eq!(rt.state.state.opened(), Some("b"));
    // gone: it is only named
    rt.update(|app, tx| app.show("a", tx));
    server(&mut rt, json!({ "t": "forgotten", "sessionId": "b" }));
    assert!(tree(&mut rt).contains("Iris") && !drawn(&rt, "forked-1"));
}

fn versions(shown: u64) -> Value {
    json!({ "versions": { "shown": shown, "list": [{ "from": 4, "to": 6, "model": "" }, { "from": 8, "to": 0, "model": "opus" }] } })
}

#[test]
fn the_versions_of_the_last_answer_are_gone_through_with_their_arrows() {
    let (mut rt, messages) = window(exchanges());
    server(&mut rt, json!({ "t": "models", "models": [{ "value": "default", "label": "Default (recommended)" }, { "value": "opus", "label": "Opus 5.6 (best)" }] }));
    session(&mut rt, "a", json!({}));
    assert!(!drawn(&rt, "version-previous"));
    session(&mut rt, "a", versions(1));
    let said = tree(&mut rt);
    for words in ["Versions of the answer", "2 / 2", "Opus 5.6", "Previous version", "Next version"] {
        assert!(said.contains(words), "{words} in {said}");
    }
    assert!(!said.contains("(best)"));
    let (line, arrows, buttons) = (bounds(&rt, "row-5"), bounds(&rt, "versions"), bounds(&rt, "turn-buttons"));
    assert!(
        (line[2] - buttons[2]).abs() < 1.0 && arrows[2] < bounds(&rt, "message-a-6-copy")[0] && arrows[0] > f32::midpoint(line[0], line[2]),
        "{arrows:?} at the end of {line:?}, clear of its words"
    );
    tap(&mut rt, "version-next");
    assert_eq!(sent(&messages, "showVersion"), [] as [Value; 0], "it is the last one");
    tap(&mut rt, "version-previous");
    assert_eq!(sent(&messages, "showVersion"), [json!({ "t": "showVersion", "sessionId": "a", "version": 0 })]);
    // with the keyboard
    session(&mut rt, "a", versions(0));
    rt.update(|_, tx| tx.focus("version-next", false));
    draw(&mut rt);
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(sent(&messages, "showVersion"), [json!({ "t": "showVersion", "sessionId": "a", "version": 1 })]);
    // the line of the turn is hidden by the settings: the arrows are not
    server(&mut rt, json!({ "t": "preferences", "preferences": { "language": "en", "turnDuration": false } }));
    assert!(drawn(&rt, "version-next"));
}

#[test]
fn an_answer_has_no_arrows_while_the_session_works_nor_in_a_pipeline_nor_with_another_agent() {
    let (mut rt, _messages) = window(exchanges());
    for more in [json!({ "state": "work" }), json!({ "team": { "runId": "r", "member": "dev" } }), json!({ "provider": "codex" }), json!({ "resumable": false })] {
        let mut with = versions(1);
        with.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        session(&mut rt, "a", with);
        assert!(!drawn(&rt, "version-previous"), "{more}");
    }
    // the last turn is no longer the last
    session(&mut rt, "a", versions(1));
    assert!(drawn(&rt, "version-previous"));
    live(&mut rt, 7, start("next"));
    assert!(!drawn(&rt, "version-previous"));
}

/// The sessions as tabs, "a" and "b" open, on "a".
fn tabs(rt: &mut Window) {
    server(rt, json!({ "t": "preferences", "preferences": { "language": "en", "sessionLayout": "tabs" } }));
    show(rt, "b");
    show(rt, "a");
}

fn show(rt: &mut Window, id: &str) {
    rt.update(|app, tx| app.show(id, tx));
    draw(rt);
}

/// What is read: the text of the row at the top of the conversation, and where it starts.
fn read(rt: &Window) -> (String, f32) {
    let [left, top, _, bottom] = bounds(rt, "conversation");
    let headings = rt.elements().into_iter().filter(|element| element.rect[0] >= left && element.rect[1] >= top && element.rect[1] < bottom);
    let first = headings.filter_map(|element| Some((element.text?.to_string(), element.rect[1]))).find(|(text, _)| text.starts_with("Part"));
    first.expect("a row in view")
}

#[test]
fn a_conversation_shown_again_is_where_it_was_left_whatever_came_meanwhile() {
    let (mut rt, _messages) = window(long(60));
    tabs(&mut rt);
    wheel(&mut rt, 2000.0);
    let place = read(&rt);
    assert!(!at_end(&rt));
    show(&mut rt, "b");
    for seq in 61..64 {
        live(&mut rt, seq, say("while away"));
    }
    show(&mut rt, "a");
    let now = read(&rt);
    assert!(now.0 == place.0 && (now.1 - place.1).abs() < 1.0, "{now:?} for {place:?}");
    assert!(tree(&mut rt).contains("3 new messages"), "{}", tree(&mut rt));
    tap(&mut rt, "latest");
    assert!(at_end(&rt));
    // left at its end, it is found at its end
    show(&mut rt, "b");
    live(&mut rt, 64, say("one more"));
    show(&mut rt, "a");
    assert!(at_end(&rt) && !drawn(&rt, "latest"));
}

#[test]
fn a_conversation_left_with_its_first_message_out_of_the_log_or_a_new_one_of_the_users_does_not_go_back() {
    let (mut rt, _messages) = window(long(60));
    tabs(&mut rt);
    wheel(&mut rt, 2000.0);
    show(&mut rt, "b");
    live(&mut rt, 61, start("sent from the phone"));
    show(&mut rt, "a");
    assert!(at_end(&rt), "the user's own message brings the view down");
    wheel(&mut rt, 2000.0);
    show(&mut rt, "b");
    live(&mut rt, 62, cut(2, 61));
    live(&mut rt, 63, say(&"line\n\n".repeat(80)));
    show(&mut rt, "a");
    assert_eq!(rt.scroll_offset_f64("feed-a").expect("the list").1, 0.0, "what was read is gone: from the top");
}

#[test]
fn the_place_waits_for_a_log_that_is_asked_again() {
    let (mut rt, _messages) = window(long(60));
    let others: Vec<Value> =
        ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m"].iter().map(|id| json!({ "id": id, "name": id, "title": "Work", "state": "wait" })).collect();
    server(&mut rt, json!({ "t": "hello", "sessions": others }));
    tabs(&mut rt);
    wheel(&mut rt, 2000.0);
    let place = read(&rt);
    rt.update(|app, tx| app.act(tx, |desk| desk.keep_tab("a")));
    for id in ["b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m"] {
        show(&mut rt, id);
        rt.update(|app, tx| app.act(tx, |desk| desk.keep_tab(id)));
    }
    assert!(rt.state.state.store.log("a").is_none(), "let go of");
    show(&mut rt, "a");
    server(&mut rt, log("a", long(62)));
    let now = read(&rt);
    assert!(now.0 == place.0 && (now.1 - place.1).abs() < 1.0, "{now:?} for {place:?}");
}

#[test]
fn a_message_being_written_when_the_user_goes_back_is_not_left_behind() {
    let (mut rt, _messages) = window(exchanges());
    session(&mut rt, "a", json!({}));
    partial(&mut rt, "half an answer");
    live(&mut rt, 7, json!({ "k": "state", "state": "wait" }));
    live(&mut rt, 8, cut(4, 7));
    let said = tree(&mut rt);
    assert!(!said.contains("half an answer") && said.contains("first answer"), "{said}");
}

/// One dot.
const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// A server that has the picture and one of the two files that were sent.
fn keeps_files() -> Link {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") && stream.read_line(&mut head).unwrap() > 0 {}
            let asked = head.split(' ').nth(1).unwrap_or_default();
            let (status, more, body) = match asked {
                "/attachments/dot.png" => ("200 OK", "", STANDARD.decode(DOT).unwrap()),
                "/uploads/0123456789abcdef/a%20b.csv" => ("200 OK", "", b"a,b".to_vec()),
                _ if asked.starts_with("/pair") => ("303 See Other", "Set-Cookie: poste_session=k\r\n", vec![]),
                _ => ("404 Not Found", "", vec![]),
            };
            let mut stream = stream.into_inner();
            write!(stream, "HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    link
}

#[test]
fn what_was_attached_comes_back_with_the_message_and_what_the_server_lost_is_said() {
    let file = |id: &str, name: &str| json!({ "id": id, "name": name });
    let mut events = exchanges();
    events[3] = json!({ "k": "start", "text": "second question", "images": ["dot.png"], "files": [file("0123456789abcdef/a b.csv", "a b.csv"), file("fedcba9876543210/gone.csv", "gone.csv")] });
    let (mut rt, messages) = window(events);
    rt.state.link = Some(keeps_files());
    session(&mut rt, "a", json!({}));
    go_back(&mut rt);
    for _ in 0..500 {
        if !rt.state.message_box.preparing("a") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        draw(&mut rt);
    }
    let (pictures, files) = rt.state.message_box.attached("a");
    assert_eq!(pictures.expect("the picture").len(), 1);
    assert_eq!(files, Some(vec!["0123456789abcdef/a b.csv".to_owned()]), "the file itself, not sent twice");
    let said = tree(&mut rt);
    assert!(said.contains("gone.csv") && said.contains("a b.csv"), "{said}");
    // sent again as it was
    press(&mut rt, Key::Enter, Mods::default());
    let again = sent(&messages, "send");
    assert_eq!((again.len(), &again[0]["text"], &again[0]["files"]), (1, &json!("second question"), &json!(["0123456789abcdef/a b.csv"])));
}
