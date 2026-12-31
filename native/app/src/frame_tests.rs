//! The frame: its areas, the line that says whether the server is there, sessions side by side and windows of their own.

use crate::{Snowkite, app};
use futures::channel::mpsc::{UnboundedSender, unbounded};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use snowkite_core::Part;
use snowkite_core::net::link::{self, Link, News};
use snowkite_core::protocol;
use snowkite_core::state::desk::{self, AddonsPage, SettingsSection};
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;
use std::time::{Duration, Instant};

/// The window on news the test gives, with a server that is not there behind the way out.
fn window(part: Option<Part>) -> (Runtime<Snowkite>, UnboundedSender<News>) {
    let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
    let (send, news) = unbounded();
    let mut rt = app(Snowkite::new(outbox, news, None, part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    (rt, send)
}

fn message(value: serde_json::Value) -> News {
    News::Message(Box::new(protocol::parse(&value.to_string()).expect("a message")))
}

/// Frames until `done`: news comes from a thread of its own.
fn until(rt: &mut Runtime<Snowkite>, what: &str, done: impl Fn(&Runtime<Snowkite>) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        rt.frame(1.0 / 60.0);
        if done(rt) {
            return;
        }
        assert!(Instant::now() < end, "never {what}: {}", rt.accessibility_json());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Frames until the accessibility tree says `words`.
fn says(rt: &mut Runtime<Snowkite>, words: &str) {
    until(rt, words, |rt| rt.accessibility_json().to_string().contains(words));
}

#[test]
fn the_window_has_four_places() {
    let (mut rt, _send) = window(None);
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a")] }));
    // left, top, right, bottom
    let [rail, list, feed, composer] = ["rail-void", "list", "conversation", "composer"].map(|place| {
        let [x, y, w, h] = rt.presented(place).expect(place).0;
        [x, y, x + w, y + h]
    });
    assert!(rail[2] <= list[0] && list[2] <= feed[0] && feed[2] <= 1200.0, "side by side: {rail:?} {list:?} {feed:?}");
    assert!(composer[1] < 800.0 && feed[3] <= composer[1], "the box under the conversation: {feed:?} {composer:?}");
    assert!(feed[3] - feed[1] > 500.0, "the conversation has the room: {feed:?}");
}

#[test]
fn a_mark_says_that_the_server_is_not_there() {
    let (mut rt, send) = window(None);
    let away = t().common.header.disconnected;
    let is_back = |rt: &mut Runtime<Snowkite>| until(rt, "no mark", |rt| !rt.accessibility_json().to_string().contains(away));
    says(&mut rt, away);
    send.unbounded_send(message(json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] }))).unwrap();
    is_back(&mut rt);
    assert_eq!(rt.state.state.opened(), Some("a"), "the first session is opened");
    send.unbounded_send(News::Gone).unwrap();
    says(&mut rt, away);
    send.unbounded_send(message(json!({ "t": "hello", "sessions": [] }))).unwrap();
    is_back(&mut rt);
}

#[test]
fn a_server_that_says_no_is_not_taken_for_one_that_is_gone() {
    let (mut rt, send) = window(None);
    send.unbounded_send(News::Refused).unwrap();
    until(&mut rt, "refused", |rt| rt.state.state.store.connection() == Connection::Unpaired);
    assert!(rt.accessibility_json().to_string().contains(t().common.notices.unpaired));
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
fn draw(rt: &mut Runtime<Snowkite>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn hears(rt: &mut Runtime<Snowkite>, value: serde_json::Value) {
    let news = message(value);
    rt.update(|app, tx| app.hear(news, tx));
    draw(rt);
}

/// Sessions "a" and "b" side by side, each with a long conversation.
fn side_by_side() -> Runtime<Snowkite> {
    let (mut rt, _send) = window(None);
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    rt.update(|app, tx| app.show_beside("b", tx));
    hears(&mut rt, log("a"));
    hears(&mut rt, log("b"));
    rt
}

fn types(rt: &mut Runtime<Snowkite>, box_: &str, words: &str) {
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
    // the newest on the left, as in the page
    let [right, left] = ["s-a", "s-b"].map(|key| rt.presented(key).expect(key).0);
    assert!(left[0] + left[2] <= right[0] && left[2] > 250.0 && right[2] > 250.0, "side by side: {left:?} {right:?}");

    types(&mut rt, "s-a/composer/scroll/message", "for a");
    types(&mut rt, "s-b/composer/scroll/message", "for b");
    assert_eq!((rt.state.message_box.text("a"), rt.state.message_box.text("b")), ("for a", "for b"));

    let at_end = |rt: &Runtime<Snowkite>| (rt.scroll_at_bottom("feed-a"), rt.scroll_at_bottom("feed-b"));
    assert_eq!(at_end(&rt), (Some(true), Some(true)));
    rt.set_wheel_glide(false);
    rt.wheel(right[0] + right[2] / 2.0, right[1] + right[3] / 2.0, 900.0);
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
fn what_was_typed_before_there_was_a_session_stays_in_the_launcher() {
    let (mut rt, _send) = window(None);
    types(&mut rt, "launcher-field", "early");
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a")] }));
    assert_eq!(rt.state.message_box.text("a"), "");
    rt.update(|app, tx| app.close("a", tx));
    draw(&mut rt);
    assert!(rt.find("launcher-field").is_some() && rt.accessibility_json().to_string().contains("early"));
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
    let there = |rt: &mut Runtime<Snowkite>, act: &dyn Fn(&mut Runtime<Snowkite>)| rt.with_window("session:a", |other| act(other)).expect("the second window");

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

/// Rune's retained paint trips over a list that has just appeared when a listener redraws the same tree (a debug
/// assertion): the conversations of new sessions, with nothing or next to nothing to scroll.
#[test]
fn conversations_too_short_to_scroll_side_by_side_are_drawn() {
    for (count, said) in [(2, 0), (3, 0), (6, 0), (12, 0), (2, 1), (3, 1)] {
        let (mut rt, _send) = window(None);
        let ids: Vec<String> = (0..count).map(|n| format!("s{n}")).collect();
        hears(&mut rt, json!({ "t": "hello", "sessions": ids.iter().map(|id| session(id)).collect::<Vec<_>>() }));
        for id in &ids {
            rt.update(|app, tx| app.show_beside(id, tx));
            draw(&mut rt);
            if said > 0 {
                hears(&mut rt, json!({ "t": "log", "sessionId": id, "events": [{ "seq": 1, "ev": { "k": "say", "who": "chef", "text": "short" } }] }));
            }
        }
        hears(&mut rt, json!({ "t": "partial", "sessionId": "s0", "who": "chef", "text": "a first word" }));
        assert!(rt.accessibility_json().to_string().contains("a first word"), "{count} {said}");
    }
}

fn opened(rt: &Runtime<Snowkite>) -> Option<&str> {
    rt.state.state.opened()
}

#[test]
fn typing_in_a_column_gives_its_session_the_keyboard() {
    let mut rt = side_by_side();
    assert_eq!(opened(&rt), Some("b"));
    types(&mut rt, "s-a/composer/scroll/message", "x");
    assert_eq!(opened(&rt), Some("a"));
    rt.key(KeyEvent { key: Key::Command('f'), mods: Mods::CMD });
    draw(&mut rt);
    assert!(rt.find("s-a/feed/find/query").is_some() && rt.find("s-b/feed/find/query").is_none(), "the search is of the session typed in");
}

#[test]
fn a_press_or_a_focus_moved_by_keys_in_a_column_does_too() {
    let mut rt = side_by_side();
    // on the words of the left conversation, which take no focus of their own
    let [x, y, w, h] = rt.presented("s-a").expect("the left column").0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    draw(&mut rt);
    assert_eq!(opened(&rt), Some("a"));
    // a focus moved without a press, by Tab or by the app, in the window in front
    rt.window_focus(true);
    draw(&mut rt);
    rt.update(|_, tx| tx.focus_in("s-b", "message", true));
    draw(&mut rt);
    assert_eq!(opened(&rt), Some("b"));
    // the list is outside both columns
    let (x, y) = rt.find("list").expect("the list");
    rt.pointer_down(x, y + 300.0);
    rt.pointer_up(x, y + 300.0);
    draw(&mut rt);
    assert_eq!(opened(&rt), Some("b"));
}

#[test]
fn a_window_of_its_own_leaves_the_main_one_its_keyboard() {
    let mut rt = side_by_side();
    rt.update(|_, tx| crate::screens::window::out::open("a", tx));
    draw(&mut rt);
    // the main window was in front, then the other one is
    rt.window_focus(true);
    draw(&mut rt);
    rt.window_focus(false);
    draw(&mut rt);
    rt.with_window("session:a", |other| {
        draw(other);
        types(other, "message", "there");
    })
    .expect("the second window");
    draw(&mut rt);
    assert_eq!((opened(&rt), rt.state.message_box.text("a")), (Some("b"), "there"));
}

#[test]
fn closed_and_opened_again_the_window_comes_back_as_it_was_left() {
    let folder = std::env::temp_dir().join(format!("snowkite-remembers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let start = || {
        let (mut rt, _send) = window(None);
        rt.update(|app, _| app.remember(&folder));
        hears(&mut rt, json!({ "t": "hello", "sessions": [session("a"), session("b"), session("c")] }));
        rt
    };

    let mut rt = start();
    rt.update(|app, tx| {
        app.show("c", tx);
        app.act(tx, |desk| desk.set_project("/work"));
    });
    draw(&mut rt);
    let left = (rt.state.state.desk.shown().to_vec(), opened(&rt).map(str::to_owned));
    assert_eq!(left.0, ["c", "a"]);
    drop(rt);

    let rt = start();
    assert_eq!((rt.state.state.desk.shown().to_vec(), opened(&rt).map(str::to_owned)), left);
    assert_eq!(rt.state.state.desk.ui().project, "/work");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn each_page_takes_the_place_of_the_one_before() {
    let mut rt = side_by_side();
    let mut turn = |to: fn(&mut desk::Click)| {
        rt.update(|app, tx| app.act(tx, to));
        draw(&mut rt);
        ["tools", "mods", "pipelines", "settings"].into_iter().filter(|page| rt.find(&format!("page-{page}")).is_some()).collect::<Vec<_>>()
    };
    assert_eq!(turn(|desk| desk.open_addons(Some(AddonsPage::Tools))), ["tools"]);
    assert_eq!(turn(|desk| desk.open_addons(Some(AddonsPage::Mods))), ["mods"]);
    assert_eq!(turn(|desk| desk.open_teams(true, None)), ["pipelines"]);
    assert_eq!(turn(|desk| desk.open_settings(true, None, None)), ["settings"]);
    assert_eq!(turn(|desk| desk.open_settings(false, None, None)), ["pipelines"], "the settings lie over the page, as main's dialog");
    assert!(turn(|desk| desk.open_addons(None)) == ["pipelines"] && turn(|desk| desk.show("a")) == ["pipelines"], "a session shows beside, behind the page");
}

#[test]
fn what_was_left_on_a_view_and_a_section_that_are_no_more_opens_on_the_conversation_and_on_the_devices() {
    let folder = std::env::temp_dir().join(format!("snowkite-old-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("preferences.json"),
        json!({ "layout": { "columns": [["a"]], "selectedId": "a" }, "view": "agents", "panel": "agents", "panelClosed": false, "settingsSection": "machines" }).to_string(),
    )
    .unwrap();
    let (mut rt, _send) = window(None);
    rt.update(|app, _| app.remember(&folder));
    hears(&mut rt, json!({ "t": "hello", "sessions": [session("a")] }));
    assert!(rt.find("s-a/feed").is_some() && rt.find("work-a").is_none());
    rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Devices), None)));
    draw(&mut rt);
    assert!(rt.find("ghost-computer").is_some(), "the other computers are among the devices");
    let _ = std::fs::remove_dir_all(&folder);
}

/// the tests run side by side: one that chooses English changes no word of the others
#[test]
fn a_test_that_chooses_english_leaves_the_others_in_french() {
    std::thread::spawn(|| {
        snowkite_core::words::follow(Some("en"));
        assert_eq!(snowkite_core::words::language(), "en");
    })
    .join()
    .unwrap();
    assert_eq!(snowkite_core::words::language(), "fr");
}

/// Whatever the zoom, the panels joined side by side are on one picture, that of the frame they share.
#[test]
fn a_wallpaper_is_one_picture_across_the_panels() {
    let mut rt = side_by_side();
    rt.update(|app, _| app.look.wear_a_test_wallpaper());
    for steps in [0, 3, -5] {
        rt.update(|app, _| app.look.zoom_by(steps));
        draw(&mut rt);
        let [x, y, wide, _] = rt.state.look.wallpaper_seen_from("stack-frame");
        let zoom = rt.state.look.zoom();
        // the panel on the left starts in the corner of the frame; zoomed in far enough, one is shown alone
        let shown = ["s-a", "s-b"].map(|id| rt.presented(id).expect(id).0).into_iter().filter(|panel| panel[2] > 0.0);
        let left = shown.min_by(|one, other| one[0].total_cmp(&other[0])).expect("a panel");
        assert!((left[0] + x).abs() < 1.5 && (left[1] + y).abs() < 1.5, "at {zoom}: {left:?} {x} {y}");
        assert!((wide * zoom - 1200.0).abs() < 1.5, "at {zoom}: {wide}");
        rt.update(|app, _| app.look.zoom_reset());
    }
}
