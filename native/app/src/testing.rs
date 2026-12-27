//! What the tests of the places share: the whole window, headless, on news the test gives.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use futures::channel::mpsc::unbounded;
use rune::{Color, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use snowkite_core::net::link::{Link, News, Outbox};
use snowkite_core::protocol;

use crate::{Snowkite, app};

/// The whole window on news the test gives, with `outbox` as its way out.
pub struct Window {
    pub rt: Runtime<Snowkite>,
}

impl Window {
    pub fn new(outbox: Outbox) -> Self {
        let (_, news) = unbounded();
        let mut rt = app(Snowkite::new(outbox, news, None, None)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        Self { rt }
    }

    /// The server says `message`, then is gone; returns once the window has drawn both.
    ///
    /// Given to the window directly: through the news thread, a second call found the server already gone and
    /// could return before its message had arrived.
    pub fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| {
            app.hear(News::Message(Box::new(message)), tx);
            app.hear(News::Gone, tx);
        });
        self.frame();
    }

    pub fn frame(&mut self) {
        self.rt.frame(1.0 / 60.0);
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    pub fn key(&mut self, key: Key, shift: bool) {
        self.rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
        self.frame();
    }

    /// The names the accessibility tree gives to what has `role`.
    pub fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            for child in node["children"].as_array().into_iter().flatten() {
                walk(child, role, names);
            }
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut names);
        names
    }

    pub fn opened(&self) -> Option<&str> {
        self.rt.state.state.opened()
    }
}

/// An outbox with no server behind it.
pub fn nowhere() -> (Outbox, futures::channel::mpsc::UnboundedReceiver<News>) {
    snowkite_core::net::link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"))
}

/// A stand-in server that takes uploads: under what name and how many bytes each had. It answers once told to.
pub fn takes_uploads(status: &'static str) -> (Link, Receiver<(String, usize)>, Arc<AtomicBool>) {
    let answers = Arc::new(AtomicBool::new(false));
    let told = answers.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
    let (heard, uploads) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut byte) = (vec![], [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() > 0 {
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            if head.starts_with("GET /pair") {
                write!(stream, "HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length: ").map(|length| length.parse::<u64>().unwrap())).unwrap();
            let size = std::io::copy(&mut (&mut stream).take(length), &mut std::io::sink()).unwrap();
            let _ = heard.send((head.lines().next().unwrap().to_owned(), size as usize));
            while !told.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            let body = format!(r#"{{"id":"up-1","size":{size}}}"#);
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    (link, uploads, answers)
}

/// The colour each text that reads `words` is drawn in, and how opaque it is with all that is around it.
pub fn inks(rt: &Runtime<Snowkite>, words: &str) -> Vec<(Color, f32)> {
    let found: Vec<_> = rt.elements().into_iter().filter(|one| !one.exiting && one.text.as_deref() == Some(words)).filter_map(|one| Some((one.text_color?, one.opacity))).collect();
    assert!(!found.is_empty(), "nothing reads {words:?}");
    found
}
