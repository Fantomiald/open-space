use std::path::PathBuf;
use std::time::{Duration, Instant, UNIX_EPOCH};

use rune::Key;
use serde_json::{Value, json};
use snowkite_core::words::t;

use super::tests::{Desk, device};
use crate::screens::shared::media::testing::Server;

const START: u64 = 1_797_791_400_000;

fn filmed(phase: &str) -> Value {
    json!({ "film": { "phase": phase, "since": START as f64 } })
}

fn made(id: &str) -> Value {
    json!({ "video": { "id": id, "ms": 14_400, "size": 2_500_000 } })
}

/// The window once the film has run for that long.
fn at(desk: &mut Desk, ms: u64) {
    desk.rt.set_wall_time(UNIX_EPOCH + Duration::from_millis(START + ms));
    desk.settled();
}

#[test]
fn a_film_says_its_time_and_ends_when_it_is_stopped_or_after_ten_minutes() {
    let words = &t().session.simulator.film;
    let mut desk = Desk::new(None, device(json!({})));
    at(&mut desk, 0);
    assert!(!desk.there("simulator-filming"));
    desk.device(filmed("starting"));
    assert!(desk.reads(words.phases.starting));
    desk.tap("simulator-film-stop");
    assert!(desk.said().is_empty(), "not before it runs");
    desk.device(filmed("on"));
    let mut last = 0;
    for (ms, said) in [(0, "0:00"), (14_500, "0:14"), (15_500, "0:15"), (599_500, "9:59"), (600_100, "10:00")] {
        desk.rt.advance_wall_time(Duration::from_millis(ms - last));
        desk.settled();
        last = ms;
        assert!(desk.reads(said), "{said}: {}", desk.tree());
    }
    // stopped by the server, at its longest
    desk.device(filmed("ending"));
    assert!(desk.reads(words.phases.ending) && !desk.reads("10:00"));
    desk.device(json!({ "video": { "id": "v1", "ms": 600_000, "size": 90_000_000 } }));
    assert!(!desk.there("simulator-filming") && desk.reads("10:00") && desk.reads(words.title));
    desk.device(filmed("on"));
    desk.tap("simulator-film-stop");
    assert_eq!(desk.said(), [json!({ "kind": "cut" })]);
    assert!(desk.there("simulator-filming"), "until the server says so");
}

#[test]
fn the_time_goes_by_itself() {
    let mut desk = Desk::new(None, device(json!({})));
    at(&mut desk, 200);
    desk.device(filmed("on"));
    assert!(desk.reads("0:00"));
    for said in ["0:01", "0:02"] {
        desk.rt.advance_wall_time(Duration::from_secs(1));
        desk.settled();
        assert!(desk.reads(said), "{said}");
    }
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

#[test]
fn a_film_is_played_in_the_place_of_the_picture_and_thrown_away() {
    let words = &t().session.simulator.film;
    let server = Server::start(&[("/simulator/a/film?v=v1", b"film")]);
    let mut desk = Desk::new(Some(server.link()), device(made("v1")));
    desk.tap("simulator-film-play-a");
    assert!(desk.there("simulator-player-a") && desk.node("simulator-player-a").unwrap()["role"] == "dialog");
    until(&mut desk, "come", |desk| desk.rt.state.simulator_eyes.film_here("a"));
    assert_eq!(desk.unnamed(), [""; 0]);
    // nothing goes to the device under it
    desk.key(Key::Escape);
    assert!(!desk.there("simulator-player-a") && desk.said().is_empty());
    desk.key(Key::Enter);
    assert!(desk.there("simulator-player-a"), "its button has the keyboard again");
    desk.tap("simulator-player-close");
    assert!(!desk.there("simulator-player-a"));
    desk.tap("simulator-film-drop");
    assert!(desk.said().is_empty(), "it asks first");
    desk.tap("sure-yes");
    assert_eq!(desk.said(), [json!({ "kind": "dropVideo" })]);
    desk.device(json!({}));
    assert!(!desk.reads(words.title));
}

#[test]
fn another_film_does_not_play_by_itself() {
    let server = Server::start(&[("/simulator/a/film?v=v1", b"film"), ("/simulator/a/film?v=v2", b"film")]);
    let mut desk = Desk::new(Some(server.link()), device(made("v1")));
    desk.tap("simulator-film-play-a");
    desk.device(filmed("on"));
    assert!(!desk.there("simulator-player-a") && desk.there("simulator-filming"));
    desk.device(made("v2"));
    assert!(!desk.there("simulator-player-a"));
    // nor once the panel comes back
    desk.tap("simulator-film-play-a");
    desk.tap("simulator-settings-a");
    desk.tap("simulator-settings-a");
    assert!(!desk.there("simulator-player-a"));
}

#[test]
fn a_film_that_cannot_be_read_says_so() {
    let words = &t().session.simulator.film;
    let server = Server::start(&[]);
    let mut desk = Desk::new(Some(server.link()), device(made("gone")));
    desk.tap("simulator-film-play-a");
    until(&mut desk, "said", |desk| desk.reads(words.failed));
    assert!(desk.there("simulator-player-close"));
}

#[test]
fn a_film_is_saved_where_the_user_says() {
    let words = &t().session.simulator.film;
    let server = Server::start(&[("/simulator/a/film?v=v1", b"the film")]);
    let mut desk = Desk::new(Some(server.link()), device(made("v1")));
    desk.tap("simulator-film-save");
    let (_, options) = desk.rt.file_dialog().expect("a dialog");
    assert_eq!(options.file_name, Some(format!("{}.mp4", words.name)));
    let file: PathBuf = std::env::temp_dir().join(format!("snowkite-film-{}.mp4", std::process::id()));
    desk.rt.resolve_file_dialog(Some(file.clone())).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while std::fs::read(&file).ok().as_deref() != Some(b"the film") {
        assert!(Instant::now() < end, "never written");
        desk.wait(0.02);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn the_menu_films_the_screen_until_it_is_filmed() {
    let mut desk = Desk::new(None, device(json!({})));
    let offered = |desk: &Desk| super::film_item(&desk.rt.state, "a").is_some();
    assert!(offered(&desk));
    desk.rt.update(|app, tx| super::film::start(app, "a", tx));
    assert_eq!(desk.said(), [json!({ "kind": "film" })]);
    desk.device(filmed("starting"));
    assert!(!offered(&desk));
}
