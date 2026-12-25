//! The old `device-answers.test.ts`, and a file still being sent to a device unlinked meanwhile.

use std::task::{Context, Waker};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::BodyExt;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::devices::linked::answers::{DeviceAnswers, Held};
use crate::machines::link::tests::{HOST, StandIn, local, session};
use crate::machines::link::{Machines, PairOptions};
use crate::web::http::{Body, reply};

/// An answer that says one thing and never ends, as a live picture.
fn live(held: Held) -> Body {
    let first = futures_util::stream::iter([Ok(Bytes::from_static(b"picture"))]);
    held.wrap(reply::stream(first.chain(futures_util::stream::pending())))
}

/// None: still running; Some(false): more of it; Some(true): cut.
fn next(body: &mut Body) -> Option<bool> {
    let frame = std::pin::pin!(body.frame());
    match std::future::Future::poll(frame, &mut Context::from_waker(Waker::noop())) {
        std::task::Poll::Pending => None,
        std::task::Poll::Ready(frame) => Some(frame.is_some_and(|frame| frame.is_err())),
    }
}

/// cuts what is still being sent to an unlinked device, and nothing of another
#[tokio::test]
async fn cuts_what_is_still_being_sent_to_an_unlinked_device() {
    let answers = DeviceAnswers::default();
    let mut bodies = [live(answers.hold("laptop")), live(answers.hold("laptop")), live(answers.hold("phone"))];
    for body in &mut bodies {
        assert_eq!(next(body), Some(false));
        assert_eq!(next(body), None);
    }
    answers.cut(&["laptop".to_owned()]);
    assert_eq!(bodies.each_mut().map(next), [Some(true), Some(true), None]);
    // one held after that is another link of the device
    let mut again = live(answers.hold("laptop"));
    assert_eq!(next(&mut again), Some(false));
    assert_eq!(next(&mut again), None);
}

/// stops sending a long file to a device unlinked in the middle of it
#[tokio::test]
async fn stops_sending_a_long_file_to_a_device_unlinked_meanwhile() {
    const SIZE: u64 = 64 * 1024 * 1024;
    local(async {
        let machine = StandIn::new().await;
        machine.add(session("s1", json!({})));
        std::fs::File::create(machine.folder().join("long.mp4")).unwrap().set_len(SIZE).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let machines = Machines::new(folder.path().join("machines.json"));
        let (offer, dial) = (machine.offer(), machine.dial());
        let on_code = |_: &str| drop(machine.approve(true));
        let paired = machines.pair(PairOptions { link: &offer, name: "laptop", on_code: &on_code, dial: &dial, poll: Duration::from_millis(5) }).await.unwrap();
        let cookie = machines.get(&paired.id).unwrap().cookie.unwrap();
        let device = cookie.expose().split_once('.').unwrap().0.to_owned();

        let mut socket = TcpStream::connect(("127.0.0.1", machine.web_port())).await.unwrap();
        let request = format!("GET /files/s1/long.mp4 HTTP/1.1\r\nHost: {HOST}\r\nCookie: os_device={}\r\nConnection: close\r\n\r\n", cookie.expose());
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut head = [0; 1024];
        socket.read_exact(&mut head).await.unwrap();
        assert!(head.starts_with(b"HTTP/1.1 200"), "{}", String::from_utf8_lossy(&head));
        machine.unlink(&device);
        let mut rest = Vec::new();
        // an error too: the connection was cut
        let _ = tokio::time::timeout(Duration::from_secs(10), socket.read_to_end(&mut rest)).await.expect("the answer ends");
        // what was on its way may still arrive: far from the whole file
        assert!((rest.len() as u64) < SIZE / 2, "the file went on: {} bytes", rest.len());
        machine.close();
    })
    .await;
}
