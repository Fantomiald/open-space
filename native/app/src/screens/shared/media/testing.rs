//! What the tests of this folder share: a window on one view, and a server with a few files.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Runtime, col};
use snowkite_core::net::link::Link;

use super::Media;
use crate::theme::sizes;
use crate::{Place, Snowkite};

pub use super::viewer::tests::PNG;

/// 20 by 40 pixels.
pub const TALL: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x14\x00\x00\x00\x28\x08\x02\x00\x00\x00\x71\x53\x4d\x8c\x00\x00\x00\x24\x49\x44\x41\x54\x78\xda\x63\x88\xd2\xd0\x20\x1b\x31\x8c\x6a\x1e\xd5\x3c\xaa\x79\x54\xf3\xa8\xe6\x51\xcd\xa3\x9a\x47\x35\x8f\x6a\x26\x17\x01\x00\xf7\x24\x13\x5f\x5f\x8a\xaf\xf1\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

/// How many pictures are ready to be drawn.
pub fn pictures_here(app: &Snowkite) -> usize {
    app.media.pictures.borrow().here()
}

type View = fn(&Snowkite, &mut Cx<Snowkite>) -> El;

std::thread_local!(static VIEW: std::cell::Cell<Option<View>> = const { std::cell::Cell::new(None) });

fn root(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let view = VIEW.get().expect("a view")(app, cx);
    col().w_full().h_full().child(view).children(Media::overlay(app, cx))
}

/// A window that draws `view`, and the viewer over it.
pub fn window(link: Option<Link>, view: View) -> Runtime<Snowkite> {
    VIEW.set(Some(view));
    let (outbox, _) = crate::testing::nowhere();
    let (_, news) = unbounded();
    let mut spec = AppSpec::<Snowkite>::without_init("Media", (1000., 800.), root);
    spec.fonts = sizes::FONTS;
    spec.families = sizes::FAMILIES;
    spec.poll = Some(Media::poll);
    spec.on_key = Some(Media::key);
    let mut rt = spec.with_state(Snowkite::new(outbox, news, link, None)).headless_runtime((1000., 800.), Env { system_dark: true, scale: 1.0 });
    draw(&mut rt);
    rt
}

pub fn draw(rt: &mut Runtime<Snowkite>) {
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Draws until `done`: what answers from another thread takes its time.
pub fn until(rt: &mut Runtime<Snowkite>, what: &str, done: impl Fn(&Snowkite) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < end, "never came: {what}");
        std::thread::sleep(Duration::from_millis(5));
        draw(rt);
    }
    draw(rt);
}

/// Lets the window go on until `many` files are `here`, then a little more: the server was asked for each once.
pub fn all_come(rt: &mut Runtime<Snowkite>, server: &Server, many: usize, here: fn(&Snowkite) -> usize) {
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
pub fn seen(rt: &mut Runtime<Snowkite>, words: &str) {
    let end = Instant::now() + Duration::from_secs(10);
    while !rt.accessibility_json().to_string().contains(words) {
        assert!(Instant::now() < end, "{words} never came: {}", rt.accessibility_json());
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(1.0 / 60.0);
    }
}

pub fn click(rt: &mut Runtime<Snowkite>, key: &str) {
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
                let mut read = BufReader::new(&stream);
                let head: Vec<String> = read.by_ref().lines().map_while(Result::ok).take_while(|line| !line.is_empty()).collect();
                let first = head.first().cloned().unwrap_or_default();
                let of = |name: &str| head.iter().find_map(|line| line.split_once(':').filter(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.trim()));
                let paired = of("cookie").is_some_and(|cookie| cookie.contains("poste_session=k"));
                // an upload answered before it is read is cut
                let body = of("content-length").and_then(|length| length.parse().ok()).unwrap_or(0);
                let _ = std::io::copy(&mut read.take(body), &mut std::io::sink());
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
