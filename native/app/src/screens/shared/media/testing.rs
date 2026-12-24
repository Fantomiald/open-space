//! What the tests of this folder share: a window on one view, and a server with a few files.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use atrium_core::net::link::Link;
use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Runtime, col};

use super::Media;
use crate::theme::sizes;
use crate::{Atrium, Place};

type View = fn(&Atrium, &mut Cx<Atrium>) -> El;

std::thread_local!(static VIEW: std::cell::Cell<Option<View>> = const { std::cell::Cell::new(None) });

fn root(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let view = VIEW.get().expect("a view")(app, cx);
    col().w_full().h_full().child(view).children(Media::overlay(app, cx))
}

/// A window that draws `view`, and the viewer over it.
pub fn window(link: Option<Link>, view: View) -> Runtime<Atrium> {
    VIEW.set(Some(view));
    let (outbox, _) = crate::testing::nowhere();
    let (_, news) = unbounded();
    let mut spec = AppSpec::<Atrium>::without_init("Media", (1000., 800.), root);
    spec.fonts = sizes::FONTS;
    spec.families = sizes::FAMILIES;
    spec.poll = Some(Media::poll);
    let mut rt = spec.with_state(Atrium::new(outbox, news, link, None)).headless_runtime((1000., 800.), Env { system_dark: true, scale: 1.0 });
    draw(&mut rt);
    rt
}

pub fn draw(rt: &mut Runtime<Atrium>) {
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Draws until `done`: what answers from another thread takes its time.
pub fn until(rt: &mut Runtime<Atrium>, what: &str, done: impl Fn(&Atrium) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < end, "never came: {what}");
        std::thread::sleep(Duration::from_millis(5));
        draw(rt);
    }
    draw(rt);
}

/// Lets the window go on until `many` files are `here`, then a little more: the server was asked for each once.
pub fn all_come(rt: &mut Runtime<Atrium>, server: &Server, many: usize, here: fn(&Atrium) -> usize) {
    // Without a screen on Linux, Rune probes a sound with GStreamer on this thread, which at times waits out its own 15 s,
    // once or more among 40 sounds (a real window does not take that path)
    let end = Instant::now() + Duration::from_secs(180);
    let mut calm = 0;
    while calm < 20 {
        // the time is for the files to come: the draws after are counted, however slow each is
        assert!(calm > 0 || Instant::now() < end, "{} of {many} came, the server heard {} requests", here(&rt.state), server.files_asked());
        std::thread::sleep(Duration::from_millis(5));
        draw(rt);
        calm = if here(&rt.state) == many { calm + 1 } else { 0 };
    }
    assert_eq!(server.files_asked(), many);
}

/// Lets the window go on by itself, frame after frame, until `words` are in its tree.
pub fn seen(rt: &mut Runtime<Atrium>, words: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !rt.accessibility_json().to_string().contains(words) {
        assert!(Instant::now() < end, "{words} never came: {}", rt.accessibility_json());
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(1.0 / 60.0);
    }
}

pub fn click(rt: &mut Runtime<Atrium>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(rt);
}

/// A server that gives its cookie to the pair link, and its files to who has it.
pub struct Server {
    port: u16,
    pub heard: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start(files: &[(&str, &[u8])]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let files: Vec<(String, Vec<u8>)> = files.iter().map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec())).collect();
        let heard = Arc::new(Mutex::new(vec![]));
        let said = heard.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
                let first = lines.next().unwrap_or_default();
                let paired = lines.any(|line| line.to_lowercase().starts_with("cookie:") && line.contains("poste_session=k"));
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                said.lock().unwrap().push(path.clone());
                let file = files.iter().find(|(name, _)| *name == path).filter(|_| paired);
                let _ = match file {
                    _ if path.starts_with("/pair") => {
                        (&stream).write_all(b"HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    }
                    Some((_, bytes)) => {
                        write!(&stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).and_then(|()| (&stream).write_all(bytes))
                    }
                    None => (&stream).write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                };
            }
        });
        Self { port, heard }
    }

    /// How many requests came, less those that only pair.
    pub fn files_asked(&self) -> usize {
        self.heard.lock().unwrap().iter().filter(|path| !path.starts_with("/pair")).count()
    }

    pub fn address(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    pub fn link(&self) -> Link {
        Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", self.port))).expect("a link")
    }
}
