use std::net::TcpStream;

use serde_json::json;
use tungstenite::{Message, WebSocket};

use super::screen::{Seat, Spot};
use super::tests::{Desk, device, simulator};

/// See `video/tests.rs`: four envelopes of a screen upright, then as many of the same turned.
const RECORDED: &[u8] = include_bytes!("../video/four_quarters_h264.bin");
/// The bytes of the first four.
const UPRIGHT: usize = 228;

fn played() -> Desk {
    Desk::opened(json!({ "simulators": { "a": device("iPhone 18", json!({})) } }), false)
}

/// The next video asked for, answered with these bytes.
fn answered(desk: &mut Desk, bytes: &[u8]) -> WebSocket<TcpStream> {
    let (address, stream) = desk.asked();
    assert_eq!(address, "/simulator/a/live");
    let mut socket = tungstenite::accept(stream).unwrap();
    socket.send(Message::binary(bytes.to_vec())).unwrap();
    socket
}

fn shown(desk: &mut Desk, size: [u32; 2]) {
    desk.until("the video", |rt| rt.state.simulator.views.get(&Spot::new(Seat::Panel, "a")).is_some_and(|view| view.shows() && view.video_size() == Some(size)));
}

#[test]
fn a_screen_plays_as_a_video_turns_with_the_device_and_goes_on_once_cut() {
    let mut desk = played();
    let mut socket = answered(&mut desk, &RECORDED[..UPRIGHT]);
    shown(&mut desk, [128, 256]);
    let waits = snowkite_core::words::t().session.simulator.steps.picture;
    assert!(!desk.reads(waits), "nothing is waited for");
    socket.send(Message::binary(RECORDED[UPRIGHT..].to_vec())).unwrap();
    shown(&mut desk, [256, 128]);

    drop(socket);
    let socket = answered(&mut desk, &RECORDED[..UPRIGHT]);
    assert!(!desk.reads(waits), "the last frame stays meanwhile");
    shown(&mut desk, [128, 256]);

    // the device started again has another video, not the last frame of the one before
    desk.says(&simulator("a", device("iPhone 18", json!({ "since": 2000 }))));
    let (_, _stream) = desk.asked();
    let view = &desk.rt.state.simulator.views[&Spot::new(Seat::Panel, "a")];
    assert_eq!((view.shows(), view.video_size()), (false, None));
    assert!(desk.reads(waits));
    drop(socket);
}

#[test]
fn a_video_nobody_sees_is_left() {
    let mut desk = played();
    let mut socket = answered(&mut desk, RECORDED);
    shown(&mut desk, [256, 128]);
    desk.rt.set_live_visible(false);
    desk.settled();
    assert!(socket.read().is_err(), "the server is left");
    desk.asks_nothing();
    desk.rt.set_live_visible(true);
    let _again = answered(&mut desk, RECORDED);
    shown(&mut desk, [256, 128]);
}

#[test]
fn a_video_that_does_not_show_leaves_its_place_to_the_pictures() {
    let mut desk = played();
    // refused, no video at all, then one that cannot be decoded
    drop(desk.asked());
    let _html = answered(&mut desk, b"<html>");
    let _broken = answered(&mut desk, &[0, 0, 0, 3, 1, 9, 9]);
    drop(desk.asked());
    let (address, stream) = desk.asked();
    assert_eq!(address, "/simulator/a/view");
    desk.paint(&stream);
    desk.until("the picture", |rt| rt.state.simulator.views.get(&Spot::new(Seat::Panel, "a")).is_some_and(|view| view.shows() && view.size() == (2, 1)));
    // and they stay
    drop(stream);
    assert_eq!(desk.asked().0, "/simulator/a/view");
}
