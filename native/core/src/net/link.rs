//! The wire to the server: the pair link, the cookie, and the WebSocket on a thread of its own.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::protocol::{self, Message};

pub use socket::{start, start_when};

const VARIABLE: &str = "SNOWKITE_PAIR";
/// The port of the Snowkite its owner works in: nothing is ever sent to it.
const EVERYDAY_PORT: u16 = 4848;
const WRONG: &str = "not a pair link: expected http://127.0.0.1:<port>/pair?secret=…";

/// A pair link of a server of this computer. No Debug: it holds the secret.
#[derive(Clone)]
pub struct Link {
    pub(crate) host: &'static str,
    pub(crate) port: u16,
    pub(crate) path: String,
    pub(super) proof: Proof,
}

/// Whether the other end is of this account, given (its end, ours). None: no program here holds it, as in mirrored WSL.
pub type Holder = fn(SocketAddr, SocketAddr) -> Option<bool>;

/// What a server proves on each connection before the secret or the cookie is sent to it.
#[derive(Clone, Copy)]
pub(super) enum Proof {
    /// nothing: a throwaway server
    None,
    /// that it knows the secret, on this very connection
    Direct,
    /// the same for a server in WSL. Its localhost relay changes the client's port, and must then be of this account
    Relayed(Holder),
}

#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// the server answered, and said no
    Refused(String),
    Stranger,
    Unreachable,
}

/// What comes from the server.
pub enum News {
    Message(Box<Message>),
    /// a message as it came, for the places that read it so
    Other(String),
    /// the connection is lost, or could not be made: it is tried again
    Gone,
    /// the server answered and no longer takes the pair link: it is still tried, as the page does
    Refused,
    /// messages taken to be sent that never left: they are not sent later
    Unsent(usize),
}

/// A text may hold a key: its size only is printed.
impl std::fmt::Debug for News {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(message) => f.debug_tuple("Message").field(message).finish(),
            Self::Other(text) => write!(f, "Other({} bytes)", text.len()),
            Self::Gone => f.write_str("Gone"),
            Self::Refused => f.write_str("Refused"),
            Self::Unsent(count) => write!(f, "Unsent({count})"),
        }
    }
}

/// What a text of the server is to the window: the message, typed, for the state; then the text itself for the places,
/// unless the state is the only reader of it.
pub fn news(text: &str) -> impl Iterator<Item = News> {
    let typed = protocol::parse(text).filter(|message| *message != Message::Unknown);
    let state_alone = matches!(
        typed,
        Some(
            Message::Hello { .. } | Message::Session { .. } | Message::Forgotten { .. } | Message::Ev { .. } | Message::Log { .. } | Message::Partial { .. } | Message::Mods { .. }
        )
    );
    let as_text = (!state_alone).then(|| News::Other(text.to_owned()));
    typed.map(|message| News::Message(Box::new(message))).into_iter().chain(as_text)
}

/// Sends to the server, while it is there.
#[derive(Clone)]
pub struct Outbox {
    pub(crate) queue: Sender<String>,
    pub(crate) up: Arc<AtomicBool>,
}

impl Outbox {
    /// False when there is no server to send to: nothing is kept for later.
    pub fn send(&self, message: &Value) -> bool {
        self.up.load(Ordering::SeqCst) && self.queue.send(message.to_string()).is_ok()
    }

    /// A way out with no server behind it, that keeps what it is sent while `up`: for the tests of what a window
    /// says.
    #[doc(hidden)]
    pub fn kept() -> (Self, Arc<AtomicBool>, std::sync::mpsc::Receiver<String>) {
        let (queue, sent) = std::sync::mpsc::channel();
        let up = Arc::new(AtomicBool::new(true));
        (Self { queue, up: up.clone() }, up, sent)
    }
}

/// What the page sends on its own (`QUIET`, shared/machines.ts): nothing is said when one is not sent.
const QUIET: [&str; 5] = ["seen", "log", "browserInput", "terminalResize", "terminalDetach"];

/// How long to wait before trying number `tries` + 1: the page's delays (src/net/connection.ts).
fn delay(tries: u32) -> Duration {
    Duration::from_millis(u64::from(tries.min(7)) * 300).min(Duration::from_secs(2))
}

/// When the connection is given up.
#[derive(Clone, Copy)]
struct Times {
    /// silence after which the server is asked for a sign
    silence: Duration,
    /// silence after which it is left
    dead: Duration,
    /// the wall clock, which goes on while the computer sleeps
    clock: fn() -> SystemTime,
}

impl Default for Times {
    fn default() -> Self {
        Self { silence: Duration::from_secs(15), dead: Duration::from_secs(45), clock: SystemTime::now }
    }
}

impl Link {
    pub fn from_env() -> Result<Self, String> {
        Self::parse(std::env::var(VARIABLE).ok().as_deref())
    }

    pub fn parse(link: Option<&str>) -> Result<Self, String> {
        let Some(link) = link.map(str::trim).filter(|link| !link.is_empty()) else {
            return Err(format!("no pair link: set {VARIABLE} to the link the server prints"));
        };
        let link = Self { proof: Proof::None, ..Self::own(link)? };
        if link.port == EVERYDAY_PORT {
            return Err(format!("port {EVERYDAY_PORT} is the everyday Snowkite: this window only runs against a test server"));
        }
        Ok(link)
    }

    /// The link of the server the app itself started or joined: any port of this computer, the everyday one included.
    pub fn own(link: &str) -> Result<Self, String> {
        let wrong = || WRONG.to_owned();
        let (authority, path) = link.strip_prefix("http://").and_then(|rest| rest.split_once('/')).ok_or_else(wrong)?;
        let (host, port) = authority.rsplit_once(':').ok_or_else(wrong)?;
        if port.contains('@') {
            return Err(wrong());
        }
        let host = ["127.0.0.1", "localhost"].into_iter().find(|own| *own == host).ok_or("only a server of this computer is accepted: 127.0.0.1 or localhost")?;
        let port: u16 = port.parse().ok().filter(|port| *port != 0).ok_or_else(wrong)?;
        let secret = path.strip_prefix("pair?secret=").ok_or_else(wrong)?;
        if secret.is_empty() || !secret.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(wrong());
        }
        Ok(Self { host, port, path: format!("/{path}"), proof: Proof::Direct })
    }

    pub fn relayed(link: &str, holder: Holder) -> Result<Self, String> {
        Ok(Self { proof: Proof::Relayed(holder), ..Self::own(link)? })
    }

    fn secret(&self) -> &str {
        self.path.split_once('=').map_or("", |(_, secret)| secret)
    }
}

mod socket {
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpStream};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{Receiver, TryRecvError};
    use std::time::{Duration, Instant};

    use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
    use tungstenite::client::IntoClientRequest;
    use tungstenite::protocol::WebSocketConfig;
    use tungstenite::{Error, WebSocket};

    use super::super::proof::proves;
    use super::{Link, News, Outbox, QUIET, Times, Trouble, delay, news as heard_as};

    const TIMEOUT: Duration = Duration::from_secs(5);
    /// How long a read waits before what is to be sent is looked at.
    const TICK: Duration = Duration::from_millis(30);
    /// A turn of the loop that took longer than this by the wall clock: the computer slept.
    const SLEPT: Duration = Duration::from_secs(10);
    /// A long conversation comes as one message.
    const LARGEST: usize = 256 << 20;

    impl Link {
        /// The server listens on 127.0.0.1 only, whatever "localhost" resolves to.
        pub(crate) fn dial(&self) -> Result<TcpStream, Trouble> {
            let mut stream = self.open().map_err(|_| Trouble::Unreachable)?;
            if !proves(&mut stream, self.secret(), self.proof, TIMEOUT).map_err(|_| Trouble::Unreachable)? {
                return Err(Trouble::Stranger);
            }
            Ok(stream)
        }

        fn open(&self) -> std::io::Result<TcpStream> {
            let stream = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), TIMEOUT)?;
            stream.set_read_timeout(Some(TIMEOUT))?;
            stream.set_write_timeout(Some(TIMEOUT))?;
            Ok(stream)
        }

        /// The link of SNOWKITE_PAIR, unless the server says no to it: how both programs start.
        pub fn pair() -> Result<Self, String> {
            Self::from_env()?.checked()
        }

        /// A server that is not there yet is waited for, one that says no is not.
        pub fn checked(self) -> Result<Self, String> {
            match self.cookie() {
                Err(Trouble::Refused(why)) => Err(why),
                _ => Ok(self),
            }
        }

        /// The cookie the pair link gives. Its redirect is not followed.
        pub fn cookie(&self) -> Result<String, Trouble> {
            let head = self.head(self.dial()?).map_err(|_| Trouble::Unreachable)?;
            // no answer, or a server that is failing: it is not a no
            let status: u16 = head.split_whitespace().nth(1).and_then(|status| status.parse().ok()).filter(|status| *status < 500).ok_or(Trouble::Unreachable)?;
            let cookie = head.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                if !name.eq_ignore_ascii_case("set-cookie") {
                    return None;
                }
                Some(value.split(';').next()?.trim().to_owned())
            });
            match (status, cookie) {
                (303, Some(cookie)) => Ok(cookie),
                _ => Err(Trouble::Refused(format!("the server refused the pair link (HTTP {status})"))),
            }
        }

        /// The head of the answer to the pair link.
        fn head(&self, mut stream: TcpStream) -> std::io::Result<String> {
            // in one write: a `write!` to the stream would send it in pieces
            stream.write_all(format!("GET {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n\r\n", self.path, self.host, self.port).as_bytes())?;
            let mut answer = Vec::new();
            let mut chunk = [0; 1024];
            while !answer.windows(4).any(|end| end == b"\r\n\r\n") && answer.len() < 16 << 10 {
                let read = stream.read(&mut chunk)?;
                if read == 0 {
                    break;
                }
                answer.extend_from_slice(&chunk[..read]);
            }
            Ok(String::from_utf8_lossy(&answer).into_owned())
        }

        fn socket(&self) -> Result<WebSocket<TcpStream>, Trouble> {
            let cookie = self.cookie()?;
            self.upgrade(&cookie, "/ws").ok_or(Trouble::Unreachable)
        }

        /// A WebSocket at `path`, whose reads give up after a tick.
        pub(crate) fn upgrade(&self, cookie: &str, path: &str) -> Option<WebSocket<TcpStream>> {
            let mut request = format!("ws://{}:{}{path}", self.host, self.port).into_client_request().ok()?;
            let headers = request.headers_mut();
            headers.insert("Cookie", cookie.parse().ok()?);
            headers.insert("Origin", format!("http://{}:{}", self.host, self.port).parse().ok()?);
            let config = WebSocketConfig::default().max_message_size(Some(LARGEST)).max_frame_size(Some(LARGEST));
            let (socket, _) = tungstenite::client::client_with_config(request, self.dial().ok()?, Some(config)).ok()?;
            socket.get_ref().set_read_timeout(Some(TICK)).ok()?;
            Some(socket)
        }
    }

    /// Connects on a thread of its own, and again once the server is gone.
    pub fn start(link: Link) -> (Outbox, UnboundedReceiver<News>) {
        start_timed(link, Times::default())
    }

    pub fn start_when(links: Receiver<Link>) -> (Outbox, UnboundedReceiver<News>) {
        connect(links, Times::default())
    }

    pub(super) fn start_timed(link: Link, times: Times) -> (Outbox, UnboundedReceiver<News>) {
        let (give, links) = std::sync::mpsc::channel();
        let _ = give.send(link);
        connect(links, times)
    }

    fn connect(links: Receiver<Link>, times: Times) -> (Outbox, UnboundedReceiver<News>) {
        let (queue, outgoing) = std::sync::mpsc::channel();
        let (news, heard) = futures::channel::mpsc::unbounded();
        let outbox = Outbox { queue, up: Arc::default() };
        let up = outbox.up.clone();
        std::thread::spawn(move || {
            let Ok(mut link) = links.recv() else { return };
            let mut tries = 0;
            // whether it was said that there is no server, and then whether it is one that says no
            let mut told = None;
            while !news.is_closed() {
                if let Some(newer) = links.try_iter().last() {
                    link = newer;
                }
                let refused = match link.socket() {
                    Ok(mut socket) => {
                        // what was meant for the connection before is not for this one
                        unsent(&outgoing, None, &news);
                        up.store(true, Ordering::SeqCst);
                        let end = talk(&mut socket, &outgoing, &news, times);
                        up.store(false, Ordering::SeqCst);
                        unsent(&outgoing, end.failed, &news);
                        tries = 0;
                        told = Some(false);
                        let _ = news.unbounded_send(News::Gone);
                        if end.slept {
                            continue;
                        }
                        false
                    }
                    Err(trouble) => matches!(trouble, Trouble::Refused(_)),
                };
                if told != Some(refused) {
                    told = Some(refused);
                    let _ = news.unbounded_send(if refused { News::Refused } else { News::Gone });
                }
                tries += 1;
                std::thread::sleep(delay(tries));
            }
        });
        (outbox, heard)
    }

    /// Empties what waits to be sent, and says how much of it the user had asked for.
    fn unsent(outgoing: &Receiver<String>, failed: Option<String>, news: &UnboundedSender<News>) {
        let loud = |text: &String| serde_json::from_str::<serde_json::Value>(text).is_ok_and(|value| !QUIET.iter().any(|quiet| value["t"] == *quiet));
        let count = failed.into_iter().chain(outgoing.try_iter()).filter(loud).count();
        if count > 0 {
            let _ = news.unbounded_send(News::Unsent(count));
        }
    }

    /// Why a connection ended.
    #[derive(Default)]
    struct End {
        /// the message whose writing failed
        failed: Option<String>,
        slept: bool,
    }

    /// Passes messages both ways until the connection fails, the server stops answering or the computer sleeps.
    // ponytail: one thread, so a message to send waits for the read to time out (30 ms at most); a thread per way if that shows
    fn talk(socket: &mut WebSocket<TcpStream>, outgoing: &Receiver<String>, news: &UnboundedSender<News>, times: Times) -> End {
        let (mut heard, mut asked, mut wall) = (Instant::now(), false, (times.clock)());
        loop {
            let now = (times.clock)();
            if now.duration_since(wall).is_ok_and(|passed| passed > SLEPT) {
                return End { slept: true, ..End::default() };
            }
            wall = now;
            if heard.elapsed() > times.dead {
                return End::default();
            }
            if !asked && heard.elapsed() > times.silence {
                if socket.send(tungstenite::Message::Ping(Default::default())).is_err() {
                    return End::default();
                }
                asked = true;
            }
            match outgoing.try_recv() {
                Ok(text) => {
                    if socket.send(tungstenite::Message::text(text.as_str())).is_err() {
                        return End { failed: Some(text), ..End::default() };
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) if news.is_closed() => return End::default(),
                Err(_) => {}
            }
            match socket.read() {
                Ok(message) => {
                    (heard, asked) = (Instant::now(), false);
                    if let tungstenite::Message::Text(text) = message
                        && heard_as(&text).any(|one| news.unbounded_send(one).is_err())
                    {
                        return End::default();
                    }
                }
                Err(Error::Io(error)) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if news.is_closed() {
                        return End::default();
                    }
                }
                Err(_) => return End::default(),
            }
        }
    }
}

#[cfg(test)]
use socket::start_timed;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;
    use futures::channel::mpsc::UnboundedReceiver;
    use serde_json::Value;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::AtomicU64;
    use std::time::{Duration, Instant, SystemTime};
    use tungstenite::handshake::server::{Request, Response};

    fn refused(link: Option<&str>) -> String {
        Link::parse(link).err().expect("refused")
    }

    #[test]
    fn a_missing_link_is_refused() {
        for link in [None, Some(""), Some("  ")] {
            assert_eq!(refused(link), "no pair link: set SNOWKITE_PAIR to the link the server prints");
        }
    }

    #[test]
    fn the_everyday_port_is_refused() {
        for link in ["http://127.0.0.1:4848/pair?secret=abc", "http://localhost:4848/pair?secret=abc", "http://127.0.0.1:04848/pair?secret=abc"] {
            assert_eq!(refused(Some(link)), "port 4848 is the everyday Snowkite: this window only runs against a test server");
        }
    }

    /// The app that starts its own server speaks to the everyday one; still only to this computer.
    #[test]
    fn the_apps_own_server_may_be_on_the_everyday_port() {
        assert!(Link::own("http://127.0.0.1:4848/pair?secret=abc").is_ok());
        for link in ["http://192.168.1.2:4848/pair?secret=abc", "http://127.0.0.1:4848/pair?secret="] {
            assert!(Link::own(link).is_err(), "{link}");
        }
    }

    /// A server still starting has no link yet: nothing is tried, then it is connected to.
    #[test]
    fn a_link_that_comes_later_is_waited_for() {
        let (listener, link) = serving();
        let (give, wait) = std::sync::mpsc::channel();
        let (outbox, mut news) = start_when(wait);
        std::thread::sleep(Duration::from_millis(100));
        assert!(news.try_recv().is_err(), "nothing is said while the link is not known");
        assert!(!outbox.send(&serde_json::json!({ "t": "log" })));
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            socket.send(tungstenite::Message::text(r#"{"t":"forgotten","sessionId":"late"}"#)).unwrap();
            socket
        });
        give.send(link).unwrap();
        assert_eq!(forgotten(next(&mut news)), "late");
        drop(server.join().unwrap());
    }

    #[test]
    fn the_link_of_a_server_started_again_replaces_the_one_before() {
        let ((first, link), (second, newer)) = (serving(), serving());
        let (give, wait) = std::sync::mpsc::channel();
        let (_outbox, mut news) = start_when(wait);
        give.send(link).unwrap();
        let said = |listener: &TcpListener, id: &str| {
            let mut socket = accept(listener);
            socket.send(tungstenite::Message::text(format!(r#"{{"t":"forgotten","sessionId":"{id}"}}"#))).unwrap();
        };
        let server = std::thread::spawn(move || {
            said(&first, "first");
            give.send(newer).unwrap();
            said(&second, "second");
        });
        assert_eq!(forgotten(next(&mut news)), "first");
        assert!(matches!(next(&mut news), News::Gone));
        assert_eq!(forgotten(next(&mut news)), "second");
        server.join().unwrap();
    }

    #[test]
    fn another_host_is_refused() {
        for link in
            ["http://192.168.1.2:5000/pair?secret=abc", "http://evil.example:5000/pair?secret=abc", "http://[::1]:5000/pair?secret=abc", "http://a@127.0.0.1:5000/pair?secret=abc"]
        {
            assert_eq!(refused(Some(link)), "only a server of this computer is accepted: 127.0.0.1 or localhost", "{link}");
        }
    }

    #[test]
    fn what_is_not_a_pair_link_is_refused_without_repeating_it() {
        for link in [
            "abc",
            "https://127.0.0.1:5000/pair?secret=abc",
            "http://127.0.0.1/pair?secret=abc",
            "http://127.0.0.1:5000@evil.example/pair?secret=abc",
            "http://127.0.0.1:0/pair?secret=abc",
            "http://127.0.0.1:5000/pair?secret=",
            "http://127.0.0.1:5000/other?secret=abc",
            "http://127.0.0.1:5000/pair?secret=a b",
            "http://127.0.0.1:5000/pair?secret=a\r\nHost: x",
        ] {
            assert_eq!(refused(Some(link)), "not a pair link: expected http://127.0.0.1:<port>/pair?secret=…", "{link:?}");
        }
    }

    /// The state gets a message typed; the places that read it as text still get it so.
    #[test]
    fn what_the_screens_read_as_text_still_reaches_them() {
        let typed = |text: &str| news(text).map(|one| matches!(one, News::Message(_))).collect::<Vec<_>>();
        assert_eq!(typed(r#"{"t":"teams","state":{}}"#), [true, false]);
        assert_eq!(typed(r#"{"t":"terminalTabs","available":true,"tabs":[]}"#), [true, false]);
        assert_eq!(typed(r#"{"t":"forgotten","sessionId":"a"}"#), [true]);
        assert_eq!(typed(r#"{"t":"teleport"}"#), [false]);
        assert_eq!(typed("not json"), [false]);
    }

    #[test]
    fn a_text_handed_on_is_not_printed() {
        let printed = format!("{:?}", news(r#"{"t":"modEnv","id":"m","env":{"A":"s3cr3t"}}"#).collect::<Vec<_>>());
        assert!(!printed.contains("s3cr3t"), "{printed}");
    }

    #[test]
    fn a_pair_link_is_read() {
        assert!(Link::parse(Some("http://localhost:5000/pair?secret=a-b_c\n")).is_ok());
    }

    /// A server that pairs for the secret "good", then holds one WebSocket: what it was sent comes back on it.
    fn fake(listener: &TcpListener, port: u16, round: usize) -> String {
        let (mut stream, _) = listener.accept().unwrap();
        let mut head = [0; 2048];
        let read = stream.read(&mut head).unwrap();
        let head = String::from_utf8_lossy(&head[..read]).into_owned();
        assert!(head.starts_with("GET /pair?secret=good HTTP/1.1\r\n"), "{head}");
        write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k{round}; HttpOnly; Path=/\r\nLocation: /\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(stream);
        let (stream, _) = listener.accept().unwrap();
        // the callback's answer type is the library's
        #[allow(clippy::result_large_err)]
        let check = |request: &Request, response: Response| {
            assert_eq!(request.uri().path(), "/ws");
            assert_eq!(request.headers()["cookie"], format!("poste_session=k{round}").as_str());
            assert_eq!(request.headers()["origin"], format!("http://127.0.0.1:{port}").as_str());
            Ok(response)
        };
        let mut socket = tungstenite::accept_hdr(stream, check).unwrap();
        socket.send(tungstenite::Message::text(r#"{"t":"terminalOutput","data":"$ "}"#)).unwrap();
        socket.send(tungstenite::Message::text(format!(r#"{{"t":"forgotten","sessionId":"round{round}"}}"#))).unwrap();
        socket.read().unwrap().to_string()
    }

    fn next(news: &mut UnboundedReceiver<News>) -> News {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(one) = news.try_recv() {
                return one;
            }
            assert!(Instant::now() < until, "nothing came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn forgotten(news: News) -> String {
        match news {
            News::Message(message) => match *message {
                Message::Forgotten { session_id } => session_id,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn messages_go_both_ways_and_the_link_comes_back() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || [fake(&listener, port, 1), fake(&listener, port, 2)]);
        let link = Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=good"))).unwrap();
        let (outbox, mut news) = start(link);
        // what the state does not read is handed on as it came, for the part that does
        assert!(matches!(next(&mut news), News::Other(text) if text == r#"{"t":"terminalOutput","data":"$ "}"#));
        assert_eq!(forgotten(next(&mut news)), "round1");
        assert!(outbox.send(&serde_json::json!({ "t": "log", "after": 1 })));
        // the server closes after reading
        assert!(matches!(next(&mut news), News::Gone));
        assert!(!outbox.send(&serde_json::json!({ "t": "lost" })));
        assert!(matches!(next(&mut news), News::Other(_)));
        assert_eq!(forgotten(next(&mut news)), "round2");
        assert!(outbox.send(&serde_json::json!({ "t": "log", "sessionId": "a", "after": 2 })));
        let sent: Vec<Value> = server.join().unwrap().iter().map(|text| serde_json::from_str(text).unwrap()).collect();
        assert_eq!(sent, [serde_json::json!({ "t": "log", "after": 1 }), serde_json::json!({ "t": "log", "sessionId": "a", "after": 2 })]);
    }

    #[test]
    fn a_wrong_secret_is_refused_by_the_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
            write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let link = Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=bad"))).unwrap();
        assert_eq!(link.cookie(), Err(Trouble::Refused("the server refused the pair link (HTTP 403)".into())));
    }

    #[test]
    fn a_link_the_server_refuses_stops_the_start() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
            write!(stream, "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let link = Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=bad"))).unwrap();
        assert_eq!(link.checked().err(), Some("the server refused the pair link (HTTP 403)".into()));
    }

    #[test]
    fn a_server_that_is_not_there_is_not_a_refusal() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=a"))).unwrap();
        assert_eq!(link.cookie(), Err(Trouble::Unreachable));
        // a server that is not there yet is waited for
        assert!(link.checked().is_ok());
    }

    /// Answers one pairing with `status`, as a server that says no or that is failing.
    fn answer(listener: &TcpListener, status: &str) {
        let (mut stream, _) = listener.accept().unwrap();
        assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
        write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").unwrap();
    }

    /// Pairs, then takes the WebSocket.
    fn accept(listener: &TcpListener) -> tungstenite::WebSocket<TcpStream> {
        let (mut stream, _) = listener.accept().unwrap();
        assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
        write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(stream);
        tungstenite::accept(listener.accept().unwrap().0).unwrap()
    }

    fn serving() -> (TcpListener, Link) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=s3cr3t", listener.local_addr().unwrap().port()))).unwrap();
        (listener, link)
    }

    fn quick() -> Times {
        Times { silence: Duration::from_millis(100), dead: Duration::from_millis(400), ..Times::default() }
    }

    /// As the page: 300 ms more at each try, 2 s at most.
    #[test]
    fn a_lost_server_is_tried_again_with_the_pages_delays() {
        let waited: Vec<u128> = [1, 2, 6, 7, 1000].map(|tries| delay(tries).as_millis()).to_vec();
        assert_eq!(waited, [300, 600, 1800, 2000, 2000]);
    }

    #[test]
    fn a_message_cut_in_the_middle_is_not_heard_and_the_link_comes_back() {
        let (listener, link) = serving();
        let server = std::thread::spawn(move || {
            let mut socket = accept(&listener);
            // a text frame that announces 32 bytes and stops after 3
            socket.get_mut().write_all(&[0x81, 32, b'{', b'"', b't']).unwrap();
            drop(socket);
            let mut socket = accept(&listener);
            socket.send(tungstenite::Message::text(r#"{"t":"forgotten","sessionId":"after"}"#)).unwrap();
            socket
        });
        let (_outbox, mut news) = start(link);
        assert!(matches!(next(&mut news), News::Gone));
        assert_eq!(forgotten(next(&mut news)), "after");
        drop(server.join().unwrap());
    }

    #[test]
    fn a_refused_pairing_is_told_apart_from_a_server_that_is_gone() {
        let (listener, link) = serving();
        let server = std::thread::spawn(move || {
            answer(&listener, "503 Service Unavailable");
            answer(&listener, "401 Unauthorized");
            answer(&listener, "401 Unauthorized");
            let mut socket = accept(&listener);
            socket.send(tungstenite::Message::text(r#"{"t":"forgotten","sessionId":"back"}"#)).unwrap();
            socket
        });
        let (_outbox, mut news) = start(link);
        assert!(matches!(next(&mut news), News::Gone));
        // said once, however many times it is tried
        let refused = next(&mut news);
        assert!(matches!(refused, News::Refused));
        assert!(!format!("{refused:?}").contains("s3cr3t"));
        assert_eq!(forgotten(next(&mut news)), "back");
        drop(server.join().unwrap());
    }

    #[test]
    fn a_server_that_stopped_answering_is_left() {
        let (listener, link) = serving();
        let server = std::thread::spawn(move || {
            // held, never read: no answer to a ping
            let silent = accept(&listener);
            let again = accept(&listener);
            (silent, again)
        });
        let (_outbox, mut news) = start_timed(link, quick());
        assert!(matches!(next(&mut news), News::Gone));
        drop(server.join().unwrap());
    }

    #[test]
    fn a_server_with_nothing_to_say_is_not_left() {
        let (listener, link) = serving();
        std::thread::spawn(move || {
            let mut socket = accept(&listener);
            // reading answers the pings
            while socket.read().is_ok() {}
        });
        let (outbox, mut news) = start_timed(link, quick());
        std::thread::sleep(Duration::from_millis(1200));
        assert!(news.try_recv().is_err(), "nothing was lost");
        assert!(outbox.send(&serde_json::json!({ "t": "log" })));
    }

    static ASLEEP: AtomicU64 = AtomicU64::new(0);

    fn jumping() -> SystemTime {
        SystemTime::now() + Duration::from_secs(ASLEEP.load(Ordering::SeqCst))
    }

    /// After a sleep the connection is not trusted: a new one is made at once.
    #[test]
    fn a_computer_that_slept_connects_again_at_once() {
        let (listener, link) = serving();
        let (paired, first) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let first = accept(&listener);
            paired.send(()).unwrap();
            let again = accept(&listener);
            (first, again, Instant::now())
        });
        let (outbox, mut news) = start_timed(link, Times { clock: jumping, ..Times::default() });
        first.recv().unwrap();
        while !outbox.send(&serde_json::json!({ "t": "seen" })) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let woke = Instant::now();
        ASLEEP.store(3600, Ordering::SeqCst);
        assert!(matches!(next(&mut news), News::Gone));
        let (_, _, connected) = server.join().unwrap();
        assert!(connected - woke < delay(1), "waited before trying again");
    }

    /// A message queued as the connection dropped is not sent later, and it is said.
    #[test]
    fn what_never_left_is_said_and_never_sent() {
        let (listener, link) = serving();
        let (outbox, mut news) = start(link);
        outbox.queue.send(serde_json::json!({ "t": "send", "text": "hello" }).to_string()).unwrap();
        outbox.queue.send(serde_json::json!({ "t": "seen" }).to_string()).unwrap();
        let mut socket = accept(&listener);
        // what the page sends on its own goes without a word
        assert!(matches!(next(&mut news), News::Unsent(1)));
        while !outbox.send(&serde_json::json!({ "t": "log" })) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(socket.read().unwrap().to_string(), r#"{"t":"log"}"#);
    }
}
