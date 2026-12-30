//! The old `machine-files.test.ts`, and what an upload cut short or half answered leaves.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper::header::{CONTENT_LENGTH, COOKIE, HeaderMap, ORIGIN};
use hyper_util::rt::TokioIo;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use shared::types::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, spawn_local};

use super::World;
use crate::base::json as js;
use crate::devices::push::Pipe;
use crate::i18n::st;
use crate::machines::link::tests::{LONG, StandIn, local, until};
use crate::machines::link::{Dial, Machines};
use crate::machines::relays::{Linked, MachineFilesOptions, machine_files};
use crate::web::http::{Body, Door, Options, Server, reply};
use crate::web::security::{loopback_policy, session_cookie};

/// How long a machine may stay silent where that is what is tried.
const SOON: Duration = Duration::from_secs(2);

const ID: &str = "abcd1234";
const SCRIPT: &str = "<script>fetch(\"/pair\")</script>";

fn machine_cookie() -> String {
    format!("{}.{}", "i".repeat(12), "t".repeat(43))
}

fn picture() -> String {
    format!("{}.png", "a".repeat(64))
}

fn at(rest: &str) -> String {
    format!("/machines/{ID}/{rest}")
}

/// The laptop's web server with those machines.
struct Front {
    port: u16,
    cookie: String,
    server: AbortHandle,
    _folder: tempfile::TempDir,
}

impl Drop for Front {
    fn drop(&mut self) {
        self.server.abort();
    }
}

struct Said {
    status: u16,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

impl Said {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

struct Opened {
    response: hyper::Response<Incoming>,
    connection: AbortHandle,
}

async fn laptop(options: MachineFilesOptions) -> Front {
    let folder = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let secret = Secret::from("test-secret".to_owned());
    let cookie = session_cookie(&secret).expose().split(';').next().unwrap().to_owned();
    let policy = Rc::new(RefCell::new(loopback_policy(&[port], secret)));
    let base = folder.path().to_owned();
    let mut served = Options::new(policy, base.clone(), base.clone(), base.clone(), base.clone(), base);
    served.machine_files = Some(machine_files(options));
    let server = spawn_local(Server::new(served).serve(listener, Door::Main)).abort_handle();
    Front { port, cookie, server, _folder: folder }
}

impl Front {
    /// A request of its own page, `headers` over what that page sends.
    async fn open(&self, method: &str, target: &str, headers: &[(&str, &str)], body: Body) -> Opened {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        let (mut sender, connection) = http1::handshake::<_, Body>(TokioIo::new(stream)).await.unwrap();
        let connection = spawn_local(connection).abort_handle();
        let mut request = hyper::Request::builder().method(method).uri(target).body(body).unwrap();
        let own = [("host", format!("127.0.0.1:{}", self.port)), (COOKIE.as_str(), self.cookie.clone()), (ORIGIN.as_str(), format!("http://127.0.0.1:{}", self.port))];
        for (name, value) in own.iter().map(|(name, value)| (*name, value.as_str())).chain(headers.iter().copied()) {
            request.headers_mut().insert(hyper::header::HeaderName::from_bytes(name.as_bytes()).unwrap(), value.parse().unwrap());
        }
        let response = sender.send_request(request).await.expect("an answer");
        Opened { response, connection }
    }

    /// An error: the answer was cut short.
    async fn try_ask(&self, method: &str, target: &str, headers: &[(&str, &str)], body: Body) -> Result<Said, hyper::Error> {
        let Opened { response, .. } = self.open(method, target, headers, body).await;
        let (parts, body) = response.into_parts();
        Ok(Said { status: parts.status.as_u16(), headers: parts.headers, bytes: body.collect().await?.to_bytes().to_vec() })
    }

    async fn ask(&self, method: &str, target: &str, headers: &[(&str, &str)], body: impl Into<Bytes>) -> Said {
        let body = body.into();
        let length = body.len().to_string();
        let mut with = vec![];
        if method == "POST" {
            with.push((CONTENT_LENGTH.as_str(), length.as_str()));
        }
        with.extend_from_slice(headers);
        self.try_ask(method, target, &with, reply::whole(body)).await.expect("a whole answer")
    }

    async fn get(&self, target: &str) -> Said {
        self.ask("GET", target, &[], "").await
    }

    async fn post(&self, target: &str, body: impl Into<Bytes>) -> Said {
        self.ask("POST", target, &[], body).await
    }
}

// ── A machine that is not to be trusted ─────────────────────────────────────

#[derive(Clone)]
enum Answer {
    Says(u16, Vec<(&'static str, String)>, String),
    /// nothing, ever
    Silent,
    /// half of the length it declares
    CutShort,
    /// a browser view: a frame, another one later, then nothing
    View,
    /// the head of an answer to an upload, its body never
    HeadOnly,
    /// a refusal before the file it is sent is read
    Early,
}

fn says(status: u16, headers: &[(&'static str, &str)], body: &str) -> Answer {
    Answer::Says(status, headers.iter().map(|(name, value)| (*name, (*value).to_owned())).collect(), body.to_owned())
}

/// What reached the machine.
struct Got {
    method: String,
    url: String,
    headers: Value,
}

struct Rogue {
    answer: RefCell<Answer>,
    got: RefCell<Vec<Got>>,
    /// the connections it saw closed by the other side
    let_go: Cell<usize>,
    /// bytes of the last request body that reached it
    received: Cell<usize>,
}

struct RogueDial(u16);

impl Dial for RogueDial {
    fn dial(&self, _: &str) -> futures_util::future::LocalBoxFuture<'static, io::Result<Pipe>> {
        let port = self.0;
        Box::pin(async move { Ok(Box::new(TcpStream::connect(("127.0.0.1", port)).await?) as Pipe) })
    }
}

async fn answer_one(rogue: Rc<Rogue>, mut stream: TcpStream) {
    let mut read = Vec::new();
    let mut chunk = [0; 4096];
    let end = loop {
        match stream.read(&mut chunk).await {
            Ok(n @ 1..) => read.extend_from_slice(&chunk[..n]),
            _ => return,
        }
        if let Some(end) = read.windows(4).position(|four| four == b"\r\n\r\n") {
            break end;
        }
    };
    let head = String::from_utf8_lossy(&read[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap().split(' ');
    let (method, url) = (first.next().unwrap().to_owned(), first.next().unwrap().to_owned());
    let headers: serde_json::Map<String, Value> = lines.filter_map(|line| line.split_once(": ")).map(|(name, value)| (name.to_lowercase(), value.into())).collect();
    let length: usize = headers.get("content-length").and_then(|length| length.as_str()?.parse().ok()).unwrap_or(0);
    let answer = rogue.answer.borrow().clone();
    rogue.got.borrow_mut().push(Got { method, url, headers: headers.into() });
    let mut received = read.len() - end - 4;
    rogue.received.set(received);
    if !matches!(answer, Answer::Early) {
        while received < length {
            match stream.read(&mut chunk).await {
                Ok(n @ 1..) => received += n,
                _ => break,
            }
            rogue.received.set(received);
        }
    }
    let write = async |stream: &mut TcpStream, text: String| stream.write_all(text.as_bytes()).await.is_ok();
    match answer {
        Answer::Says(status, headers, body) => {
            let mut said = format!("HTTP/1.1 {status} Said\r\n");
            let declared = headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-length") || name.eq_ignore_ascii_case("transfer-encoding"));
            for (name, value) in &headers {
                said.push_str(&format!("{name}: {value}\r\n"));
            }
            if !declared {
                said.push_str(&format!("content-length: {}\r\n", body.len()));
            }
            write(&mut stream, format!("{said}connection: close\r\n\r\n{body}")).await;
            return;
        }
        Answer::Silent => {}
        Answer::CutShort => {
            write(&mut stream, "HTTP/1.1 200 Said\r\ncontent-length: 100\r\n\r\nhalf".to_owned()).await;
            return;
        }
        Answer::View => {
            write(&mut stream, "HTTP/1.1 200 Said\r\ncontent-type: text/html\r\nconnection: close\r\n\r\n--frame 1".to_owned()).await;
            // later than the time given to answer: a still page sends nothing for long
            tokio::time::sleep(SOON + Duration::from_millis(500)).await;
            write(&mut stream, "--frame 2".to_owned()).await;
        }
        Answer::HeadOnly => {
            write(&mut stream, "HTTP/1.1 200 Said\r\ncontent-length: 50\r\n\r\n".to_owned()).await;
        }
        Answer::Early => {
            write(&mut stream, "HTTP/1.1 413 Said\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_owned()).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            return;
        }
    }
    while let Ok(1..) = stream.read(&mut chunk).await {}
    rogue.let_go.set(rogue.let_go.get() + 1);
}

struct World2 {
    rogue: Rc<Rogue>,
    front: Front,
    online: Rc<Cell<bool>>,
}

impl World2 {
    async fn new(answer_in: Duration) -> Self {
        let rogue =
            Rc::new(Rogue { answer: RefCell::new(says(200, &[("Content-Length", "3")], "abc")), got: RefCell::default(), let_go: Cell::default(), received: Cell::default() });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let listening = rogue.clone();
        spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                spawn_local(answer_one(listening.clone(), stream));
            }
        });
        let online = Rc::new(Cell::new(true));
        let is_online = online.clone();
        let front = laptop(MachineFilesOptions {
            find: Box::new(move |id| {
                (id == ID).then(|| Linked {
                    name: "box".into(),
                    address: "https://box.example.ts.net".into(),
                    cookie: Some(Secret::from(machine_cookie())),
                    online: is_online.get(),
                })
            }),
            dial: Rc::new(RogueDial(port)),
            answer: answer_in,
        })
        .await;
        Self { rogue, front, online }
    }

    fn says(&self, answer: Answer) {
        *self.rogue.answer.borrow_mut() = answer;
    }

    fn asked(&self) -> usize {
        self.rogue.got.borrow().len()
    }

    fn last_url(&self) -> String {
        self.rogue.got.borrow().last().expect("something reached the machine").url.clone()
    }
}

async fn rogue<F: Future<Output = ()>>(test: impl FnOnce(World2) -> F) {
    local(async { test(World2::new(LONG).await).await }).await;
}

/// [`rogue`], given up on after [`SOON`] of silence.
async fn hushed<F: Future<Output = ()>>(test: impl FnOnce(World2) -> F) {
    local(async { test(World2::new(SOON).await).await }).await;
}

/// writes its own headers for a picture, whatever the machine calls it: no script, no cookie
#[tokio::test]
async fn writes_its_own_headers_for_a_picture() {
    rogue(async |world| {
        let theirs = [
            ("Content-Type", "text/html"),
            ("Set-Cookie", "poste_session=theirs"),
            ("Access-Control-Allow-Origin", "*"),
            ("Refresh", "0;url=/pair"),
            ("Link", "</x.js>; rel=preload"),
            ("Content-Disposition", "inline"),
        ];
        world.says(says(200, &theirs, SCRIPT));
        let said = world.front.get(&at(&format!("attachments/{}", picture()))).await;
        assert_eq!(said.status, 200);
        assert_eq!(said.header("content-type"), Some("image/png"));
        assert_eq!(said.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(said.header("content-security-policy"), Some("sandbox"));
        for name in ["set-cookie", "access-control-allow-origin", "refresh", "link", "content-disposition"] {
            assert_eq!(said.header(name), None, "{name}");
        }
        assert_eq!(said.text(), SCRIPT);
    })
    .await;
}

/// copies no redirect and no status but 200, 206, 304 and 404
#[tokio::test]
async fn copies_no_redirect_and_no_status_but_these() {
    rogue(async |world| {
        let target = at(&format!("attachments/{}", picture()));
        for status in [101, 201, 301, 302, 307, 401, 403, 416, 500] {
            world.says(says(status, &[("Location", "http://127.0.0.1/pair"), ("Set-Cookie", "a=b")], SCRIPT));
            let said = world.front.get(&target).await;
            assert_eq!(said.status, 502, "{status}");
            assert_eq!(said.header("location"), None);
            assert_eq!(said.header("set-cookie"), None);
            assert!(!said.text().contains("script"));
        }
        for status in [304, 404] {
            world.says(says(status, &[("Set-Cookie", "a=b")], if status == 404 { SCRIPT } else { "" }));
            let said = world.front.get(&target).await;
            assert_eq!(said.status, status);
            assert_eq!(said.header("set-cookie"), None);
            assert_eq!(said.text(), "");
            assert!(!said.header("cache-control").unwrap_or_default().contains("immutable"));
        }
    })
    .await;
}

/// asks the machine with its own cookie and a range alone, nothing of what the page sent
#[tokio::test]
async fn asks_the_machine_with_its_own_cookie_and_a_range_alone() {
    rogue(async |world| {
        world.says(says(206, &[("Content-Range", "bytes 0-2/10"), ("Content-Length", "3")], "abc"));
        let target = at(&format!("attachments/{}.mp4", "d".repeat(64)));
        let page = [("range", "bytes=0-2"), ("referer", "http://secret.example"), ("user-agent", "me"), ("authorization", "Bearer x")];
        let said = world.front.ask("GET", &target, &page, "").await;
        assert_eq!(said.status, 206);
        assert_eq!(said.header("content-range"), Some("bytes 0-2/10"));
        assert_eq!(said.header("content-length"), Some("3"));
        assert_eq!(said.header("accept-ranges"), Some("bytes"));
        let sent = json!({ "host": "box.example.ts.net", "cookie": format!("os_device={}", machine_cookie()), "range": "bytes=0-2", "connection": "close" });
        assert_eq!(world.rogue.got.borrow()[0].headers, sent);

        world.rogue.got.borrow_mut().clear();
        world.front.ask("GET", &at(&format!("attachments/{}", picture())), &[("range", "bytes=0-1,3-4")], "").await;
        assert_eq!(world.rogue.got.borrow()[0].headers.get("range"), None, "not a single range");
    })
    .await;
}

/// drops a content range that is none
#[tokio::test]
async fn drops_a_content_range_that_is_none() {
    rogue(async |world| {
        world.says(says(206, &[("Content-Range", "bytes <script>"), ("Content-Length", "3")], "abc"));
        let said = world.front.get(&at(&format!("attachments/{}", picture()))).await;
        assert_eq!(said.header("content-range"), None);
    })
    .await;
}

/// sandboxes a page and an SVG, shows a text as text and downloads the rest
#[tokio::test]
async fn sandboxes_a_page_and_an_svg() {
    rogue(async |world| {
        world.says(says(200, &[("Content-Type", "application/javascript")], SCRIPT));
        let page = format!("{}.html", "b".repeat(64));
        let shown = world.front.get(&at(&format!("attachments/{page}"))).await;
        assert_eq!(shown.header("content-type"), Some("text/html; charset=utf-8"));
        let csp = shown.header("content-security-policy").unwrap();
        assert!(csp.starts_with("sandbox allow-scripts ") && csp.contains("frame-ancestors 'self'"), "{csp}");
        assert!(!csp.contains("allow-same-origin"));
        assert_eq!(shown.header("referrer-policy"), Some("no-referrer"));

        let saved = world.front.get(&at(&format!("attachments/{page}?name=report.html"))).await;
        assert_eq!(saved.header("content-type"), Some("application/octet-stream"));
        assert_eq!(saved.header("content-disposition"), Some("attachment; filename=\"report.html\""));
        assert_eq!(world.last_url(), format!("/attachments/{page}?name=report.html"));

        let svg = world.front.get(&at(&format!("attachments/{}.svg", "c".repeat(64)))).await;
        assert!(svg.header("content-security-policy").unwrap().starts_with("sandbox; default-src 'none'"));
        let text = world.front.get(&at(&format!("attachments/{}.md", "e".repeat(64)))).await;
        assert_eq!(text.header("content-type"), Some("text/plain; charset=utf-8"));
        assert_eq!(text.header("content-security-policy"), Some("sandbox"));
        let folder = "f".repeat(16);
        let unknown = world.front.get(&at(&format!("uploads/{folder}/run.xhtml"))).await;
        assert_eq!(unknown.header("content-type"), Some("application/octet-stream"));
        assert_eq!(unknown.header("content-disposition"), Some("attachment; filename*=UTF-8''run.xhtml"));
        // the browser's PDF viewer does not open in a sandbox
        let pdf = world.front.get(&at(&format!("uploads/{folder}/a%20b.pdf"))).await;
        assert_eq!(pdf.header("content-type"), Some("application/pdf"));
        assert_eq!(pdf.header("content-security-policy"), None);
        assert_eq!(world.last_url(), format!("/uploads/{folder}/a%20b.pdf"));
    })
    .await;
}

/// reaches a session’s file by its id here or there, never another machine’s
#[tokio::test]
async fn reaches_a_sessions_file_by_its_id_here_or_there() {
    rogue(async |world| {
        for session in [format!("{ID}_s1"), "s1".to_owned()] {
            let said = world.front.get(&at(&format!("files/{session}/shots/a%20b.png?v=3"))).await;
            assert_eq!(said.status, 200);
            assert_eq!(said.header("content-type"), Some("image/png"));
            assert_eq!(said.header("cache-control"), Some("no-cache"));
            assert_eq!(world.last_url(), "/files/s1/shots/a%20b.png");
        }
        let asked = world.asked();
        assert_eq!(world.front.get(&at("files/zzzz9999_s1/a.png")).await.status, 404);
        assert_eq!(world.asked(), asked);
    })
    .await;
}

/// has no path but these: nothing else of the machine is reached
#[tokio::test]
async fn has_no_path_but_these() {
    rogue(async |world| {
        let folder = "f".repeat(16);
        let picture = picture();
        let refused = [
            "secrets",
            "mcp",
            "pair",
            "mcp/s1/key",
            "secrets/s1/key/ask",
            "ws",
            "device/challenge",
            "link/computer",
            "hooks/x/y",
            "mods/k/m/f",
            "",
            "attachments",
            "attachments/",
            "attachments/../secrets",
            "attachments/%2e%2e/secrets",
            &format!("attachments/%2e%2e%2f{picture}"),
            &format!("attachments/x/{picture}"),
            &format!("attachments/A{picture}"),
            &format!("files/s1/../../attachments/{picture}"),
            &format!("files/s1/%2E%2E/../attachments/{picture}"),
            &format!("x/../attachments/{picture}"),
            &format!("./attachments/{picture}"),
            "files/s1",
            "files/s1/a.sh",
            "files/s1/..%2Fx.png",
            "files/s1/%2e%2e%2fx.png",
            "files/s1/%E0%A4%A.png",
            "files/..%2F..%2Fpair/a.png",
            "uploads/nope",
            &format!("uploads/{folder}/.."),
            &format!("uploads/{folder}%2F..%2F..%2Fx"),
            "browser/s1",
            "browser/s1/cdp/key/json/version",
            "browser/s1/shared/key/json/version",
            "browser/s1/view/x",
            "pages/abc",
        ];
        for rest in refused {
            assert_eq!(world.front.get(&at(rest)).await.status, 404, "{rest}");
        }
        assert_eq!(world.front.get("/machines/abcd1234/../../pair").await.status, 404);
        assert_eq!(world.front.get(&format!("/machines/zzzz9999/attachments/{picture}")).await.status, 404);
        let target = at(&format!("attachments/{picture}"));
        assert_eq!(world.front.post(&target, "x").await.status, 405);
        let deleted = world.front.ask("DELETE", &target, &[], "").await;
        assert_eq!((deleted.status, deleted.header("allow")), (405, Some("GET, HEAD")));
        assert_eq!(world.front.get(&at("upload")).await.status, 405);
        assert_eq!(world.asked(), 0);
    })
    .await;
}

/// says at once that an offline machine is, and gives up on one that does not answer
#[tokio::test]
async fn says_at_once_that_an_offline_machine_is() {
    hushed(async |world| {
        let target = at(&format!("attachments/{}", picture()));
        world.online.set(false);
        let offline = world.front.get(&target).await;
        assert_eq!(offline.status, 502);
        assert_eq!(offline.header("content-type"), Some("text/plain; charset=utf-8"));
        assert_eq!(offline.text(), (st().machines.offline)("box"));
        assert_eq!(world.asked(), 0);
        world.online.set(true);
        world.says(Answer::Silent);
        assert_eq!(world.front.get(&target).await.status, 502);
        until("the machine let go", || world.rogue.let_go.get() == 1).await;
    })
    .await;
}

/// breaks off a file the machine does not send whole
#[tokio::test]
async fn breaks_off_a_file_the_machine_does_not_send_whole() {
    rogue(async |world| {
        world.says(Answer::CutShort);
        let said = world.front.try_ask("GET", &at(&format!("attachments/{}", picture())), &[], reply::whole(Bytes::new())).await;
        assert!(said.is_err(), "half a file passed for a whole one");
    })
    .await;
}

/// passes a browser view on as it comes, to a picture only, and ends it when the page leaves
#[tokio::test]
async fn passes_a_browser_view_on_as_it_comes() {
    hushed(async |world| {
        world.says(Answer::View);
        let target = at(&format!("browser/{ID}_s1/view?lane=2&v=7"));
        let view = world.front.open("GET", &target, &[("sec-fetch-dest", "image")], reply::whole(Bytes::new())).await;
        let headers = view.response.headers();
        assert_eq!(headers["content-type"], "multipart/x-mixed-replace; boundary=frame");
        assert_eq!(headers["content-security-policy"], "sandbox");
        assert_eq!(headers["cache-control"], "no-store");
        let mut body = view.response.into_body();
        let mut seen = String::new();
        while !seen.contains("frame 2") {
            let frame = tokio::time::timeout(LONG, body.frame()).await.expect("the second frame").unwrap().unwrap();
            seen.push_str(&String::from_utf8_lossy(frame.data_ref().unwrap()));
        }
        assert_eq!(world.last_url(), "/browser/s1/view?lane=2");
        assert_eq!(world.rogue.let_go.get(), 0);
        drop(body);
        view.connection.abort();
        until("the machine let go", || world.rogue.let_go.get() == 1).await;

        // opened on its own, a browser would render what the parts claim to be: never
        let asked = world.asked();
        for dest in ["document", "iframe", "object", "empty"] {
            assert_eq!(world.front.ask("GET", &at("browser/s1/view"), &[("sec-fetch-dest", dest)], "").await.status, 404, "{dest}");
        }
        assert_eq!(world.asked(), asked);
    })
    .await;
}

/// A body that says it is that long and never ends.
fn never() -> Body {
    reply::stream(futures_util::stream::pending())
}

/// takes a file from its own page only, and rebuilds what the machine answers about it
#[tokio::test]
async fn takes_a_file_from_its_own_page_only() {
    rogue(async |world| {
        let id = format!("{}/notes.txt", "0".repeat(16));
        world.says(says(200, &[("Content-Type", "text/html"), ("Set-Cookie", "a=b")], &json!({ "id": id, "size": 5, "more": SCRIPT }).to_string()));
        let target = at("upload?name=notes.txt");
        let said = world.front.post(&target, "hello").await;
        assert_eq!(said.status, 200);
        assert_eq!(said.header("content-type"), Some("application/json"));
        assert_eq!(said.header("set-cookie"), None);
        assert_eq!(js::parse(&said.text()).unwrap(), json!({ "id": id, "size": 5 }));
        assert_eq!(world.last_url(), "/upload?name=notes.txt");
        assert_eq!(world.rogue.got.borrow()[0].method, "POST");
        let sent = json!({
            "host": "box.example.ts.net", "origin": "https://box.example.ts.net", "cookie": format!("os_device={}", machine_cookie()),
            "content-length": "5", "content-type": "application/octet-stream", "connection": "close",
        });
        assert_eq!(world.rogue.got.borrow()[0].headers, sent);

        let long = json!({ "id": id, "size": 5, "more": "x".repeat(5000) }).to_string();
        for body in [SCRIPT, "null", r#"{"id":"../x","size":5}"#, &format!(r#"{{"id":"{id}","size":"5"}}"#), &long] {
            world.says(says(200, &[], body));
            assert_eq!(world.front.post(&target, "hello").await.status, 502, "{body:.40}");
        }
        world.says(says(302, &[("Location", "/")], ""));
        assert_eq!(world.front.post(&target, "hello").await.status, 502);

        let asked = world.asked();
        for origin in ["http://evil.example", ""] {
            assert_eq!(world.front.ask("POST", &at("upload?name=x"), &[("origin", origin)], "hello").await.status, 403);
        }
        let huge = world.front.open("POST", &at("upload?name=x"), &[("content-length", "314572800")], never()).await;
        assert_eq!(huge.response.status().as_u16(), 413);
        world.online.set(false);
        assert_eq!(world.front.post(&target, "hello").await.status, 502);
        assert_eq!(world.asked(), asked);
    })
    .await;
}

// Beyond the old tests.

/// a file whose page leaves in the middle reaches the machine as cut short, never as a whole one
#[tokio::test]
async fn an_upload_left_in_the_middle_is_cut() {
    // a minute to answer: what lets the machine go below is the page's leaving, not its silence
    local(async {
        let world = World2::new(LONG).await;
        world.says(Answer::Silent);
        let port = world.front.port;
        let mut page = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let head = format!(
            "POST {} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\norigin: http://127.0.0.1:{port}\r\ncookie: {}\r\ncontent-length: 1000\r\n\r\nhalf",
            at("upload?name=x"),
            world.front.cookie
        );
        page.write_all(head.as_bytes()).await.unwrap();
        until("what was sent at the machine", || world.rogue.received.get() == 4).await;
        drop(page);
        until("the machine let go", || world.rogue.let_go.get() == 1).await;
        assert_eq!(world.rogue.received.get(), 4);
    })
    .await;
}

/// a machine that begins to answer an upload and stops is given up on: the page is told, nothing waits for good
#[tokio::test]
async fn a_machine_that_half_answers_an_upload_is_given_up_on() {
    hushed(async |world| {
        world.says(Answer::HeadOnly);
        let said = tokio::time::timeout(LONG, world.front.post(&at("upload?name=x"), "hello")).await.expect("an answer");
        assert_eq!(said.status, 502);
        until("the machine let go", || world.rogue.let_go.get() == 1).await;
    })
    .await;
}

/// what is left of a file the machine will not take is read and dropped, and the page is told
#[tokio::test]
async fn the_rest_of_a_file_refused_is_read_and_dropped() {
    rogue(async |world| {
        world.says(Answer::Early);
        let said = tokio::time::timeout(LONG, world.front.post(&at("upload?name=x"), vec![0; 8 * 1024 * 1024])).await.expect("an answer");
        assert_eq!(said.status, 502);
    })
    .await;
}

/// a HEAD tells the length of a file and sends none of it
#[tokio::test]
async fn a_head_tells_the_length() {
    rogue(async |world| {
        world.says(says(200, &[("Content-Length", "3")], ""));
        let said = world.front.ask("HEAD", &at(&format!("attachments/{}", picture())), &[], "").await;
        assert_eq!((said.status, said.header("content-length"), said.bytes.len()), (200, Some("3"), 0));
        assert_eq!(world.rogue.got.borrow()[0].method, "HEAD");
    })
    .await;
}

/// a length told beside chunks is not copied: the file is never cut at what the machine claims
#[tokio::test]
async fn a_length_beside_chunks_is_not_copied() {
    rogue(async |world| {
        world.says(says(200, &[("Content-Length", "1"), ("Transfer-Encoding", "chunked")], "3\r\nabc\r\n0\r\n\r\n"));
        let said = world.front.get(&at(&format!("attachments/{}", picture()))).await;
        assert_eq!((said.header("content-length"), said.text().as_str()), (None, "abc"));
    })
    .await;
}

// ── A linked machine ────────────────────────────────────────────────────────

async fn linked<F: Future<Output = ()>>(test: impl FnOnce(World, Front) -> F) {
    local(async {
        let machine = StandIn::new().await;
        let world = World::new(machine).await;
        let machines: Rc<Machines> = world.machines.clone();
        let front = laptop(MachineFilesOptions {
            find: Box::new(move |wanted| machines.get(wanted).map(|found| Linked { name: found.name, address: found.address, cookie: found.cookie, online: true })),
            dial: Rc::new(world.machine.dial()),
            answer: Duration::from_secs(20),
        })
        .await;
        std::fs::create_dir(world.machine.folder().join("shots")).unwrap();
        std::fs::write(world.machine.folder().join("shots/screen.png"), "PNG").unwrap();
        std::fs::write(world.machine.folder().join(format!("{}.mp4", "d".repeat(64))), "0123456789").unwrap();
        test(world, front).await;
    })
    .await;
}

/// plays a video by ranges, and reads a file of a session’s folder
#[tokio::test]
async fn plays_a_video_by_ranges() {
    linked(async |world, front| {
        let id = &world.id;
        let part = front.ask("GET", &format!("/machines/{id}/attachments/{}.mp4", "d".repeat(64)), &[("range", "bytes=2-5")], "").await;
        assert_eq!(part.status, 206);
        assert_eq!(part.header("content-type"), Some("video/mp4"));
        assert_eq!(part.header("content-range"), Some("bytes 2-5/10"));
        assert_eq!(part.text(), "2345");
        let shot = front.get(&format!("/machines/{id}/files/{id}_s1/shots/screen.png")).await;
        assert_eq!((shot.status, shot.text().as_str()), (200, "PNG"));
    })
    .await;
}

/// sends a 25 MB file whole, and gives it back
#[tokio::test]
async fn sends_a_25_mb_file_whole() {
    linked(async |world, front| {
        let id = &world.id;
        let mut bytes = vec![0; 25 * 1024 * 1024];
        SystemRandom::new().fill(&mut bytes).unwrap();
        let bytes = Bytes::from(bytes);
        let sent = front.post(&format!("/machines/{id}/upload?name=big%20one.bin"), bytes.clone()).await;
        assert_eq!(sent.status, 200);
        let answer = js::parse(&sent.text()).unwrap();
        assert_eq!(answer["size"], bytes.len());
        let file = answer["id"].as_str().unwrap();
        let hash: String = Sha256::digest(&bytes).iter().take(8).map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(file, format!("{hash}/big one.bin"));
        assert!(std::fs::read(world.machine.folder().join(file)).unwrap() == bytes);
        let back = front.get(&format!("/machines/{id}/uploads/{}?download", file.replace(' ', "%20"))).await;
        assert_eq!(back.status, 200);
        assert!(back.bytes == bytes);
    })
    .await;
}
