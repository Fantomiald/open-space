//! What the panel hands these places its message box for, drawn alone: a film attached, the session asked.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Runtime, Tx, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, News, Outbox};
use snowkite_core::protocol;
use snowkite_core::words::t;

use super::tests::device;
use super::{Draft, Sheet, SimulatorEyes, film, leave, list};
use crate::screens::shared::media::testing::Server;
use crate::{Place, Snowkite};

thread_local!(static HANDED: RefCell<Vec<(String, String)>> = const { RefCell::new(vec![]) });

fn attach(_: &mut Snowkite, draft: &str, file: PathBuf, _: &mut Tx) {
    let about = format!("{} {}", file.file_name().unwrap().to_string_lossy(), String::from_utf8(std::fs::read(&file).unwrap()).unwrap());
    HANDED.with_borrow_mut(|handed| handed.push((draft.to_owned(), about)));
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

fn fill(_: &mut Snowkite, draft: &str, words: &str, _: &mut Tx) {
    HANDED.with_borrow_mut(|handed| handed.push((draft.to_owned(), words.to_owned())));
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let draft = Draft { id: "room", attach, fill };
    col().w_full().h_full().children(film(app, "a", Some(draft), cx)).children(list(app, "a", Some(draft), cx))
}

fn window(link: Option<Link>, device: &Value) -> Runtime<Snowkite> {
    let (outbox, _, _) = Outbox::kept();
    let (_, news) = unbounded();
    let mut rt = Runtime::new(Snowkite::new(outbox, news, link, None), view, (600.0, 800.0), Env::new(true, 1.0));
    hears(
        &mut rt,
        &json!({
            "t": "hello", "simulatorSupport": "ready", "androidSupport": "noSdk", "simulators": { "a": device }, "sessions": [{ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }],
            "simulatorApps": { "a": { "apps": [{ "id": "x", "name": "Notes", "kind": "xcode" }], "chosen": "x", "phase": "idle", "configuration": "Debug", "bundleId": null } }
        }),
    );
    rt
}

fn draw(rt: &mut Runtime<Snowkite>) {
    for _ in 0..3 {
        rt.update(|app, tx| {
            let now = tx.clock();
            SimulatorEyes::poll(app, now, tx);
        });
        rt.frame(1.0 / 60.0);
    }
}

fn hears(rt: &mut Runtime<Snowkite>, message: &Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    draw(rt);
}

fn tap(rt: &mut Runtime<Snowkite>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}: {}", rt.accessibility_json()));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(rt);
}

fn until(rt: &mut Runtime<Snowkite>, what: &str, done: impl Fn(&Runtime<Snowkite>) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(rt) {
        assert!(Instant::now() < end, "never {what}: {}", rt.accessibility_json());
        std::thread::sleep(Duration::from_millis(5));
        draw(rt);
    }
}

fn handed() -> Vec<(String, String)> {
    HANDED.take()
}

fn filmed() -> Value {
    device(json!({ "video": { "id": "v1", "ms": 14_400, "size": 8 } }))
}

#[test]
fn a_film_goes_whole_to_the_message_box_even_once_it_is_thrown_away() {
    let server = Server::start(&[("/simulator/a/film?v=v1", b"the film")]);
    let mut rt = window(Some(server.link()), &filmed());
    // the server answers nothing meanwhile
    let held = server.heard.lock().unwrap();
    tap(&mut rt, "simulator-film-attach");
    tap(&mut rt, "simulator-film-attach");
    drop(held);
    hears(&mut rt, &json!({ "t": "simulator", "sessionId": "a", "simulator": device(json!({})) }));
    until(&mut rt, "handed", |rt| rt.state.simulator_eyes.attaching.is_empty());
    assert_eq!(handed(), [("room".to_owned(), format!("{}.mp4 the film", t().session.simulator.film.name))], "once, whole");
    assert_eq!(server.files_asked(), 1);
}

#[test]
fn a_film_that_does_not_come_says_so_and_can_be_asked_again() {
    let server = Server::start(&[]);
    let mut rt = window(Some(server.link()), &filmed());
    tap(&mut rt, "simulator-film-attach");
    until(&mut rt, "over", |rt| rt.state.simulator_eyes.attaching.is_empty());
    assert!(handed().is_empty());
    assert!(rt.state.state.desk.ui().toasts.iter().any(|toast| toast.text == t().session.simulator.film.failed));
    tap(&mut rt, "simulator-film-attach");
    until(&mut rt, "over", |rt| rt.state.simulator_eyes.attaching.is_empty());
    assert_eq!(server.files_asked(), 2);
}

#[test]
fn the_session_is_asked_to_name_what_has_no_name() {
    let words = &t().session.simulator.elements;
    let mut rt = window(None, &device(json!({})));
    rt.update(|app, _| {
        app.simulator_eyes.sheets.insert("a".into(), Sheet::Elements);
    });
    draw(&mut rt);
    let element = |kind: &str, named: bool| json!({ "type": kind, "role": "x", "label": "Log in", "value": "", "named": named, "enabled": true, "x": 0.254, "y": 0.5, "width": 0.1, "height": 0.1 });
    hears(&mut rt, &json!({ "t": "simulatorElements", "sessionId": "a", "udid": "U1", "elements": [element("Button", true), element("Image", false), element("Odd", false)] }));
    tap(&mut rt, "simulator-elements-ask");
    let list = format!("{}\n{}", (words.place)(words.roles.image, 25.0, 50.0), (words.place)("x", 25.0, 50.0));
    assert_eq!(handed(), [("room".to_owned(), (words.ask)("Notes", &list, "VoiceOver"))]);
}

#[test]
fn what_was_open_is_forgotten_when_the_panel_leaves_but_not_what_is_written() {
    let mut rt = window(None, &device(json!({})));
    rt.update(|app, _| {
        app.simulator_eyes.sheets.insert("a".into(), Sheet::Elements);
        app.simulator_eyes.sheets.insert("b".into(), Sheet::Notification);
        leave(app, "a");
        leave(app, "b");
    });
    assert_eq!(rt.state.simulator_eyes.sheets.into_iter().collect::<Vec<_>>(), [("b".to_owned(), Sheet::Notification)]);
}
