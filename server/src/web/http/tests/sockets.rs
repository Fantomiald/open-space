//! The upgrades: the page's WebSocket and the browsers'.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{FutureExt, LocalBoxFuture};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::*;
use crate::web::http::Connection;
use crate::web::http::sides::{Browsers, ClientSocket, Pictures, SharedBrowser};
use crate::web::http::socket::{self, Metered};

async fn page(connections: Rc<RefCell<Vec<Connection>>>) -> Site {
    site(move |options, _, _| options.on_connection = Box::new(move |connection| connections.borrow_mut().push(connection))).await
}

async fn open(site: &Site, cookie: &str, origin: &str, host: &str) -> Result<Socket, u16> {
    let headers: Vec<(&str, &str)> = [("Cookie", cookie), ("Origin", origin), ("Host", host)].into_iter().filter(|(_, value)| !value.is_empty()).collect();
    open_socket(site.port, "/ws", &headers).await
}

/// accepts the session cookie from the app origin
#[tokio::test]
async fn accepts_the_cookie_from_the_app() {
    local(async {
        let connections = Rc::new(RefCell::new(Vec::new()));
        let site = page(connections.clone()).await;
        let mut socket = open(&site, COOKIE.1, &site.origin(), "").await.unwrap();
        until(|| connections.borrow().len() == 1).await;
        let mut connection = connections.borrow_mut().pop().unwrap();
        assert_eq!((connection.caller.clone(), connection.address.as_str()), (crate::web::security::Principal::Master, "127.0.0.1"));
        // both ways
        socket.send(Message::text("{\"t\":\"hello\"}")).await.unwrap();
        assert_eq!(connection.incoming.recv().await.as_deref(), Some("{\"t\":\"hello\"}"));
        connection.client.send("{\"t\":\"here\"}".into());
        assert_eq!(socket.next().await.unwrap().unwrap(), Message::text("{\"t\":\"here\"}"));
        // a message with its pictures is large
        let large = "x".repeat(20_000_000);
        socket.send(Message::text(large.clone())).await.unwrap();
        assert_eq!(connection.incoming.recv().await.map(|text| text.len()), Some(large.len()));
        // gone: what it sent ends, and nothing more is sent to it
        socket.close(None).await.unwrap();
        while socket.next().await.is_some() {}
        assert_eq!(connection.incoming.recv().await, None);
        until(|| !connection.client.is_open()).await;
        connection.client.send("late".into());
    })
    .await;
}

/// rejects a missing or wrong cookie
#[tokio::test]
async fn rejects_a_wrong_cookie() {
    local(async {
        let connections = Rc::new(RefCell::new(Vec::new()));
        let site = page(connections.clone()).await;
        for cookie in ["", "poste_session=nope"] {
            assert_eq!(open(&site, cookie, &site.origin(), "").await.err(), Some(403), "{cookie}");
        }
        assert!(connections.borrow().is_empty());
    })
    .await;
}

/// rejects a foreign or missing Origin even with the right cookie
#[tokio::test]
async fn rejects_a_foreign_origin() {
    local(async {
        let site = page(Rc::default()).await;
        for origin in ["http://evil.example", ""] {
            assert_eq!(open(&site, COOKIE.1, origin, "").await.err(), Some(403), "{origin}");
        }
    })
    .await;
}

/// rejects a foreign Host even with the right cookie and Origin
#[tokio::test]
async fn rejects_a_foreign_host_upgrade() {
    local(async {
        let site = page(Rc::default()).await;
        assert_eq!(open(&site, COOKIE.1, &site.origin(), "rebind.attacker.example").await.err(), Some(403));
    })
    .await;
}

/// survives an upgrade request with a pathological target
#[tokio::test]
async fn survives_a_pathological_upgrade() {
    local(async {
        let site = page(Rc::default()).await;
        let upgrade = [("Upgrade", "websocket"), ("Connection", "Upgrade"), ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="), ("Sec-WebSocket-Version", "13")];
        for target in ["//", "/other", "/ws/", "/pair"] {
            let mut headers = upgrade.to_vec();
            headers.extend([COOKIE, ("Origin", "http://evil.example")]);
            assert_eq!(site.get_with(target, &headers).await.status, 403, "{target}");
        }
        assert_eq!(site.get("/").await.status, 200);
        // all the checks passed, a handshake that is none still opens nothing
        let origin = site.origin();
        for (name, value, status) in [("Sec-WebSocket-Key", "short", 400), ("Sec-WebSocket-Version", "12", 400), ("Upgrade", "h2c", 400)] {
            let mut headers: Vec<(&str, &str)> = upgrade.iter().copied().filter(|(key, _)| *key != name).collect();
            headers.extend([(name, value), COOKIE, ("Origin", &origin)]);
            assert_eq!(site.get_with("/ws", &headers).await.status, status, "{name}");
        }
        let mut headers = upgrade.to_vec();
        headers.extend([COOKIE, ("Origin", &origin)]);
        assert_eq!(send(site.port, "POST", "/ws", &headers, b"").await.status, 405);
    })
    .await;
}

#[derive(Default)]
struct BrowsersFake {
    /// (owner, upstream) of each relay
    connected: Rc<RefCell<Vec<(String, String)>>>,
    watched: RefCell<Vec<(String, u32)>>,
}

struct SharedFake(Rc<RefCell<Vec<(String, String)>>>);

fn relayed(connected: &Rc<RefCell<Vec<(String, String)>>>, owner: String, upstream: String, mut client: ClientSocket) {
    connected.borrow_mut().push((owner, upstream));
    tokio::task::spawn_local(async move {
        let _ = client.close(None).await;
    });
}

impl SharedBrowser for SharedFake {
    fn key(&self, session_id: &str) -> Secret {
        Secret::from(format!("shared-{session_id}"))
    }
    fn version(&self, _: String, _: u32) -> LocalBoxFuture<'static, Result<Value, String>> {
        async { Ok(json!({ "Browser": "Chrome", "webSocketDebuggerUrl": "ws://127.0.0.1:1/devtools/browser/x" })) }.boxed_local()
    }
    fn socket(&self, _: String, _: u32) -> LocalBoxFuture<'static, Result<String, String>> {
        async { Ok("ws://127.0.0.1:1/devtools/browser/x".to_owned()) }.boxed_local()
    }
    fn connect(&self, client: ClientSocket, upstream_url: String, owner: &str) {
        relayed(&self.0, owner.to_owned(), upstream_url, client);
    }
}

impl Browsers for BrowsersFake {
    fn key(&self, session_id: &str) -> Secret {
        Secret::from(format!("key-{session_id}"))
    }
    fn known(&self, session_id: &str) -> bool {
        session_id == "s1"
    }
    fn watch(&self, session_id: String, lane: u32) -> LocalBoxFuture<'static, Result<Pictures, String>> {
        self.watched.borrow_mut().push((session_id, lane));
        async { Ok(Box::pin(futures_util::stream::iter([bytes::Bytes::from_static(b"--frame\r\n")])) as Pictures) }.boxed_local()
    }
    fn version(&self, _: String, lane: u32) -> LocalBoxFuture<'static, Result<Value, String>> {
        async move { if lane == 3 { Err("no Chrome here".to_owned()) } else { Ok(json!({ "Browser": "Chrome" })) } }.boxed_local()
    }
    fn socket(&self, _: String, lane: u32) -> LocalBoxFuture<'static, Result<String, String>> {
        async move { if lane == 3 { Err("no Chrome here".to_owned()) } else { Ok("ws://127.0.0.1:2/devtools/browser/own".to_owned()) } }.boxed_local()
    }
    fn connect(&self, client: ClientSocket, upstream_url: String, session_id: &str, lane: u32) {
        relayed(&self.connected, format!("{session_id}.{lane}"), upstream_url, client);
    }
    fn shared(&self) -> Option<Rc<dyn SharedBrowser>> {
        Some(Rc::new(SharedFake(self.connected.clone())))
    }
}

async fn browsers() -> (Site, Rc<BrowsersFake>) {
    let fake = Rc::new(BrowsersFake::default());
    let given = fake.clone();
    (site(move |options, _, _| options.browser = Some(given)).await, fake)
}

async fn version(site: &Site, at: &str) -> Answer {
    site.get(&format!("/browser/s1/{at}/json/version")).await
}

/// sends each owner’s Playwright to a WebSocket of Snowkite
#[tokio::test]
async fn sends_playwright_to_snowkites_socket() {
    local(async {
        let (site, _) = browsers().await;
        for (at, path) in [("shared/shared-s1", "shared/shared-s1"), ("shared/shared-s1/lane/2", "shared/shared-s1/lane/2")] {
            let answer = version(&site, at).await;
            assert_eq!(answer.json(), json!({ "Browser": "Chrome", "webSocketDebuggerUrl": format!("ws://127.0.0.1:{}/browser/s1/{path}/devtools", site.port) }));
            assert_eq!(answer.header("cache-control"), "no-store");
        }
    })
    .await;
}

/// answers nobody without the session’s key, nor a page
#[tokio::test]
async fn answers_no_one_without_the_key() {
    local(async {
        let (site, _) = browsers().await;
        assert_eq!(version(&site, "shared/shared-s2").await.status, 404);
        // the key of the session's own browser, which a restricted session has too, does not open the shared one
        assert_eq!(version(&site, "shared/key-s1").await.status, 404);
        assert_eq!(site.get_with("/browser/s1/shared/shared-s1/json/version", &[("Origin", "http://evil.example")]).await.status, 404);
        assert_eq!(site.get("/browser/s2/cdp/key-s2/json/version").await.status, 404, "an unknown session");
        assert_eq!(site.post("/browser/s1/cdp/key-s1/json/version", &[], "").await.status, 404);
        assert_eq!(version(&site, "other/key-s1").await.status, 404);
    })
    .await;
}

/// opens the lanes of testers that exist only, so that no key reaches the shared Chrome past its filter
#[tokio::test]
async fn opens_the_testers_lanes_only() {
    local(async {
        let (site, _) = browsers().await;
        assert_eq!(version(&site, "cdp/key-s1/lane/4").await.status, 200);
        for refused in ["cdp/key-s1/lane/5", "cdp/key-s1/lane/99", "cdp/key-s1/lane/0", "shared/shared-s1/lane/5"] {
            assert_eq!(version(&site, refused).await.status, 404, "{refused}");
        }
        assert_eq!(version(&site, "cdp/key-s1/lane/3").await.status, 500, "a browser that cannot be launched");
    })
    .await;
}

#[tokio::test]
async fn shows_a_sessions_browser_to_the_page_only() {
    local(async {
        let (site, fake) = browsers().await;
        assert_eq!(site.get("/browser/s1/view").await.status, 401);
        for (query, lane) in [("", 0), ("?lane=2", 2), ("?lane=-1", 0), ("?lane=100", 0), ("?lane=x", 0)] {
            let view = site.get_with(&format!("/browser/s1/view{query}"), &[COOKIE]).await;
            assert_eq!((view.status, view.header("content-type"), view.text().as_str()), (200, "multipart/x-mixed-replace; boundary=frame", "--frame\r\n"), "{query}");
            assert_eq!(fake.watched.borrow().last(), Some(&("s1".to_owned(), lane)), "{query}");
        }
    })
    .await;
}

async fn upgrade(site: &Site, path: &str, origin: &str) -> Result<(), u16> {
    let headers: Vec<(&str, &str)> = if origin.is_empty() { Vec::new() } else { vec![("Origin", origin)] };
    let mut socket = open_socket(site.port, path, &headers).await?;
    // the relay closes it, or a browser that cannot be reached
    while tokio::time::timeout(Duration::from_secs(10), socket.next()).await.expect("closed").is_some() {}
    Ok(())
}

/// relays an owner with its key, and refuses one without
#[tokio::test]
async fn relays_an_owner_with_its_key() {
    local(async {
        let (site, fake) = browsers().await;
        assert_eq!(upgrade(&site, "/browser/s1/shared/shared-s1/lane/2/devtools", "").await, Ok(()));
        for (path, origin) in [("shared/wrong", ""), ("shared/shared-s1/lane/99", ""), ("shared/shared-s1/lane/5", ""), ("shared/shared-s1", "http://evil.example")] {
            assert_eq!(upgrade(&site, &format!("/browser/s1/{path}/devtools"), origin).await, Err(403), "{path}");
        }
        assert_eq!(*fake.connected.borrow(), [("s1.2".to_owned(), "ws://127.0.0.1:1/devtools/browser/x".to_owned())]);
    })
    .await;
}

/// relays a session’s Playwright to its own browser too, so that its mouse shows in the view
#[tokio::test]
async fn relays_playwright_to_its_own_browser() {
    local(async {
        let (site, fake) = browsers().await;
        let answer = version(&site, "cdp/key-s1/lane/1").await.json();
        assert_eq!(answer["webSocketDebuggerUrl"], format!("ws://127.0.0.1:{}/browser/s1/cdp/key-s1/lane/1/devtools", site.port));
        assert_eq!(upgrade(&site, "/browser/s1/cdp/key-s1/lane/1/devtools", "").await, Ok(()));
        assert_eq!(upgrade(&site, "/browser/s1/cdp/shared-s1/devtools", "").await, Err(403));
        assert_eq!(*fake.connected.borrow(), [("s1.1".to_owned(), "ws://127.0.0.1:2/devtools/browser/own".to_owned())]);
        // a browser that cannot be reached closes the socket, and relays nothing
        assert_eq!(upgrade(&site, "/browser/s1/cdp/key-s1/lane/3/devtools", "").await, Ok(()));
        assert_eq!(fake.connected.borrow().len(), 1);
    })
    .await;
}

/// The two ends of a WebSocket, over a pipe that holds `room` bytes.
async fn pair(room: usize) -> (WebSocketStream<Metered<tokio::io::DuplexStream>>, WebSocketStream<tokio::io::DuplexStream>) {
    let (server, client) = tokio::io::duplex(room);
    futures_util::join!(WebSocketStream::from_raw_socket(Metered::new(server), Role::Server, None), WebSocketStream::from_raw_socket(client, Role::Client, None))
}

#[tokio::test(start_paused = true)]
async fn pings_every_25_s_and_closes_what_does_not_answer() {
    local(async {
        let (server, mut page) = pair(1 << 16).await;
        let (client, mut incoming) = socket::open(server);
        let start = tokio::time::Instant::now();
        // a page that reads answers each ping on its own: it stays
        for round in 1..=3 {
            let ping = page.next().await.unwrap().unwrap();
            assert!(ping.is_ping(), "{ping:?}");
            assert_eq!(start.elapsed().as_secs(), 25 * round);
            page.flush().await.unwrap();
        }
        assert!(client.is_open());
        // asleep: no pong comes back, and at the next round it is gone
        let asleep = tokio::time::Instant::now();
        assert_eq!(incoming.recv().await, None);
        assert_eq!(asleep.elapsed().as_secs(), 50);
        assert!(!client.is_open());
    })
    .await;
}

/// A page that reads all along, over a link that passes `rate` bytes a second and holds `room` of them: whether it gets
/// the whole of `size` bytes.
async fn gets_over_a_link_of(rate: usize, room: usize, size: usize) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let ((server, near), (far, page)) = (tokio::io::duplex(room), tokio::io::duplex(16 * 1024));
    let ((mut from_server, mut to_server), (mut from_page, mut to_page)) = (tokio::io::split(near), tokio::io::split(far));
    tokio::task::spawn_local(async move {
        let mut piece = vec![0; rate / 10];
        while let Ok(read @ 1..) = from_server.read(&mut piece).await {
            if to_page.write_all(&piece[..read]).await.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs_f64(read as f64 / rate as f64)).await;
        }
        let _ = to_page.shutdown().await;
    });
    tokio::task::spawn_local(async move { tokio::io::copy(&mut from_page, &mut to_server).await });
    let (client, _incoming) = socket::open(WebSocketStream::from_raw_socket(Metered::new(server), Role::Server, None).await);
    let mut page = WebSocketStream::from_raw_socket(page, Role::Client, None).await;
    client.answer("x".repeat(size));
    while let Some(Ok(message)) = page.next().await {
        if message.len() == size {
            return true;
        }
    }
    false
}

#[tokio::test(start_paused = true)]
async fn keeps_a_page_that_reads_over_a_slow_link() {
    local(async {
        for (rate, room, size) in [(1_000_000, 16_384, 5_000_000), (50_000, 16_384, 5_000_000), (15_000, 16_384, 1_500_000), (20_000, 2_000_000, 5_000_000)] {
            assert!(gets_over_a_link_of(rate, room, size).await, "cut off at {rate} bytes a second");
        }
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn cuts_a_page_gone_in_the_middle_of_a_long_answer() {
    local(async {
        let (server, page) = pair(16_384).await;
        let (client, mut incoming) = socket::open(server);
        client.answer("x".repeat(5_000_000));
        let asleep = tokio::time::Instant::now();
        assert_eq!(incoming.recv().await, None);
        assert_eq!(asleep.elapsed().as_secs(), 75);
        drop(page);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn closes_a_page_that_does_not_read_past_8_mb() {
    local(async {
        let (server, page) = pair(1024).await;
        let (client, mut incoming) = socket::open(server);
        let megabyte = "x".repeat(1_000_000);
        // nine wait: the first over the mark still goes in, the next one closes
        for _ in 0..9 {
            client.send(megabyte.clone());
        }
        assert!(client.is_open());
        client.send(megabyte);
        assert!(!client.is_open());
        assert_eq!(incoming.recv().await, None);
        drop(page);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn answers_past_8_mb_without_counting_it_against_the_news() {
    local(async {
        let (server, page) = pair(1024).await;
        let (client, _incoming) = socket::open(server);
        for _ in 0..20 {
            client.answer("x".repeat(1_000_000));
        }
        client.send("news".to_owned());
        assert!(client.is_open(), "what it asked for is all queued, and news goes on behind it");
        for _ in 0..10 {
            client.send("x".repeat(1_000_000));
        }
        assert!(!client.is_open(), "news nobody reads still closes it");
        drop(page);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn closes_a_page_that_asks_and_does_not_read_past_128_mb_of_answers() {
    local(async {
        let (server, page) = pair(1024).await;
        let (client, mut incoming) = socket::open(server);
        let megabyte = "x".repeat(1_000_000);
        // as for the news: the first over the mark still goes in, the next one closes
        for _ in 0..129 {
            client.answer(megabyte.clone());
        }
        assert!(client.is_open());
        client.answer(megabyte);
        assert!(!client.is_open(), "what it asks for is not queued without end");
        assert_eq!(incoming.recv().await, None);
        drop(page);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn keeps_a_page_that_reads_however_much_it_is_sent() {
    local(async {
        let (server, mut page) = pair(1 << 16).await;
        let (client, _incoming) = socket::open(server);
        for _ in 0..20 {
            client.send("x".repeat(1_000_000));
            assert_eq!(page.next().await.unwrap().unwrap().to_text().unwrap(), r#"{"t":"coming","bytes":1000000}"#);
            assert_eq!(page.next().await.unwrap().unwrap().len(), 1_000_000);
        }
        assert!(client.is_open());
        client.close();
        assert!(page.next().await.unwrap().unwrap().is_close());
    })
    .await;
}

/// Says when it is dropped, and never has a picture.
struct Still(Rc<std::cell::Cell<bool>>);

impl futures_util::Stream for Still {
    type Item = bytes::Bytes;

    fn poll_next(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Option<bytes::Bytes>> {
        std::task::Poll::Pending
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

struct Watched(Rc<std::cell::Cell<bool>>);

impl crate::web::http::sides::Computer for Watched {
    fn key(&self, _: &str) -> Secret {
        Secret::default()
    }
    fn on(&self, _: &str) -> bool {
        false
    }
    fn handle(&self, _: String, _: String) -> LocalBoxFuture<'static, crate::web::http::sides::McpReply> {
        unimplemented!()
    }
    fn watch(&self, _: &str, _: Option<&str>) -> Option<Pictures> {
        Some(Box::pin(Still(self.0.clone())))
    }
    fn icon(&self, _: String, _: String) -> futures_util::future::LocalBoxFuture<'static, Option<bytes::Bytes>> {
        unimplemented!()
    }
}

/// A page that closes a picture stops being watched at once, even while no picture comes.
#[tokio::test]
async fn stops_watching_when_the_page_leaves() {
    local(async {
        let dropped = Rc::new(std::cell::Cell::new(false));
        let given = Watched(dropped.clone());
        let site = site(move |options, _, _| options.computer = Some(Rc::new(given))).await;
        let mut stream = TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
        stream.write_all(&request(site.port, "GET", "/computer/s1/view", &[COOKIE], b"")).await.unwrap();
        let mut head = [0; 1024];
        assert_ne!(stream.read(&mut head).await.unwrap(), 0);
        assert!(!dropped.get());
        drop(stream);
        until(|| dropped.get()).await;
    })
    .await;
}
