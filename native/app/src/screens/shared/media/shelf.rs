//! One file, handed to a web view from an address of its own.
//!
//! The window fetches the file with its cookie; the web view only ever has this address, which serves that file and
//! nothing else, under a name nobody can guess, until it is dropped. A page keeps the sandbox the server gives it
//! (`page_csp`, server/src/web/http/served.rs): scripts of its own, and no way to Snowkite.

use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use snowkite_core::net::link::Link;

use crate::desktop::preview::token;

/// What the server gives a page, less who may frame it: nobody does here.
const PAGE: &str = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms; default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https:; frame-ancestors 'none'; base-uri 'none'";
/// The page around a video is written here: it loads that video.
const FRAME: &str = "default-src 'none'; media-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'";
const NOTHING: &str = "sandbox; default-src 'none'; frame-ancestors 'none'";
/// It says how large the video is, for the viewer to take its shape, and hands on Escape as a page of the server does.
const VIDEO: &str = "<!doctype html><meta charset=\"utf-8\"><style>html,body{margin:0;height:100%;background:#000}video{display:block;width:100%;height:100%;object-fit:contain}</style>\
<video src=\"file\" controls autoplay playsinline></video>\
<script>const v=document.querySelector('video');v.onloadedmetadata=()=>parent.postMessage({videoSize:[v.videoWidth,v.videoHeight]},'*');v.onerror=()=>parent.postMessage({videoFailed:true},'*');\
addEventListener('keydown',(e)=>{if(e.key==='Escape')parent.postMessage('open-space:escape','*')})</script>";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::screens) enum What {
    Page,
    Pdf,
    /// its type, as a browser names it
    Video(&'static str),
}

/// What a shelf serves.
#[derive(Clone)]
pub(in crate::screens) enum Holds {
    File(What, Arc<[u8]>),
    /// a page the server gives with its files, all under this address (`/pages/<bundle>/`): each is fetched as it is asked
    Bundle(Link, String),
}

pub(in crate::screens) struct Shelf {
    address: SocketAddr,
    /// what its address begins with, between two "/"
    root: String,
    closed: Arc<AtomicBool>,
}

struct Answer<'a> {
    mime: &'a str,
    policy: &'a str,
    body: Cow<'a, [u8]>,
}

impl Shelf {
    pub fn open(holds: Holds) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let root = match &holds {
            Holds::File(..) => format!("/{}/", token()),
            // its files are named from there, and its name is as hard to guess
            Holds::Bundle(_, root) => root.clone(),
        };
        let closed = Arc::new(AtomicBool::new(false));
        let (own, over) = (root.clone(), closed.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if over.load(Ordering::Acquire) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let (own, holds) = (own.clone(), holds.clone());
                // a video is asked by several parts at once; one the page gave up on ends its thread
                std::thread::spawn(move || answer(stream, address, &own, &holds));
            }
        });
        Ok(Self { address, root, closed })
    }

    pub fn url(&self) -> String {
        format!("http://{}{}", self.address, self.root)
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        // the thread that waits for a request sees that it is over
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(200));
    }
}

/// The bytes a `Range` header asks for, as `ranges` reads it (server/src/web/http/served.rs); none for a whole file.
fn range(asked: &str, size: usize) -> Option<Result<std::ops::Range<usize>, ()>> {
    let (from, to) = asked.trim().strip_prefix("bytes=")?.split_once('-')?;
    let number = |text: &str| if text.is_empty() { Some(None) } else { text.parse::<usize>().ok().map(Some) };
    let (start, end) = match (number(from)?, number(to)?) {
        (None, None) => return None,
        (None, Some(last)) => (size.saturating_sub(last), size),
        (Some(start), to) => (start, to.map_or(size, |to| to.saturating_add(1).min(size))),
    };
    Some(if start < end { Ok(start..end) } else { Err(()) })
}

/// Whether the server would read `path` as another one than it says: it takes away "..", also written %2e, and turns
/// "\\" into "/". A page must not climb out of its own files.
fn climbs(path: &str) -> bool {
    path.contains('\\') || path.bytes().any(|byte| byte.is_ascii_control()) || path.to_ascii_lowercase().replace("%2e", ".").split('/').any(|part| matches!(part, "." | ".."))
}

/// The type of a file of a page, by its name, else by how it begins.
fn type_of(path: &str, bytes: &[u8]) -> &'static str {
    match path.rsplit('/').next().and_then(|name| name.rsplit_once('.')).map(|(_, end)| end.to_ascii_lowercase()).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("wasm") => "application/wasm",
        Some("txt" | "md" | "csv") => "text/plain; charset=utf-8",
        _ if bytes.starts_with(b"\x89PNG") => "image/png",
        _ if bytes.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        _ if bytes.starts_with(b"GIF8") => "image/gif",
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => "image/webp",
        _ if bytes.trim_ascii_start().starts_with(b"<svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn answer(stream: TcpStream, address: SocketAddr, root: &str, holds: &Holds) {
    let wait = Some(Duration::from_secs(30));
    if stream.set_read_timeout(wait).and_then(|()| stream.set_write_timeout(wait)).is_err() {
        return;
    }
    let mut lines = BufReader::new((&stream).take(16 << 10)).lines().map_while(Result::ok).take_while(|line| !line.is_empty());
    let first = lines.next().unwrap_or_default();
    let asked = lines.filter_map(|line| line.split_once(':').filter(|(name, _)| name.eq_ignore_ascii_case("range")).map(|(_, value)| value.to_owned())).last();
    let path = first.strip_prefix("GET ").and_then(|rest| rest.split([' ', '?', '#']).next()).unwrap_or_default();
    let policy;
    let found = match (path.strip_prefix(root), holds) {
        (Some(""), Holds::File(What::Page, bytes)) => Some(Answer { mime: "text/html; charset=utf-8", policy: PAGE, body: Cow::Borrowed(&bytes[..]) }),
        (Some(""), Holds::File(What::Pdf, bytes)) => Some(Answer { mime: "application/pdf", policy: NOTHING, body: Cow::Borrowed(&bytes[..]) }),
        (Some(""), Holds::File(What::Video(_), _)) => Some(Answer { mime: "text/html; charset=utf-8", policy: FRAME, body: Cow::Borrowed(VIDEO.as_bytes()) }),
        (Some("file"), Holds::File(What::Video(mime), bytes)) => Some(Answer { mime, policy: NOTHING, body: Cow::Borrowed(&bytes[..]) }),
        (Some(name), Holds::Bundle(link, _)) if !climbs(name) => {
            // the sandbox gives the page an origin of its own: its files are allowed by their address
            let own = format!("http://{address}{root}");
            policy = PAGE.replace("default-src https:", &format!("default-src {own} https:")).replace("connect-src https:", &format!("connect-src {own} https:"));
            match futures::executor::block_on(link.fetch(path.to_owned())) {
                Ok(Ok(bytes)) => Some(Answer { mime: if name.is_empty() { "text/html; charset=utf-8" } else { type_of(name, &bytes) }, policy: &policy, body: Cow::Owned(bytes) }),
                _ => None,
            }
        }
        _ => None,
    };
    // a page that left before the end of its answer is no news
    let _ = write(&stream, found, asked.as_deref());
}

fn write(mut stream: &TcpStream, found: Option<Answer>, asked: Option<&str>) -> std::io::Result<()> {
    let Some(Answer { mime, policy, body }) = found else {
        return stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let size = body.len();
    let (status, extra, body) = match asked.and_then(|asked| range(asked, size)) {
        None => ("200 OK", String::new(), &body[..]),
        Some(Ok(part)) => ("206 Partial Content", format!("Content-Range: bytes {}-{}/{size}\r\n", part.start, part.end - 1), &body[part]),
        Some(Err(())) => ("416 Range Not Satisfiable", format!("Content-Range: bytes */{size}\r\n"), &body[..0]),
    };
    // a page of an origin of its own asks leave for its modules, its fonts and what it fetches
    let shared = if policy.starts_with(NOTHING) { "" } else { "Access-Control-Allow-Origin: *\r\n" };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{extra}Accept-Ranges: bytes\r\nContent-Security-Policy: {policy}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\n{shared}Connection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    use super::{Holds, Shelf, What, climbs, range};
    use crate::screens::shared::media::testing::Server;

    fn ask(shelf: &Shelf, path: &str, extra: &str) -> String {
        let mut stream = TcpStream::connect(shelf.address).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").unwrap();
        let mut said = String::new();
        stream.read_to_string(&mut said).unwrap();
        said
    }

    #[test]
    fn a_page_keeps_its_sandbox_and_nothing_else_is_served() {
        let shelf = Shelf::open(Holds::File(What::Page, b"<p>hello</p>"[..].into())).unwrap();
        let page = ask(&shelf, &shelf.root, "");
        assert!(page.starts_with("HTTP/1.1 200 "), "{page}");
        assert!(page.ends_with("<p>hello</p>"), "{page}");
        let policy = page.lines().find_map(|line| line.strip_prefix("Content-Security-Policy: ")).unwrap();
        assert!(policy.starts_with("sandbox ") && !policy.contains("allow-same-origin"), "{policy}");
        assert!(policy.contains("connect-src https:;"), "it cannot ask this computer for anything: {policy}");
        for path in ["/", "/x/", shelf.root.trim_end_matches('/'), &format!("{}file", shelf.root), &format!("{}../", shelf.root)] {
            assert!(ask(&shelf, path, "").starts_with("HTTP/1.1 404 "), "{path}");
        }
    }

    #[test]
    fn a_video_is_given_by_the_parts_asked() {
        let shelf = Shelf::open(Holds::File(What::Video("video/mp4"), b"0123456789"[..].into())).unwrap();
        let file = format!("{}file", shelf.root);
        let part = ask(&shelf, &file, "Range: bytes=2-4\r\n");
        assert!(part.starts_with("HTTP/1.1 206 ") && part.contains("Content-Range: bytes 2-4/10\r\n") && part.ends_with("\r\n\r\n234"), "{part}");
        assert!(ask(&shelf, &file, "range: bytes=20-\r\n").starts_with("HTTP/1.1 416 "));
        assert!(ask(&shelf, &shelf.root, "").contains("<video src=\"file\""));
    }

    #[test]
    fn a_range_is_read_as_the_server_reads_it() {
        assert_eq!(range("bytes=0-1", 10), Some(Ok(0..2)));
        assert_eq!(range("bytes=7-", 10), Some(Ok(7..10)));
        assert_eq!(range("bytes=-3", 10), Some(Ok(7..10)));
        assert_eq!(range("bytes=5-99", 10), Some(Ok(5..10)));
        assert_eq!(range("bytes=6-5", 10), Some(Err(())));
        assert_eq!(range("bytes=-", 10), None);
        assert_eq!(range("bytes=0-1,3-4", 10), None);
        assert_eq!(range("bytes=0-0", 0), Some(Err(())));
    }

    #[test]
    fn it_is_gone_with_the_viewer() {
        let shelf = Shelf::open(Holds::File(What::Pdf, b"%PDF"[..].into())).unwrap();
        let address = shelf.address;
        drop(shelf);
        let end = Instant::now() + Duration::from_secs(5);
        while TcpStream::connect(address).is_ok() {
            assert!(Instant::now() < end, "still there");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_page_with_files_has_them_and_cannot_climb_to_the_others() {
        let server = Server::start(&[("/pages/abc/", b"<p>page</p>"), ("/pages/abc/a.css", b"p{}"), ("/attachments/other.txt", b"private")]);
        let shelf = Shelf::open(Holds::Bundle(server.link(), "/pages/abc/".to_owned())).unwrap();
        let page = ask(&shelf, "/pages/abc/", "");
        assert!(page.ends_with("<p>page</p>") && page.contains("Content-Security-Policy: sandbox "), "{page}");
        assert!(page.contains(&format!("connect-src http://{}/pages/abc/ https:", shelf.address)), "{page}");
        assert!(ask(&shelf, "/pages/abc/a.css", "").contains("Content-Type: text/css"));
        server.heard.lock().unwrap().clear();
        for path in [
            "/attachments/other.txt",
            "/pages/abc/../../attachments/other.txt",
            "/pages/abc/%2E%2e/%2e./attachments/other.txt",
            "/pages/abc/..\\..\\attachments/other.txt",
            "/pages/abd/",
        ] {
            assert!(ask(&shelf, path, "").starts_with("HTTP/1.1 404 "), "{path}");
        }
        assert!(server.heard.lock().unwrap().is_empty(), "the server was asked: {:?}", server.heard);
        assert!(climbs("a/.\t./b") && !climbs("a/..b/c...d"));
    }
}
